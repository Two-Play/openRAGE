//! Reading the materials of a model, with where their values are.

use super::names::{param_name, preset_name, shader_name};
use super::*;
use crate::drawable6::texture_name as key_name;

/// Most shaders of a drawable, and parameters of a shader.
const MAX: u64 = 512;
/// How often the buffers and slots are there.
fn copies(layout: Layout) -> u64 {
    match layout {
        Layout::Rdr2 => 4,
        Layout::Gta6 => 1,
        _ => 12,
    }
}

pub(super) fn u8_at(res: &Resource, at: u64) -> Result<u64, ResourceError> {
    res.u8(at).map(u64::from)
}

fn floats(res: &Resource, at: u64, n: u64) -> Result<Vec<f32>, ResourceError> {
    let bytes = res.bytes(at, n as usize * 4)?;
    Ok(bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect())
}

/// The materials of every drawable of the model.
pub fn read(res: &Resource, layout: Layout, ext: &str) -> Result<Vec<Group>, ResourceError> {
    shader_groups(res, layout, ext)?.into_iter().map(|g| group(res, layout, g)).collect()
}

fn group(res: &Resource, layout: Layout, at: u64) -> Result<Group, ResourceError> {
    let shaders = if layout == Layout::Gta4 {
        wdr::pointer_list(res, at + 0x08)?
    } else {
        let (list, count) = (res.u64(at + 0x10)?, u64::from(res.u16(at + 0x18)?));
        if count > MAX {
            return Err(bad(format!("implausible list of {count} shaders")));
        }
        (0..count).map(|i| res.u64(list + i * 8)).collect::<Result<_, _>>()?
    };
    let textures = textures(res, layout, at)?;
    let materials = shaders
        .into_iter()
        .map(|s| match layout {
            Layout::Gta4 => gta4(res, s, &textures),
            Layout::Legacy => legacy(res, s, &textures),
            Layout::Enhanced | Layout::Rdr2 | Layout::Gta6 => slots(res, layout, s, &textures),
        })
        .collect::<Result<_, _>>()?;
    Ok(Group { materials, textures })
}

/// The names and places of the textures the group carries.
fn textures(res: &Resource, layout: Layout, group: u64) -> Result<Vec<(String, u64)>, ResourceError> {
    if layout == Layout::Gta6 {
        // Its models take every picture from the texture pools.
        return Ok(Vec::new());
    }
    let gta4 = layout == Layout::Gta4;
    let dict = if gta4 { wdr::ptr(res, group + 0x04)? } else { res.u64(group + 0x08)? };
    if dict == 0 {
        return Ok(Vec::new());
    }
    let list = if gta4 {
        wdr::pointer_list(res, dict + 0x18)?
    } else {
        let (list, count) = (res.u64(dict + 0x30)?, u64::from(res.u16(dict + 0x38)?));
        (0..count.min(4096)).map(|i| res.u64(list + i * 8)).collect::<Result<_, _>>()?
    };
    list.into_iter().map(|t| Ok((texture_name(res, layout, t)?.unwrap_or_default(), t))).collect()
}

/// Where a GTA VI texture's key in the texture pools is, for the texture at `at`.
pub(super) fn key_place(res: &Resource, at: u64) -> Result<Option<u64>, ResourceError> {
    let asset = res.u64(at + 0x30)?;
    // In front of an asset: its kind, 6 for a texture of the pools.
    let kind = asset.checked_sub(16).and_then(|kind| res.u32(kind).ok());
    Ok((kind == Some(6)).then_some(asset + 8))
}

/// Where a texture structure keeps the pointer to its name.
pub(super) fn name_field(layout: Layout) -> u64 {
    if layout == Layout::Gta4 { 0x14 } else { 0x28 }
}

/// The pointer at `at`, as wide as the game's are.
pub(super) fn pointer(res: &Resource, layout: Layout, at: u64) -> Result<u64, ResourceError> {
    if layout == Layout::Gta4 { wdr::ptr(res, at) } else { res.u64(at) }
}

fn texture_name(res: &Resource, layout: Layout, at: u64) -> Result<Option<String>, ResourceError> {
    if layout == Layout::Gta6 {
        let key = key_place(res, at)?.map(|k| res.u64(k)).transpose()?;
        return Ok(key.filter(|k| *k != 0).map(key_name));
    }
    let name = pointer(res, layout, at + name_field(layout))?;
    if name == 0 {
        return Ok(None);
    }
    let name = res.string(name)?;
    Ok(Some(if layout == Layout::Gta4 { ytd::gta4_texture_name(&name).to_owned() } else { name }))
}

/// The texture the slot at `slot` points at.
fn texture(res: &Resource, layout: Layout, slot: u64, own: &[(String, u64)]) -> Result<Value, ResourceError> {
    let at = pointer(res, layout, slot)?;
    if at == 0 {
        return Ok(Value::Texture { name: None, inside: false });
    }
    let inside = own.iter().any(|(_, t)| *t == at);
    Ok(Value::Texture { name: texture_name(res, layout, at)?.filter(|n| !n.is_empty()), inside })
}

fn gta4(res: &Resource, s: u64, own: &[(String, u64)]) -> Result<Material, ResourceError> {
    let (data, count, types, hashes) = wdr::shader_params(res, s)?;
    let params = (0..count)
        .map(|p| {
            let name = param_name(Layout::Gta4, res.u32(hashes + p * 4)?);
            Ok(match u8_at(res, types + p)? {
                0 => Param { name, value: texture(res, Layout::Gta4, data + p * 4, own)?, places: vec![data + p * 4] },
                n => {
                    let at = wdr::ptr(res, data + p * 4)?;
                    Param { name, value: Value::Numbers(floats(res, at, n * 4)?), places: vec![at] }
                }
            })
        })
        .collect::<Result<_, ResourceError>>()?;
    let preset = res.string(wdr::ptr(res, s + 0x48)?).ok();
    Ok(Material {
        shader: wdr::shader_name(res, s).unwrap_or_else(|| shader_name(Layout::Gta4, res.u32(s + 0x28).unwrap_or(0))),
        preset: preset.map(|p| p.strip_suffix(".sps").unwrap_or(&p).to_owned()),
        bucket: res.u8(s + 0x09)?,
        params,
        at: s,
    })
}

