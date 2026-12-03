//! GTA VI compute graphs (`.#cg`) and their data (`.#cgc`): what works out
//! the face of a head (`face_engine/facial_compute_graphs.rpf`) or the body
//! of an animal from the tracks a compute scheme names
//! ([`crate::anim::compute_scheme6`]).
//!
//! A graph and its data are two files of the same name; both have zero in
//! their first eight bytes and carry the same 64-bit key.
//!
//! * The graph (`.#cg`): at `0x10` the length of its program in bytes (32
//!   bits, twice) and at `0x18` the pointer to it, a list of 32-bit words;
//!   at `0x34` five 32-bit numbers, at `0x48` the key, at `0x50` two 16-bit
//!   numbers (7 and 7 or 8 in all files).
//! * The data (`.#cgc`): at `0x20` the key, at `0x28` the length of the data
//!   in bytes; the data is in the system part (pointer at `0x18`) or, for
//!   all but the smallest, in the graphics part: then `0x10` points to a
//!   buffer as the models have them ([`crate::drawable6`]), with the number
//!   of its elements at 8, the bytes of one (4) at 12 and the pointer to the
//!   data at 24.
//!
//! Found by looking at the files (all 518 of each; the keys of the 321 pairs
//! with a name are the same). Not known: the words of the program, the five
//! numbers of the graph (the second and third, and the fourth and fifth, are
//! a length and the same rounded up to 16), and what the data holds (half
//! floats and tables of numbers; no textures, though the buffer's header
//! looks like that of one). So both are described, not run.

use rage_resource::{Resource, ResourceError};

/// Longest program or data that is read.
const MAX_BYTES: usize = 256 << 20;

fn bad(msg: impl Into<String>) -> ResourceError {
    ResourceError::Format(msg.into())
}

/// A compute graph (`.#cg`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ComputeGraph {
    /// What the graph and its data (`.#cgc`) have in common.
    pub key: u64,
    /// The words of the program.
    pub program: Vec<u32>,
    /// The five numbers at `0x34`, whose meaning is not known.
    pub numbers: [u32; 5],
    /// The two numbers at `0x50`.
    pub version: [u16; 2],
}

/// The data of a compute graph (`.#cgc`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GraphData<'a> {
    /// What the data and its graph (`.#cg`) have in common.
    pub key: u64,
    pub data: &'a [u8],
    /// Whether the data is in the graphics part.
    pub in_graphics: bool,
}

/// Whether a program may have this length and capacity in bytes.
fn is_program_len(len: usize, capacity: usize) -> bool {
    len != 0 && len == capacity && len.is_multiple_of(4) && len <= MAX_BYTES
}

/// The length of a graph's program in bytes.
fn program_len(res: &Resource) -> Result<usize, ResourceError> {
    let root = Resource::ROOT;
    let (len, capacity) = (res.u32(root + 0x10)? as usize, res.u32(root + 0x14)? as usize);
    if res.u64(root)? != 0 || !is_program_len(len, capacity) {
        return Err(bad("not a GTA VI compute graph"));
    }
    Ok(len)
}

/// The five numbers at `0x34` of a graph.
fn numbers(res: &Resource) -> Result<[u32; 5], ResourceError> {
    let mut numbers = [0; 5];
    for (i, n) in numbers.iter_mut().enumerate() {
        *n = res.u32(Resource::ROOT + 0x34 + i as u64 * 4)?;
    }
    Ok(numbers)
}

/// Reads a compute graph.
pub fn parse(res: &Resource) -> Result<ComputeGraph, ResourceError> {
    let root = Resource::ROOT;
    let len = program_len(res)?;
    let program = res.bytes(res.u64(root + 0x18)?, len)?;
    let numbers = numbers(res)?;
    Ok(ComputeGraph {
        key: res.u64(root + 0x48)?,
        program: program.as_chunks::<4>().0.iter().map(|w| u32::from_le_bytes(*w)).collect(),
        numbers,
        version: [res.u16(root + 0x50)?, res.u16(root + 0x52)?],
    })
}

/// Where the data is: its buffer, its pointer in the system part (one of the two is zero) and its length.
fn data_place(res: &Resource) -> Result<(u64, u64, usize), ResourceError> {
    let root = Resource::ROOT;
    let (buffer, inline) = (res.u64(root + 0x10)?, res.u64(root + 0x18)?);
    let len = usize::try_from(res.u64(root + 0x28)?).ok().filter(|n| (1..=MAX_BYTES).contains(n));
    let (Some(len), true) = (len, res.u64(root)? == 0 && (buffer == 0) != (inline == 0)) else {
        return Err(bad("not the data of a GTA VI compute graph"));
    };
    Ok((buffer, inline, len))
}

/// The data of a buffer of the graphics part, which must have `len` bytes.
fn buffer_data(res: &Resource, buffer: u64, len: usize) -> Result<&[u8], ResourceError> {
    let (elements, stride) = (res.u32(buffer + 8)? as usize, usize::from(res.u16(buffer + 12)?));
    if elements.checked_mul(stride) != Some(len) {
        return Err(bad("the data of a compute graph has another length than named"));
    }
    res.bytes(res.u64(buffer + 24)?, len)
}

