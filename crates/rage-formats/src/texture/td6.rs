//! GTA VI texture dictionaries (`.#td`).
//!
//! Layout of the system part (pointers into it start at `0x5000_0000`, into
//! the graphics part at `0x6000_0000`): name hashes at 32 and texture
//! pointers at 48, each a pointer and a 16-bit count. A texture has, from its
//! start: at 8 the size of its data in elements (pixels, or 4×4 blocks), at 24 the pointer
//! to it, at 48 8 bytes before its name, at 56 width, height and slices (16 bits each), then
//! a byte each for the shape (1: 2D, 2: cube map, 3: volume) and the pixel
//! format (DXGI), at 66 the number of mip levels (7 bits).
//!
//! The data is tiled like that of the texture pools ([`crate::ttpf`]), which
//! tile size is told by its length. The slices of an array follow each other.

use rage_core::bytes::LeRead;

use crate::texture::{Dimension, Format, Texture};
use crate::ttpf::Tiling;
use crate::ytd::{Layout, TextureDictionary};

const SYSTEM: u64 = 0x5000_0000;
const GRAPHICS: u64 = 0x6000_0000;
const PART: u64 = 0x1000_0000;

#[derive(Debug, thiserror::Error)]
#[error("not a GTA VI texture dictionary: {0}")]
pub struct TdError(&'static str);

fn system_pointer(system: &[u8], at: usize) -> Option<usize> {
    let p = system.u64_at(at)?;
    (SYSTEM..SYSTEM + PART).contains(&p).then(|| (p - SYSTEM) as usize)
}

/// Where the texture pointers of a dictionary are, and how many.
fn list_of(system: &[u8]) -> Result<(usize, usize), TdError> {
    if system.len() < 64 || system.u64_at(0) != Some(0) || system_pointer(system, 8).is_none() {
        return Err(TdError("no resource header"));
    }
    let count = usize::from(system.u16_at(56).unwrap_or(0));
    let list = match system_pointer(system, 48) {
        Some(list) => list,
        None if count == 0 => 0,
        None => return Err(TdError("no list of textures")),
    };
    if list + count * 8 > system.len() {
        return Err(TdError("the list of textures is cut off"));
    }
    Ok((list, count))
}

/// Reads the textures of a dictionary with all their levels, of every slice
/// of an array and face of a cube map. Those that cannot be read are listed
/// as errors.
pub fn parse(system: &[u8], graphics: &[u8]) -> Result<TextureDictionary, TdError> {
    let (list, count) = list_of(system)?;
    let mut dict = TextureDictionary {
        textures: Vec::with_capacity(count),
        errors: Vec::new(),
        layout: Layout::Enhanced,
        version: 0,
        root: Vec::new(),
        stored: Vec::new(),
    };
    // Entries can name the same data; not without limit.
    let mut left = graphics.len().saturating_mul(4).max(1 << 28);
    for i in 0..count {
        let at = system_pointer(system, list + i * 8);
        let name = at.and_then(|at| name(system, at)).unwrap_or_else(|| format!("texture_{i}"));
        match at.map(|at| texture(system, graphics, at, name.clone())) {
            Some(Ok(texture)) => {
                left = left.checked_sub(texture.data.len()).ok_or(TdError("more textures than data"))?;
                dict.textures.push(texture);
            }
            Some(Err(reason)) => dict.errors.push(format!("{name}: {reason}")),
            None => dict.errors.push(format!("{name}: no such texture")),
        }
    }
    Ok(dict)
}

fn name(system: &[u8], at: usize) -> Option<String> {
    let bytes = system.get(system_pointer(system, at + 48)? + 8..)?;
    let end = bytes.iter().take(256).position(|b| *b == 0)?;
    let name = std::str::from_utf8(&bytes[..end]).ok()?;
    (!name.is_empty() && !name.chars().any(char::is_control)).then(|| name.to_owned())
}

/// What a texture's record says.
struct Record {
    width: u32,
    height: u32,
    slices: u32,
    mips: u32,
    format: Format,
    dimension: Dimension,
    /// Where its data is in the graphics part.
    data: std::ops::Range<usize>,
    tiling: Tiling,
}

impl Record {
    fn read(system: &[u8], at: usize) -> Result<Record, String> {
        let record = system.get(at..at + 80).ok_or("its record is cut off")?;
        let u16_at = |at: usize| u32::from(record.u16_at(at).unwrap_or(0));
        let (width, height, slices) = (u16_at(56), u16_at(58), u16_at(60));
        let (shape, format, mips) = (record[62], u32::from(record[63]), u32::from(record[66] & 0x7f));
        let element = crate::ttpf::element_bytes(format).ok_or_else(|| format!("unknown pixel format {format}"))?;
        let size = record.u32_at(8).unwrap_or(0) as usize * element;
        if width == 0 || height == 0 || !(1..=4096).contains(&slices) {
            return Err("impossible size".into());
        }
        let dimension = match shape {
            1 => Dimension::Texture2D,
            2 => Dimension::Cube,
            _ => return Err("a volume, which is not read yet".into()),
        };
        let offset = record.u64_at(24).and_then(|p| p.checked_sub(GRAPHICS)).filter(|o| *o < PART);
        let offset = offset.ok_or("its data is not in this file")? as usize;
        let tiling =
            Tiling::by_size(width, height, mips, format, slices, size).ok_or("its layout is not understood")?;
        let format = Format(format);
        Ok(Record { width, height, slices, mips, format, dimension, data: offset..offset + size, tiling })
    }
}

fn texture(system: &[u8], graphics: &[u8], at: usize, name: String) -> Result<Texture, String> {
    let record = Record::read(system, at)?;
    let data = graphics.get(record.data.clone()).ok_or("its data is cut off")?;
    let mut rows = Vec::new();
    for slice in 0..record.slices as usize {
        rows.extend(record.tiling.levels(data, slice).ok_or("its data is cut off")?);
    }
    Ok(Texture {
        name,
        width: record.width,
        height: record.height,
        depth: record.slices,
        levels: record.mips,
        format: record.format,
        dimension: record.dimension,
        usage: 0,
        data: rows,
    })
}

/// Puts the pixels of `texture` in the place of those of the dictionary's
/// texture of that name, in `graphics`. Only the same size, format and number
/// of levels fits; the system part does not change, nor do bytes between the
/// levels, whose meaning is not known.
pub fn replace(system: &[u8], graphics: &mut [u8], texture: &Texture) -> Result<(), String> {
    let (list, count) = list_of(system).map_err(|e| e.to_string())?;
    let at: Vec<usize> = (0..count).filter_map(|i| system_pointer(system, list + i * 8)).collect();
    let mut named = at.iter().filter(|at| name(system, **at).is_some_and(|n| n.eq_ignore_ascii_case(&texture.name)));
    let own = *named.next().ok_or("the dictionary has no texture of this name, and none can be added")?;
    if named.next().is_some() {
        return Err("the dictionary has several textures of this name".into());
    }
    let record = Record::read(system, own)?;
    check_same_shape(&record, texture)?;
    let overlaps = |other: &Record| other.data.start < record.data.end && record.data.start < other.data.end;
    if at.iter().filter(|a| **a != own).filter_map(|a| Record::read(system, *a).ok()).any(|r| overlaps(&r)) {
        return Err("another texture uses the same data".into());
    }
    let data = graphics.get_mut(record.data.clone()).ok_or("its data is cut off")?;
    let slices = record.slices as usize;
    let per_slice = texture.data.len() / slices;
    for slice in 0..slices {
        let rows = &texture.data[slice * per_slice..(slice + 1) * per_slice];
        record.tiling.put_levels(data, slice, rows).ok_or("its pixels do not fit its size and levels")?;
    }
    Ok(())
}

fn check_same_shape(record: &Record, new: &Texture) -> Result<(), String> {
    let old = (record.width, record.height, record.slices, record.mips);
    if old != (new.width, new.height, new.depth, new.levels) || record.dimension != new.dimension {
        return Err(format!(
            "it is {}×{} with {} slices and {} mip levels, the new one {}×{} with {} slices and {} mip levels; \
             only the same fits",
            old.0, old.1, old.2, old.3, new.width, new.height, new.depth, new.levels
        ));
    }
    if record.format.without_srgb() != new.format.without_srgb() {
        return Err(format!("it is stored as {}, the new one is {}", record.format.name(), new.format.name()));
    }
    if !new.data.len().is_multiple_of(new.depth as usize) {
        return Err("its pixels do not fit its slices".into());
    }
    Ok(())
}

#[cfg(test)]
#[path = "td6_tests.rs"]
mod tests;