fn legacy(res: &Resource, s: u64, own: &[(String, u64)]) -> Result<Material, ResourceError> {
    let (list, count) = (res.u64(s)?, u8_at(res, s + 0x10)?);
    let types = (0..count).map(|p| u8_at(res, list + p * 16)).collect::<Result<Vec<_>, _>>()?;
    let hashes = list + count * 16 + types.iter().sum::<u64>() * 16;
    let params = (0..count)
        .zip(types)
        .map(|(p, n)| {
            let name = param_name(Layout::Legacy, res.u32(hashes + p * 4)?);
            let slot = list + p * 16 + 8;
            Ok(if n == 0 {
                Param { name, value: texture(res, Layout::Legacy, slot, own)?, places: vec![slot] }
            } else {
                let at = res.u64(slot)?;
                Param { name, value: Value::Numbers(floats(res, at, n * 4)?), places: vec![at] }
            })
        })
        .collect::<Result<_, ResourceError>>()?;
    Ok(Material {
        shader: shader_name(Layout::Legacy, res.u32(s + 0x08)?),
        preset: Some(preset_name(res.u32(s + 0x18)?)),
        bucket: res.u8(s + 0x11)?,
        params,
        at: s,
    })
}

/// Where the parts of an Enhanced or Red Dead Redemption 2 shader are.
struct Slots {
    /// The constant buffers of every copy, one copy after the other.
    buffers: Vec<u64>,
    /// Buffers of one copy.
    per_copy: u64,
    copies: u64,
    textures: u64,
    texture_count: u64,
}

impl Slots {
    fn read(res: &Resource, layout: Layout, s: u64, list: u64) -> Result<Self, ResourceError> {
        let (table, textures) = (res.u64(s + 0x08)?, res.u64(s + 0x10)?);
        let (per_copy, texture_count) = (u8_at(res, list)?, u8_at(res, list + 1)?);
        let copies = copies(layout);
        let pointers = |table: u64| (0..copies * per_copy).map(move |i| res.u64(table + i * 8));
        let mut buffers = pointers(table).collect::<Result<Vec<_>, _>>()?;
        let size = u64::from(res.u16(s + 0x3A)?);
        // What else than pointers and slots there is in the block are the buffers.
        let room = copies * 8 * (texture_count + u8_at(res, list + 2)?) + u8_at(res, list + 3)?;
        if buffers.first().is_some_and(|b| *b != table + copies * per_copy * 8)
            // GTA VI has something more in the block that is not known.
            || (layout != Layout::Gta6 && texture_count > 0 && textures + room != table + size)
        {
            return Err(bad("a shader's parameters are laid out in an unknown way"));
        }
        if layout == Layout::Rdr2 && per_copy > 0 {
            // The second set takes as much room as the first one, and is only there if its pointers say so.
            let size = size.next_multiple_of(16);
            let second = pointers(table + size).collect::<Result<Vec<_>, _>>().unwrap_or_default();
            if second.iter().zip(&buffers).all(|(b, a)| *b == a + size) {
                buffers.extend(second);
            }
        }
        Ok(Self { buffers, per_copy, copies, textures, texture_count })
    }

    fn param(
        &self,
        res: &Resource,
        layout: Layout,
        entry: u64,
        own: &[(String, u64)],
    ) -> Result<Option<Param>, ResourceError> {
        let (name, word) = (param_name(layout, res.u32(entry)?), res.u32(entry + 4)?);
        Ok(match word & 3 {
            0 => {
                let slot = |copy: u64| self.textures + (copy * self.texture_count + u64::from(word >> 2)) * 8;
                let value = texture(res, layout, slot(0), own)?;
                Some(Param { name, value, places: (0..self.copies).map(slot).collect() })
            }
            3 => {
                let (buffer, offset, length) = (word >> 2 & 0x3F, u64::from(word >> 8 & 0xFFF), u64::from(word >> 20));
                if u64::from(buffer) >= self.per_copy {
                    return Err(bad(format!("a number in the missing buffer {buffer}")));
                }
                let copies = self.buffers.iter().skip(buffer as usize).step_by(self.per_copy as usize);
                let places: Vec<u64> = copies.filter(|b| **b != 0).map(|b| b + offset).collect();
                let Some(&first) = places.first() else { return Ok(None) };
                Some(Param { name, value: Value::Numbers(floats(res, first, length / 4)?), places })
            }
            // Samplers, and slots of a kind the game leaves empty.
            _ => None,
        })
    }
}

fn slots(res: &Resource, layout: Layout, s: u64, own: &[(String, u64)]) -> Result<Material, ResourceError> {
    let list = res.u64(s + 0x20)?;
    let mut params = Vec::new();
    if list != 0 {
        let slots = Slots::read(res, layout, s, list)?;
        // The bytes after the count are something else in Enhanced, and zero in Red Dead Redemption 2.
        let count = u8_at(res, list + 4)?;
        for p in 0..count {
            params.extend(slots.param(res, layout, list + 8 + p * 8, own)?);
        }
    }
    Ok(Material {
        shader: shader_name(layout, res.u32(s)?),
        preset: None,
        bucket: res.u8(s + 0x39)? & 0x7F,
        params,
        at: s,
    })
}
