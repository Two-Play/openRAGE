//! Replacing textures inside Red Dead Redemption 2 models (`.ydr`, `.ydd`, `.yft`).
//!
//! A model's memory holds much more than its textures, linked by addresses OpenRAGE does not all know, and its
//! shaders keep the addresses of the textures they show. So nothing in it moves:
//!
//! * pixels that need no more room than the old ones ([`rdr2_reserved_blocks`]) are written over them;
//! * larger ones go behind the graphics segment, which then ends at a multiple of 64 KB: such a segment is
//!   always one page (see [`ytd_rdr2`](crate::ytd_rdr2)). The pages info has room for that page, unless the
//!   model had no graphics segment at all: that is refused.
//!
//! * a new name takes the place of the old one, so it cannot be longer.
//!
//! Only replacing and renaming are possible. A texture no shader points at would never be shown, and one that a shader
//! points at must not go away.

use rage_resource::{Resource, ResourceError};

use crate::texture::Texture;
use crate::texture::ytd::{TextureDictionary, parse_rdr2_at, rdr2_reserved_blocks};
use crate::texture::ytd_rdr2::{Edited, PAGE, PIXEL_ALIGN, check_texture, put_shape, put_u64};
use crate::texture::ytd_write::{Edit, check_rename, find_texture, name_hash, pointers_into};

const GRAPHICS: u64 = 0x6000_0000;
const TEXTURE_SIZE: usize = 0xB0;
/// Most bytes of a segment: its size shares a 32-bit word with flags.
const MAX_SEGMENT: usize = 0x7FFF_0000;

fn bad(msg: impl Into<String>) -> ResourceError {
    ResourceError::Format(msg.into())
}

/// Replaces textures of the dictionaries at `dicts` (addresses inside the model `res`), in each that has one
/// of that name.
pub fn apply(res: &Resource, dicts: &[u64], edits: &[Edit]) -> Result<Edited, ResourceError> {
    let mut parsed = dicts.iter().map(|&at| read(res, at)).collect::<Result<Vec<_>, _>>()?;
    let mut out = Edited { resource: res.clone(), in_place: true, replaced: 0, added: 0, removed: 0 };
    for edit in edits {
        let new = match edit {
            Edit::Set(t) => t,
            Edit::Rename { from, to } => {
                rename(&mut out, dicts, &mut parsed, from, to)?;
                continue;
            }
            Edit::Remove(name) => {
                return Err(bad(format!("{name}: textures inside a model can be replaced, not removed")));
            }
        };
        check_texture(new)?;
        let mut found = false;
        for (&at, dict) in dicts.iter().zip(&parsed) {
            let Some(i) = find_texture(dict, &new.name) else { continue };
            let structure = res.u64(res.u64(at + 0x30)? + i as u64 * 8)?;
            replace(&mut out, structure, new)?;
            found = true;
        }
        if !found {
            return Err(bad(format!(
                "the model has no texture {}: textures inside a model can be replaced, not added",
                new.name
            )));
        }
        out.replaced += 1;
    }
    Ok(out)
}

/// Renames the texture `from` in each dictionary that has it. `parsed` keeps the order of the original.
fn rename(
    out: &mut Edited,
    dicts: &[u64],
    parsed: &mut [TextureDictionary],
    from: &str,
    to: &str,
) -> Result<(), ResourceError> {
    let res = &mut out.resource;
    let mut found = false;
    for (&at, dict) in dicts.iter().zip(parsed) {
        if find_texture(dict, from).is_none() {
            continue;
        }
        let i = check_rename(dict.textures.iter().map(|t| t.name.as_str()), from, to)?;
        let (hashes, list) = (res.u64(at + 0x20)?, res.u64(at + 0x30)?);
        let count = dict.textures.len() as u64;
        // The order in the file differs from that of `dict` after another rename.
        let mut entries: Vec<(u32, u64)> = (0..count)
            .map(|k| Ok((res.u32(hashes + k * 4)?, res.u64(list + k * 8)?)))
            .collect::<Result<_, ResourceError>>()?;
        let old = &dict.textures[i].name;
        let entry = entries
            .iter_mut()
            .find(|(_, s)| res.u64(s + 0x28).and_then(|n| res.string(n)).is_ok_and(|n| n.eq_ignore_ascii_case(old)))
            .ok_or_else(|| bad(format!("{from}: no such texture")))?;
        let name = res.u64(entry.1 + 0x28)?;
        if to.len() > old.len() {
            return Err(bad(format!(
                "{from}: names inside a model cannot grow; use one of at most {} characters",
                old.len()
            )));
        }
        if pointers_into(res, name, old.len() + 1) != 1 {
            return Err(bad(format!("{from}: something else in the model uses this name too, it cannot be changed")));
        }
        let place = res.bytes_mut(name, old.len())?;
        place.fill(0);
        place[..to.len()].copy_from_slice(to.as_bytes());
        entry.0 = name_hash(to);
        entries.sort_by_key(|e| e.0);
        for (k, (hash, structure)) in entries.iter().enumerate() {
            res.bytes_mut(hashes + k as u64 * 4, 4)?.copy_from_slice(&hash.to_le_bytes());
            res.bytes_mut(list + k as u64 * 8, 8)?.copy_from_slice(&structure.to_le_bytes());
        }
        dict.textures[i].name = to.to_owned();
        found = true;
    }
    if !found {
        return Err(bad(format!("the model has no texture {from}")));
    }
    Ok(())
}

