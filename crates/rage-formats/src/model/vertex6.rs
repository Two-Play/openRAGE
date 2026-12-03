//! GTA VI vertex buffer lists (`.#vert`): the vertices of static vehicle
//! props (`levels/americas/props/vehicles_static`), without triangles.
//!
//! The root has zero in its first eight bytes, at 16 a pointer to a list of
//! pointers and at 24 and 26 how many there are (16 bits, twice). Each is a
//! vertex buffer as the models have them ([`crate::drawable6`]):
//!
//! * at 8 the number of elements, at 12 the bytes of one (4), at 24 the
//!   pointer to the data in the graphics part, at 64 a pointer to the format;
//! * the format has, for each of 52 parts of a vertex: its offset in the data
//!   (4 bytes each from 0), its size (a byte each from `0xD0`, 0 for a part
//!   the vertices do not have) and its encoding (a byte each from `0x104`);
//!   the word at `0x138` has its lowest bit set and the vertex count from
//!   bit 10 on. The data holds all positions, then the next part of all, …
//! * the data starts with 128 bytes: at 96 a bias and at 112 a scale for the
//!   positions (three floats each), at 108 the order of their axes, at 124
//!   the scale of 16-bit texture coordinates.
//!
//! Positions (part 0) are 64 bits of fixed point here (24, 24 and 16 bits),
//! texture coordinates (part 28) two floats or two 16-bit numbers, what
//! shades a vertex (part 24) four bytes; all as in the models.
//!
//! Found by looking at the files (611 of them, 3440 buffers), with the
//! models' reader as the key. Not known: which model a file belongs to and
//! where its triangles are (the files have hashes for names), what the other
//! parts hold (4, 9, 25, 26, 29 to 33), and the table at the start of the
//! data. So the vertices are points, not a mesh.

use rage_core::bytes::LeRead;
use rage_resource::{Resource, ResourceError};

/// Parts a vertex can have.
const PARTS: usize = 52;
const SIZES: u64 = 0xD0;
const ENCODINGS: u64 = 0x104;
const FLAGS: u64 = 0x138;
/// Bytes of the data before the first part.
const DATA_HEADER: usize = 128;
const POSITION: usize = 0;
const SHADING: usize = 24;
const TEXCOORD: usize = 28;
const MAX_BUFFERS: usize = 4096;
const MAX_VERTICES: usize = 1_000_000;
const MAX_BYTES: usize = 256 << 20;

fn bad(msg: impl Into<String>) -> ResourceError {
    ResourceError::Format(msg.into())
}

/// A part of the vertices of a buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VertexPart {
    /// Which of the 52 parts: 0 the position, 24 the shading, 28 the first
    /// texture coordinates.
    pub slot: usize,
    /// Bytes per vertex.
    pub size: u8,
    pub encoding: u8,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct VertexBuffer {
    pub parts: Vec<VertexPart>,
    pub positions: Vec<[f32; 3]>,
    /// The first texture coordinates; empty when the buffer has none or of an unknown kind.
    pub uvs: Vec<[f32; 2]>,
    /// What shades a vertex (see [`crate::drawable::Mesh::shading`]); empty when the buffer has none.
    pub shading: Vec<[u8; 4]>,
}

impl VertexBuffer {
    /// The corners with the lowest and the highest coordinates.
    pub fn bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        let first = *self.positions.first()?;
        Some(self.positions.iter().fold((first, first), |(min, max), p| {
            (std::array::from_fn(|k| min[k].min(p[k])), std::array::from_fn(|k| max[k].max(p[k])))
        }))
    }
}

/// What a part holds, for those that are known.
pub fn part_name(slot: usize) -> Option<&'static str> {
    Some(match slot {
        POSITION => "position",
        SHADING => "shading",
        TEXCOORD => "texture coordinates",
        _ => return None,
    })
}

/// The data of a buffer and where its parts are.
struct Data<'a> {
    bytes: &'a [u8],
    parts: Vec<(VertexPart, usize)>,
    count: usize,
}

