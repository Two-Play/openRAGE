//! The tables of a container: its sections, the schema of its structs and
//! enums, and its blocks.

use std::collections::HashMap;

use rage_core::bytes::LeRead;

use super::{Member, PsinError, Struct, be32, invalid};

/// The sections of a container by their tag, from `first` to the end.
pub(super) fn read_sections(data: &[u8], first: usize) -> Result<HashMap<&[u8], &[u8]>, PsinError> {
    let mut sections: HashMap<&[u8], &[u8]> = HashMap::new();
    let mut at = first;
    while let Some(tag) = data.get(at..at + 4) {
        let size = be32(data, at + 4).ok_or_else(|| invalid("truncated section"))?;
        let payload = (size >= 8).then(|| data.get(at + 8..at + size)).flatten();
        sections.insert(tag, payload.ok_or_else(|| invalid("the file is cut off inside a section"))?);
        at += size;
    }
    Ok(sections)
}

/// How many headers a schema section has: the one count whose headers and
/// the elements they announce fill it exactly.
pub(super) fn header_count(d: &[u8], header: usize, element: usize, count_at: usize, wide: bool) -> Option<usize> {
    if d.is_empty() {
        return Some(0);
    }
    let mut elements = 0usize;
    for k in 1..=d.len() / header {
        let at = header * (k - 1) + count_at;
        elements += if wide { d.u32_at(at)? as usize } else { usize::from(d.u16_at(at)?) };
        if header * k + element * elements == d.len() {
            return Some(k);
        }
    }
    None
}

/// The structs (`LSCH`) and the enums (`LENM`, if there is one).
#[allow(clippy::type_complexity)]
pub(super) fn read_schema(
    sections: &HashMap<&[u8], &[u8]>,
) -> Result<(HashMap<u32, Struct>, HashMap<u32, Vec<(i64, u32)>>), PsinError> {
    let structs = read_structs(sections[&b"LSCH"[..]])?;
    let mut enums = HashMap::new();
    if let Some(lenm) = sections.get(&b"LENM"[..]) {
        enums = read_enums(lenm)?;
    }
    Ok((structs, enums))
}

/// The structs of an `LSCH` section: headers of 32 bytes, then all their
/// members of 16.
fn read_structs(lsch: &[u8]) -> Result<HashMap<u32, Struct>, PsinError> {
    let count = header_count(lsch, 32, 16, 30, false).ok_or_else(|| invalid("no struct count fills LSCH"))?;
    let mut structs = HashMap::new();
    let mut member = 32 * count;
    for h in lsch[..32 * count].as_chunks::<32>().0 {
        let members = (0..usize::from(u16::from_le_bytes([h[30], h[31]])))
            .map(|i| member_at(&lsch[member + 16 * i..member + 16 * i + 16]))
            .collect::<Vec<_>>();
        member += 16 * members.len();
        let (name, size) = (h.u32_at(0).unwrap_or(0), h.u32_at(24).unwrap_or(0) as usize);
        structs.insert(name, Struct { size, align: 1 << h[9].min(4), members });
    }
    Ok(structs)
}

/// A member of 16 bytes.
fn member_at(m: &[u8]) -> Member {
    Member {
        name: m.u32_at(0).unwrap_or(0),
        offset: m.u32_at(4).unwrap_or(0) as usize,
        kind: m[8],
        index: usize::from(m.u16_at(10).unwrap_or(0)),
        reference: m.u32_at(12).unwrap_or(0),
    }
}

/// The enums of an `LENM` section: headers of 24 bytes, then all their
/// values of 16.
fn read_enums(lenm: &[u8]) -> Result<HashMap<u32, Vec<(i64, u32)>>, PsinError> {
    let count = header_count(lenm, 24, 16, 16, true).ok_or_else(|| invalid("no enum count fills LENM"))?;
    let mut enums = HashMap::new();
    let mut value = 24 * count;
    for h in lenm[..24 * count].as_chunks::<24>().0 {
        let n = h.u32_at(16).unwrap_or(0) as usize;
        let values = lenm[value..value + 16 * n]
            .as_chunks::<16>()
            .0
            .iter()
            .map(|v| (v.u64_at(0).unwrap_or(0) as i64, v.u32_at(8).unwrap_or(0)))
            .collect();
        value += 16 * n;
        enums.insert(h.u32_at(0).unwrap_or(0), values);
    }
    Ok(enums)
}

/// A word of the block table, if `fits` says it lies before the first
/// section.
fn table_word(data: &[u8], at: usize, fits: bool, msg: &str) -> Result<u32, PsinError> {
    data.u32_at(at).filter(|_| fits).ok_or_else(|| invalid(msg))
}

/// The blocks from the block table: type, offset in the file, size.
pub(super) fn read_blocks(data: &[u8], first: usize) -> Result<Vec<(u32, usize, usize)>, PsinError> {
    let mut rows = Vec::new();
    let mut at = 8;
    loop {
        let kind = table_word(data, at, at + 8 <= first, "block table without end")?;
        if kind == 0x7070_7070 {
            break;
        }
        let size = table_word(data, at + 4, at + 16 <= first, "block table cut off")?;
        rows.push((kind, size as usize));
        at += 16;
    }
    place_blocks(rows, at.next_multiple_of(16), first)
}

/// Gives the blocks their places from `at` on, each padded to 16 bytes; all
/// must end before the first section.
fn place_blocks(rows: Vec<(u32, usize)>, mut at: usize, first: usize) -> Result<Vec<(u32, usize, usize)>, PsinError> {
    let mut blocks = Vec::with_capacity(rows.len());
    for (kind, size) in rows {
        if at + size > first {
            return Err(invalid("a block ends after the first section"));
        }
        blocks.push((kind, at, size));
        at += size.next_multiple_of(16);
    }
    Ok(blocks)
}

/// The number of the root block (`LRSC`), which must be a struct.
pub(super) fn find_root(
    sections: &HashMap<&[u8], &[u8]>,
    blocks: &[(u32, usize, usize)],
    structs: &HashMap<u32, Struct>,
) -> Result<usize, PsinError> {
    let lrsc = sections.get(&b"LRSC"[..]).filter(|s| s.starts_with(b"0DRP"));
    let root = lrsc.and_then(|s| s.u32_at(0x10)).ok_or_else(|| invalid("no root (LRSC section)"))? as usize;
    match blocks.get(root.wrapping_sub(1)) {
        Some((kind, ..)) if structs.contains_key(kind) => Ok(root),
        _ => Err(invalid("the root is not a struct block")),
    }
}
