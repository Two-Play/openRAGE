//! The vertex streams of a geometry written from XML.

use super::{Geometry, VertexElement};
use crate::ydr_write::f16_bits;

/// Slots of a vertex declaration, see `ydr_write::rdr2`.
const SLOTS: usize = 52;
const SLOT_POSITION: usize = 0;
const SLOT_NORMAL: usize = 4;
const SLOT_TANGENT: usize = 8;
const SLOT_BINORMAL: usize = 12;
const SLOT_WEIGHTS: usize = 16;
const SLOT_INDICES: usize = 20;
const SLOT_COLOUR: usize = 24;
const SLOT_TEXTURE: usize = 28;

/// One stream of a vertex buffer.
pub struct Stream {
    pub slot: usize,
    /// Bytes of a vertex's value.
    pub size: u8,
    /// The DXGI format of the stream.
    pub dxgi: u8,
    pub data: Vec<u8>,
}

/// The slot of the `n`th element (from 0) with the letter of `element`.
fn slot_of(element: VertexElement, n: usize, colour_semantic: u8) -> Result<usize, String> {
    let (first, count) = match element.letter {
        'P' => (SLOT_POSITION, 1),
        'N' => (SLOT_NORMAL, 1),
        'X' => (SLOT_TANGENT, 2),
        'B' => (SLOT_BINORMAL, 2),
        'W' => (SLOT_WEIGHTS, 2),
        'I' => (SLOT_INDICES, 2),
        // With ColourSemantic 0 the game also has a third colour stream.
        'C' => (SLOT_COLOUR + usize::from(colour_semantic), 3 - usize::from(colour_semantic)),
        'T' => (SLOT_TEXTURE, 8),
        other => return Err(format!("the vertex element {other:?} is not supported (P, N, X, B, W, I, C and T are)")),
    };
    if n >= count {
        return Err(format!("a vertex has more than {count} elements {:?}", element.letter));
    }
    Ok(first + n)
}

/// The size and DXGI format of a stream of elements with format digit `format`.
fn stream_format(format: u8) -> Result<(u8, u8), String> {
    match format {
        2 => Ok((8, 16)),
        3 => Ok((12, 6)),
        4 => Ok((16, 2)),
        5 => Ok((4, 28)),
        6 => Ok((4, 30)),
        7 => Ok((4, 34)),
        8 => Ok((8, 10)),
        9 => Ok((4, 24)),
        other => Err(format!("the vertex format {other} is not supported (2 to 9 are)")),
    }
}

/// The number a 16-bit float stands for.
pub fn half_value(bits: u16) -> f32 {
    let sign = if bits & 0x8000 == 0 { 1.0 } else { -1.0 };
    let (exp, mantissa) = (i32::from((bits >> 10) & 0x1F), f32::from(bits & 0x3FF));
    sign * match exp {
        0 => mantissa * 2f32.powi(-24),
        31 if mantissa == 0.0 => f32::INFINITY,
        31 => f32::NAN,
        _ => (1.0 + mantissa / 1024.0) * 2f32.powi(exp - 15),
    }
}

/// Writes three values (−1..1) and two bits as unsigned 10:10:10:2.
fn pack_1010102(v: &[f32], w: f32) -> [u8; 4] {
    let c = |x: f32| ((x.clamp(-1.0, 1.0) * 0.5 + 0.5) * 1023.0).round() as u32;
    let a = (w.round() as i32 & 3) as u32;
    (c(v[0]) | c(v[1]) << 10 | c(v[2]) << 20 | a << 30).to_le_bytes()
}

fn pack(format: u8, values: &[f32], out: &mut Vec<u8>) {
    match format {
        5 | 6 => out.extend(values.iter().map(|v| v.round().clamp(0.0, 255.0) as u8)),
        7 | 8 => out.extend(values.iter().flat_map(|&v| f16_bits(v).to_le_bytes())),
        9 => out.extend(pack_1010102(values, values.get(3).copied().unwrap_or(0.0))),
        _ => out.extend(values.iter().flat_map(|v| v.to_le_bytes())),
    }
}

/// The game has no use for a position that is no number.
fn check_position(element: VertexElement, values: &[f32]) -> Result<(), String> {
    if element.letter == 'P' && values.iter().any(|v| !v.is_finite()) {
        return Err("a vertex position is not a finite number".into());
    }
    Ok(())
}

/// The streams of `geometry`, in the order of their slots.
pub fn streams(geometry: &Geometry) -> Result<Vec<Stream>, String> {
    let (stride, count) = (geometry.stride(), geometry.vertex_count());
    if geometry.colour_semantic > 1 {
        return Err(format!("the ColourSemantic {} is neither 0 nor 1", geometry.colour_semantic));
    }
    let mut seen = [0usize; 256];
    let mut out = Vec::new();
    let mut at = 0;
    for element in &geometry.layout {
        let n = seen[element.letter as usize & 255];
        seen[element.letter as usize & 255] += 1;
        let (size, dxgi) = stream_format(element.format)?;
        let values = super::vertex_layout_values(*element);
        let mut data = Vec::with_capacity(count * usize::from(size));
        for vertex in geometry.values.chunks_exact(stride) {
            check_position(*element, &vertex[at..at + values])?;
            pack(element.format, &vertex[at..at + values], &mut data);
        }
        out.push(Stream { slot: slot_of(*element, n, geometry.colour_semantic)?, size, dxgi, data });
        at += values;
    }
    out.sort_by_key(|s| s.slot);
    if out.windows(2).any(|w| w[0].slot == w[1].slot) {
        return Err("two vertex elements want the same slot".into());
    }
    if !out.iter().any(|s| s.slot == SLOT_POSITION) {
        return Err("the vertices have no position (P)".into());
    }
    Ok(out)
}

/// The offsets, sizes and formats of `streams` as a declaration holds them,
/// and the bytes of one vertex.
pub fn declaration_fields(streams: &[Stream]) -> ([u32; SLOTS], [u8; SLOTS], [u8; SLOTS], usize) {
    let (mut offsets, mut sizes, mut formats) = ([0u32; SLOTS], [0u8; SLOTS], [0u8; SLOTS]);
    let mut at = 0u32;
    for s in streams {
        offsets[s.slot] = at;
        sizes[s.slot] = s.size;
        formats[s.slot] = s.dxgi;
        at += s.data.len() as u32;
    }
    (offsets, sizes, formats, streams.iter().map(|s| usize::from(s.size)).sum())
}