impl<'a> Data<'a> {
    /// All vertices' elements of a part, if it has this size and encoding.
    fn part(&self, slot: usize, size: u8, encoding: u8) -> Option<&'a [u8]> {
        let (_, offset) = self.parts.iter().find(|(p, _)| *p == VertexPart { slot, size, encoding })?;
        self.bytes.get(*offset..*offset + self.count * usize::from(size))
    }

    fn f32(&self, at: usize) -> Result<f32, ResourceError> {
        self.bytes.f32_at(at).filter(|v| v.is_finite()).ok_or_else(|| bad("a vertex buffer without its numbers"))
    }

    /// Three floats in a row.
    fn vector(&self, at: usize) -> Result<[f32; 3], ResourceError> {
        Ok([self.f32(at)?, self.f32(at + 4)?, self.f32(at + 8)?])
    }

    /// Fixed point: 24 bits, 24 bits (the lowest byte and two more above the
    /// first number) and 16 bits, times a scale, plus a bias.
    fn positions(&self) -> Result<Vec<[f32; 3]>, ResourceError> {
        let numbers = self.part(POSITION, 8, 16).ok_or_else(|| bad("positions of an unknown kind"))?;
        let (bias, scale) = (self.vector(96)?, self.vector(112)?);
        let axes = self.bytes.u32_at(108).filter(|a| *a <= 2).ok_or_else(|| bad("an unknown order of the axes"))?;
        Ok(numbers.as_chunks::<8>().0.iter().map(|c| position(u64::from_le_bytes(*c), bias, scale, axes)).collect())
    }

    fn uvs(&self) -> Vec<[f32; 2]> {
        if let Some(floats) = self.part(TEXCOORD, 8, 16) {
            let float = |c: &[u8; 8], at: usize| f32::from_le_bytes([c[at], c[at + 1], c[at + 2], c[at + 3]]);
            return floats.as_chunks::<8>().0.iter().map(|c| [float(c, 0), float(c, 4)]).collect();
        }
        let Some(numbers) = self.part(TEXCOORD, 4, 38) else { return Vec::new() };
        let scale = self.bytes.f32_at(124).filter(|s| s.is_finite()).unwrap_or(1.0);
        let number = |a: u8, b: u8| (f32::from(i16::from_le_bytes([a, b])) / 32767.0).max(-1.0) * scale;
        numbers.as_chunks::<4>().0.iter().map(|c| [number(c[0], c[1]), number(c[2], c[3])]).collect()
    }
}

/// A position of fixed point numbers `q`, with its axes in the usual order.
fn position(q: u64, bias: [f32; 3], scale: [f32; 3], axes: u32) -> [f32; 3] {
    let parts = [q >> 8 & 0xFF_FFFF, (q >> 32 & 0xFFFF) << 8 | q & 0xFF, q >> 48];
    let p: [f32; 3] = std::array::from_fn(|k| (f64::from(bias[k]) + f64::from(scale[k]) * parts[k] as f64) as f32);
    match axes {
        0 => [p[2], p[1], p[0]],
        1 => [p[1], p[2], p[0]],
        _ => p,
    }
}

/// The data of the buffer at `at`, with the 128 bytes before the parts.
fn data_bytes(res: &Resource, at: u64) -> Result<&[u8], ResourceError> {
    let (elements, stride) = (res.u32(at + 8)? as usize, usize::from(res.u16(at + 12)?));
    let len = elements.checked_mul(stride).filter(|n| (DATA_HEADER..=MAX_BYTES).contains(n));
    res.bytes(res.u64(at + 24)?, len.ok_or_else(|| bad("a vertex buffer of an impossible size"))?)
}

/// How many vertices a format says its buffer has.
fn vertex_count(res: &Resource, format: u64) -> Result<usize, ResourceError> {
    let flags = res.u32(format + FLAGS)?;
    let count = (flags >> 10) as usize;
    if flags & 1 == 0 || !(1..=MAX_VERTICES).contains(&count) {
        return Err(bad("an impossible vertex count"));
    }
    Ok(count)
}

/// The parts that `count` vertices have by a format, and where each starts in data of `len` bytes.
fn parts(res: &Resource, format: u64, count: usize, len: usize) -> Result<Vec<(VertexPart, usize)>, ResourceError> {
    let (sizes, encodings) = (res.bytes(format + SIZES, PARTS)?, res.bytes(format + ENCODINGS, PARTS)?);
    let mut parts = Vec::new();
    for slot in (0..PARTS).filter(|slot| sizes[*slot] != 0) {
        let offset = res.u32(format + slot as u64 * 4)? as usize;
        if offset < DATA_HEADER || offset + count * usize::from(sizes[slot]) > len {
            return Err(bad(format!("part {slot} of the vertices lies outside their buffer")));
        }
        parts.push((VertexPart { slot, size: sizes[slot], encoding: encodings[slot] }, offset));
    }
    Ok(parts)
}