/// Reads the data of a compute graph.
pub fn parse_data(res: &Resource) -> Result<GraphData<'_>, ResourceError> {
    let (buffer, inline, len) = data_place(res)?;
    let key = res.u64(Resource::ROOT + 0x20)?;
    if buffer == 0 {
        return Ok(GraphData { key, data: res.bytes(inline, len)?, in_graphics: false });
    }
    Ok(GraphData { key, data: buffer_data(res, buffer, len)?, in_graphics: true })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SYSTEM: u64 = 0x5000_0000;
    const GRAPHICS: u64 = 0x6000_0000;

    fn put(d: &mut [u8], at: usize, bytes: &[u8]) {
        d[at..at + bytes.len()].copy_from_slice(bytes);
    }

    fn graph() -> Resource {
        let mut d = vec![0u8; 0x80];
        put(&mut d, 0x10, &[8, 0, 0, 0, 8, 0, 0, 0]);
        put(&mut d, 0x18, &(SYSTEM + 0x60).to_le_bytes());
        for i in 0..5u32 {
            put(&mut d, 0x34 + i as usize * 4, &(i + 1).to_le_bytes());
        }
        put(&mut d, 0x48, &0x1122_3344_5566_7788u64.to_le_bytes());
        put(&mut d, 0x50, &[7, 0, 8, 0]);
        put(&mut d, 0x60, &[0x5C, 0, 0, 0, 3, 0, 0, 2]);
        Resource { version: 0, system: d, graphics: Vec::new() }
    }

    /// Data of 8 bytes, in the system part or in a buffer of the graphics part.
    fn data(in_graphics: bool) -> Resource {
        let mut d = vec![0u8; 0x80];
        put(&mut d, 0x20, &0x1122_3344_5566_7788u64.to_le_bytes());
        put(&mut d, 0x28, &8u64.to_le_bytes());
        if !in_graphics {
            put(&mut d, 0x18, &(SYSTEM + 0x30).to_le_bytes());
            put(&mut d, 0x30, &[1, 2, 3, 4, 5, 6, 7, 8]);
            return Resource { version: 0, system: d, graphics: Vec::new() };
        }
        put(&mut d, 0x10, &(SYSTEM + 0x30).to_le_bytes());
        put(&mut d, 0x38, &2u32.to_le_bytes());
        d[0x3C] = 4;
        put(&mut d, 0x48, &GRAPHICS.to_le_bytes());
        Resource { version: 0, system: d, graphics: vec![9, 8, 7, 6, 5, 4, 3, 2] }
    }

    #[test]
    fn a_graph_gives_its_program_and_key() {
        let graph = parse(&graph()).unwrap();
        assert_eq!(graph.key, 0x1122_3344_5566_7788);
        assert_eq!(graph.program, [0x5C, 0x0200_0003]);
        assert_eq!((graph.numbers, graph.version), ([1, 2, 3, 4, 5], [7, 8]));
    }

    #[test]
    fn the_data_is_found_in_either_part() {
        let (system, graphics) = (data(false), data(true));
        let inline = parse_data(&system).unwrap();
        assert_eq!(
            (inline.key, inline.data, inline.in_graphics),
            (0x1122_3344_5566_7788, &[1, 2, 3, 4, 5, 6, 7, 8][..], false)
        );
        let buffer = parse_data(&graphics).unwrap();
        assert_eq!((buffer.key, buffer.data, buffer.in_graphics), (inline.key, &[9, 8, 7, 6, 5, 4, 3, 2][..], true));
    }

    #[test]
    fn damaged_graphs_and_data_are_refused() {
        let change = |mut res: Resource, at: usize, to: u8| {
            res.system[at] = to;
            res
        };
        let message = |res: Resource| parse(&res).unwrap_err().to_string();
        assert_eq!(message(change(graph(), 0x10, 6)), "not a GTA VI compute graph");
        assert_eq!(message(change(graph(), 0, 1)), "not a GTA VI compute graph");
        assert_eq!(message(change(graph(), 0x14, 4)), "not a GTA VI compute graph");
        assert!(parse(&change(graph(), 0x18, 0x7C)).is_err());

        let message = |res: Resource| parse_data(&res).unwrap_err().to_string();
        assert_eq!(message(change(data(false), 0x10, 1)), "not the data of a GTA VI compute graph");
        assert_eq!(message(change(data(false), 0x28, 0)), "not the data of a GTA VI compute graph");
        assert_eq!(message(change(data(true), 0x38, 3)), "the data of a compute graph has another length than named");
        let mut short = data(true);
        short.graphics.pop();
        assert!(parse_data(&short).is_err());
        assert!(parse_data(&change(data(false), 0x28, 0x60)).is_err());
    }
}