fn read(res: &Resource, at: u64) -> Result<TextureDictionary, ResourceError> {
    let dict = parse_rdr2_at(res, at)?;
    match dict.errors.first() {
        Some(e) => Err(bad(format!("the model has unreadable textures ({e}); refusing to change it"))),
        None => Ok(dict),
    }
}

/// Gives the texture whose structure is at `at` the shape and pixels of `new`.
fn replace(out: &mut Edited, at: u64, new: &Texture) -> Result<(), ResourceError> {
    let res = &mut out.resource;
    let room = res.u32(at + 0x08)? as usize * res.u32(at + 0x0C)? as usize;
    let needed = rdr2_reserved_blocks(new)
        .and_then(|n| n.checked_mul(new.format.block_or_pixel_bytes() as usize))
        .filter(|&n| n <= MAX_SEGMENT)
        .ok_or_else(|| bad(format!("{}: too large for a model", new.name)))?;
    let size = new.expected_size().ok_or_else(|| bad(format!("{}: unsupported format", new.name)))?;
    // Pixels of the same shape keep the room they had, also where that is more than the rule says.
    let same = shape_at(res, at)? == shape(new);
    let (pixels, reserved) = if needed <= room {
        (res.u64(at + 0x38)?, if same { room } else { needed })
    } else {
        if res.u64(at + 0x38)? < GRAPHICS {
            return Err(no_room(&new.name));
        }
        out.in_place = false;
        (append(res, needed, &new.name)?, needed)
    };
    // The whole old room is cleared, so that nothing of the old picture stays behind.
    let clear = if needed <= room { room } else { needed };
    let target = res.bytes_mut(pixels, clear)?;
    if !same {
        target.fill(0);
    }
    target[..size].copy_from_slice(&new.data[..size]);
    let structure = res.bytes_mut(at, TEXTURE_SIZE)?;
    put_shape(structure, new, reserved);
    put_u64(structure, 0x38, pixels);
    Ok(())
}

type Shape = (u32, u32, u32, u32, u32);

fn shape(t: &Texture) -> Shape {
    (t.width, t.height, t.depth.max(1), t.levels, t.format.0)
}

fn shape_at(res: &Resource, at: u64) -> Result<Shape, ResourceError> {
    let side = |offset: u64| res.u16(at + offset).map(u32::from);
    Ok((side(0x18)?, side(0x1A)?, side(0x1C)?.max(1), res.u8(at + 0x22)?.max(1).into(), res.u8(at + 0x1F)?.into()))
}

fn no_room(name: &str) -> ResourceError {
    bad(format!(
        "{name}: this model keeps its pixels where there is no room for larger ones; use a texture that takes no \
         more memory than the original"
    ))
}

/// Room for `len` bytes behind the graphics segment; its address.
fn append(res: &mut Resource, len: usize, name: &str) -> Result<u64, ResourceError> {
    let info = res.u64(Resource::ROOT + 0x08)?;
    let pages = res.u8(info + 9)?;
    if pages == 0 || res.graphics.is_empty() {
        return Err(no_room(name));
    }
    let at = res.graphics.len().next_multiple_of(PIXEL_ALIGN);
    let end = (at + len).next_multiple_of(PAGE);
    if end > MAX_SEGMENT {
        return Err(bad(format!("{name}: too large for this model")));
    }
    res.graphics.resize(end, 0);
    res.bytes_mut(info + 9, 1)?[0] = 1;
    Ok(GRAPHICS + at as u64)
}

#[cfg(test)]
mod tests;