fn buffer(res: &Resource, at: u64) -> Result<VertexBuffer, ResourceError> {
    let bytes = data_bytes(res, at)?;
    let format = res.u64(at + 64)?;
    let count = vertex_count(res, format)?;
    let data = Data { bytes, parts: parts(res, format, count, bytes.len())?, count };
    Ok(VertexBuffer {
        positions: data.positions()?,
        uvs: data.uvs(),
        shading: data.part(SHADING, 4, 28).map(|all| all.as_chunks::<4>().0.to_vec()).unwrap_or_default(),
        parts: data.parts.into_iter().map(|(part, _)| part).collect(),
    })
}

/// Whether a root that starts with `first` can have a list of `count` buffers.
fn is_list(first: u64, count: usize, capacity: usize) -> bool {
    first == 0 && count != 0 && count == capacity && count <= MAX_BUFFERS
}

/// Where the list of pointers to the buffers is and how many it has.
fn list(res: &Resource) -> Result<(u64, usize), ResourceError> {
    let root = Resource::ROOT;
    let (count, capacity) = (usize::from(res.u16(root + 24)?), usize::from(res.u16(root + 26)?));
    if !is_list(res.u64(root)?, count, capacity) {
        return Err(bad("not a GTA VI vertex buffer list"));
    }
    Ok((res.u64(root + 16)?, count))
}

