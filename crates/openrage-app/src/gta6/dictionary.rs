//! Changing the textures of GTA VI's dictionaries (`.#td`).
//!
//! A texture is replaced by one of the same size, format and number of mip
//! levels: its bytes take the place of the old ones, and nothing else in the
//! file changes. Other textures would need the file's memory laid out anew,
//! whose rules are not known.

use std::path::Path;

use anyhow::{Context, Result, bail};
use rage_formats::texture::encode::{Codec, EncodeOptions, texture_from_pixels};
use rage_formats::texture::{Dimension, Texture, mip_side};
use rage_formats::ytd::TextureDictionary;
use rage_formats::ytd_write::{Edit, EditResult};
use rage_rpf::Rpf9;
use rage_rpf::rpf9::loose;

use crate::textures::{ImportOptions, ImportSize};

/// The dictionary at entry `index` with `edits`, in the form Extract saves it.
pub(crate) fn edit(rpf: &Rpf9, index: usize, vpath: &str, edits: &[Edit]) -> Result<EditResult> {
    edit_file(super::rpf9::file(rpf, index)?, vpath, edits)
}

/// The textures of a dictionary in the form Extract saves it.
pub(crate) fn read(file: &[u8]) -> Result<TextureDictionary> {
    let (system, graphics) = loose::split(file)
        .and_then(|(_, facts)| {
            let (system, graphics) = facts.parts();
            file.split_at_checked(system as usize).and_then(|(s, rest)| Some((s, rest.get(..graphics as usize)?)))
        })
        .context("not a resource of GTA VI")?;
    Ok(rage_formats::td6::parse(system, graphics)?)
}

/// The dictionary `file`, in that form, with `edits`.
pub(crate) fn edit_file(mut file: Vec<u8>, vpath: &str, edits: &[Edit]) -> Result<EditResult> {
    let (_, facts) = loose::split(&file).with_context(|| format!("{vpath} is not a resource"))?;
    let (system_len, graphics_len) = (facts.parts().0 as usize, facts.parts().1 as usize);
    let (system, rest) = file.split_at_mut(system_len);
    let graphics = rest.get_mut(..graphics_len).context("the file is cut off")?;
    for edit in edits {
        let texture = match edit {
            Edit::Set(texture) => texture,
            Edit::Remove(name) => bail!("{name}: textures of GTA VI dictionaries can be replaced, but not removed"),
            Edit::Rename { from, .. } => {
                bail!("{from}: textures of GTA VI dictionaries can be replaced, but not renamed")
            }
        };
        rage_formats::td6::replace(system, graphics, texture).map_err(|e| anyhow::anyhow!("{}: {e}", texture.name))?;
        check_written(system, graphics, texture)?;
    }
    Ok(EditResult { file, in_place: true, replaced: edits.len(), added: 0, removed: 0 })
}

/// Reads the texture again: it must hold the new pixels.
fn check_written(system: &[u8], graphics: &[u8], texture: &Texture) -> Result<()> {
    let now = rage_formats::td6::parse(system, graphics)?;
    let found = now.textures.iter().find(|t| t.name.eq_ignore_ascii_case(&texture.name));
    if found.is_none_or(|t| t.data != texture.data) {
        bail!("{}: the changed texture does not read back as it was given", texture.name);
    }
    Ok(())
}

/// The texture that takes the place of `old`, from a DDS file (as it is) or a
/// picture (stored like `old`).
pub fn texture_from_file(old: Option<&Texture>, name: &str, path: &Path, options: &ImportOptions) -> Result<Texture> {
    let Some(old) = old else {
        bail!("the dictionary has no texture {name}: textures of GTA VI can be replaced, but not added");
    };
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("dds")) {
        return crate::textures::texture_from_file(name, path, options, Some(old));
    }
    let picture = image::open(path).with_context(|| format!("reading {}", path.display()))?.to_rgba8();
    let size = (picture.width(), picture.height());
    let resized = matches!(options.size, Some(ImportSize::Same)) && size != (old.width, old.height);
    let pixels = if resized {
        rage_formats::texture::encode::resize(picture.as_raw(), size.0, size.1, old.width, old.height)
    } else {
        picture.into_raw()
    };
    let size = if resized { (old.width, old.height) } else { size };
    texture_from_picture(old, size, &pixels, options)
}

fn texture_from_picture(old: &Texture, size: (u32, u32), rgba: &[u8], options: &ImportOptions) -> Result<Texture> {
    let name = &old.name;
    if size != (old.width, old.height) {
        bail!(
            "{name} is {}×{}, the picture {}×{}: choose the size of the replaced texture, others do not fit",
            old.width,
            old.height,
            size.0,
            size.1
        );
    }
    if old.dimension != Dimension::Texture2D || old.depth != 1 {
        bail!("{name} has several slices: replace it with a DDS file that has them all");
    }
    let own = Codec::for_format(old.format);
    let Some(codec) = own.filter(|own| options.codec.is_none_or(|c| c == *own || c == Codec::Auto)) else {
        bail!("{name} is stored as {}, and must stay so: replace it with a DDS file of that format", old.format.name());
    };
    let encode = EncodeOptions { codec, srgb: old.format.is_srgb(), size: None, levels: Some(old.levels), usage: 0 };
    let mut new = texture_from_pixels(name, size.0, size.1, rgba, &encode)?;
    (new.format, new.usage) = (old.format, old.usage);
    keep_unchanged(old, rgba, &mut new);
    Ok(new)
}

/// Takes the stored blocks of `old` wherever the picture did not change, in
/// all levels: compressing them once more would only lose quality.
fn keep_unchanged(old: &Texture, rgba: &[u8], new: &mut Texture) {
    let Some(before) = old.to_rgba().filter(|b| b.len() == rgba.len()) else { return };
    if old.data.len() != new.data.len() {
        return;
    }
    let width = old.width as usize;
    let (before, after) = (before.as_chunks::<4>().0, rgba.as_chunks::<4>().0);
    let changed: Vec<(usize, usize)> = before
        .iter()
        .zip(after)
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .map(|(i, _)| (i % width, i / width))
        .collect();
    let block = if old.format.block_bytes().is_some() { 4 } else { 1 };
    let mut start = 0;
    for level in 0..old.levels {
        let (w, h) = (mip_side(old.width, level) as usize, mip_side(old.height, level) as usize);
        let (across, down) = (w.div_ceil(block), h.div_ceil(block));
        let Some(size) = old.level_size(level) else { return };
        let bytes = size / (across * down);
        let mut touched = vec![false; across * down];
        for (x, y) in &changed {
            touched[((y >> level) / block).min(down - 1) * across + ((x >> level) / block).min(across - 1)] = true;
        }
        for i in (0..touched.len()).filter(|i| !touched[*i]) {
            let at = start + i * bytes..start + (i + 1) * bytes;
            new.data[at.clone()].copy_from_slice(&old.data[at]);
        }
        start += size;
    }
}

#[cfg(test)]
mod tests;