/// Reads the vertex buffers of a list.
pub fn parse(res: &Resource) -> Result<Vec<VertexBuffer>, ResourceError> {
    let (list, count) = list(res)?;
    let mut left = MAX_VERTICES * 4;
    let mut buffers = Vec::with_capacity(count);
    for i in 0..count as u64 {
        let buffer = buffer(res, res.u64(list + i * 8)?)?;
        // Entries can name the same data; not without limit.
        left = left.checked_sub(buffer.positions.len()).ok_or_else(|| bad("too many vertices"))?;
        buffers.push(buffer);
    }
    Ok(buffers)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SYSTEM: u64 = 0x5000_0000;
    const GRAPHICS: u64 = 0x6000_0000;

    fn put(d: &mut [u8], at: usize, bytes: &[u8]) {
        d[at..at + bytes.len()].copy_from_slice(bytes);
    }

    /// One buffer of two vertices: positions, shading and 16-bit texture coordinates.
    fn list() -> Resource {
        let mut s = vec![0u8; 0x300];
        put(&mut s, 16, &(SYSTEM + 0x40).to_le_bytes());
        put(&mut s, 24, &[1, 0, 1, 0]);
        put(&mut s, 0x40, &(SYSTEM + 0x80).to_le_bytes());
        // 128 bytes before the parts, then 2 × (8 + 4 + 4) bytes.
        put(&mut s, 0x88, &40u32.to_le_bytes());
        put(&mut s, 0x8C, &4u16.to_le_bytes());
        put(&mut s, 0x98, &GRAPHICS.to_le_bytes());
        put(&mut s, 0xC0, &(SYSTEM + 0x100).to_le_bytes());
        let format = 0x100;
        for slot in 0..PARTS {
            put(&mut s, format + slot * 4, &128u32.to_le_bytes());
        }
        for (slot, offset, size, encoding) in [(0, 128u32, 8, 16), (24, 144, 4, 28), (28, 152, 4, 38)] {
            put(&mut s, format + slot * 4, &offset.to_le_bytes());
            s[format + 0xD0 + slot] = size;
            s[format + 0x104 + slot] = encoding;
        }
        put(&mut s, format + 0x138, &(2u32 << 10 | 0x31).to_le_bytes());

        let mut g = vec![0u8; 160];
        for (i, v) in [10.0f32, 20.0, 30.0].into_iter().enumerate() {
            put(&mut g, 96 + i * 4, &v.to_le_bytes());
        }
        put(&mut g, 108, &2u32.to_le_bytes());
        for (i, v) in [0.5f32, 0.25, 2.0].into_iter().enumerate() {
            put(&mut g, 112 + i * 4, &v.to_le_bytes());
        }
        put(&mut g, 124, &4.0f32.to_le_bytes());
        // The second vertex: 2, 0x010003 and 5 as fixed point.
        put(&mut g, 136, &(5u64 << 48 | 0x0100 << 32 | 2 << 8 | 3).to_le_bytes());
        put(&mut g, 148, &[1, 2, 3, 4]);
        put(&mut g, 156, &32767i16.to_le_bytes());
        put(&mut g, 158, &(-32767i16).to_le_bytes());
        Resource { version: 0, system: s, graphics: g }
    }

    #[test]
    fn a_buffer_gives_its_points_and_parts() {
        let buffers = parse(&list()).unwrap();
        let b = &buffers[0];
        assert_eq!(buffers.len(), 1);
        assert_eq!(b.positions, [[10.0, 20.0, 30.0], [11.0, 20.0 + 0.25 * 65539.0, 40.0]]);
        assert_eq!(b.uvs, [[0.0, 0.0], [4.0, -4.0]]);
        assert_eq!(b.shading, [[0; 4], [1, 2, 3, 4]]);
        assert_eq!(
            b.parts.iter().map(|p| (p.slot, p.size, p.encoding)).collect::<Vec<_>>(),
            [(0, 8, 16), (24, 4, 28), (28, 4, 38)]
        );
        assert_eq!(b.bounds(), Some(([10.0, 20.0, 30.0], [11.0, 16404.75, 40.0])));
        assert_eq!((part_name(0), part_name(28), part_name(9)), (Some("position"), Some("texture coordinates"), None));
    }

    #[test]
    fn the_axes_can_be_stored_in_another_order() {
        let mut res = list();
        res.graphics[108] = 0;
        assert_eq!(parse(&res).unwrap()[0].positions[1], [40.0, 16404.75, 11.0]);
        res.graphics[108] = 1;
        assert_eq!(parse(&res).unwrap()[0].positions[1], [16404.75, 40.0, 11.0]);
    }

    #[test]
    fn float_texture_coordinates_are_read_and_unknown_ones_left_out() {
        let mut res = list();
        // Shading gives way to 8 bytes of texture coordinates.
        res.system[0x100 + 0xD0 + 24] = 0;
        put(&mut res.system, 0x100 + 28 * 4, &144u32.to_le_bytes());
        res.system[0x100 + 0xD0 + 28] = 8;
        res.system[0x100 + 0x104 + 28] = 16;
        put(&mut res.graphics, 144, &1.5f32.to_le_bytes());
        put(&mut res.graphics, 148, &0f32.to_le_bytes());
        let b = &parse(&res).unwrap()[0];
        assert_eq!((b.uvs[0], b.shading.len()), ([1.5, 0.0], 0));
        res.system[0x100 + 0x104 + 28] = 99;
        assert!(parse(&res).unwrap()[0].uvs.is_empty());
    }

    #[test]
    fn damaged_lists_are_refused() {
        let message = |res: &Resource| parse(res).unwrap_err().to_string();
        let mut other = list();
        other.system[26] = 2;
        assert_eq!(message(&other), "not a GTA VI vertex buffer list");
        let mut count = list();
        count.system[0x100 + 0x138] = 0x30;
        assert_eq!(message(&count), "an impossible vertex count");
        let mut outside = list();
        put(&mut outside.system, 0x100 + 28 * 4, &156u32.to_le_bytes());
        assert_eq!(message(&outside), "part 28 of the vertices lies outside their buffer");
        let mut kind = list();
        kind.system[0x100 + 0x104] = 6;
        assert_eq!(message(&kind), "positions of an unknown kind");
        let mut axes = list();
        axes.graphics[108] = 3;
        assert_eq!(message(&axes), "an unknown order of the axes");
        let mut short = list();
        short.graphics.truncate(100);
        assert!(parse(&short).is_err());
        let mut small = list();
        put(&mut small.system, 0x88, &8u32.to_le_bytes());
        assert_eq!(message(&small), "a vertex buffer of an impossible size");
        assert!(parse(&Resource { version: 0, system: vec![0; 8], graphics: Vec::new() }).is_err());
    }
}
