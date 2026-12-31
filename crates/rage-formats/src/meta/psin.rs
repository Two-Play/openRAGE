//! GTA VI metadata containers (`PSIN` with an `LSCH` schema).
//!
//! The successor of the PSO files of GTA V and RDR2 ([`crate::pso`]): the
//! same magic, another layout. Little-endian, except the offset of the first
//! section and the section sizes.
//!
//! - `PSIN`, then the big-endian offset of the first section.
//! - From 8 on, the block table: rows of 16 bytes (type, size, eight `AA`),
//!   ended by `70` bytes up to the next 16-byte boundary. A block's type is
//!   the name hash of a struct, a member type below `0x100`, or `0x100 + n`.
//!   The blocks follow in this order, each padded to 16 bytes, numbered
//!   from 1.
//! - Sections up to the end of the file, each a tag and its big-endian size
//!   (tag and size included): `LSCH` (structs of 32 bytes, then all their
//!   members of 16), `LENM` (enums of 24 bytes, then all their values of 16),
//!   `LRSC` (`0DRP`, and at 16 the number of the root block), and others
//!   that are not needed to read the data.
//!
//! A pointer is 64 bits: the block number in the low 20 (0: none), the byte
//! offset in that block above. Names are hashes (case-sensitive joaat); the
//! names themselves are not in the files, so the XML shows `hash_…`.
//!
//! The layout was worked out by the Leonida project (`docs/psin.md`,
//! `tools/psin_data.py`, GPL-3.0), which this reader follows.

use std::collections::{HashMap, HashSet};

use rage_core::bytes::LeRead;

use super::edit::{self, Code, Part};
use crate::xml::{self, Writer};

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum PsinError {
    #[error("invalid PSIN file: {0}")]
    Invalid(String),
}

fn invalid(msg: impl Into<String>) -> PsinError {
    PsinError::Invalid(msg.into())
}

mod access;
mod schema;

pub use access::{Items, Pairs};

#[cfg(test)]
use schema::header_count;

/// The member that describes the elements of an array or map.
const ELEMENT: u32 = 0x100;
/// Pointers nest at most this deep.
const MAX_DEPTH: usize = 64;

#[derive(Debug, Clone, Copy)]
struct Member {
    name: u32,
    offset: usize,
    kind: u8,
    /// For an array: which member of the struct describes its elements. For flags: how many there are.
    index: usize,
    /// A struct or enum name, a length, or a map's key and value members.
    reference: u32,
}

#[derive(Debug, Clone)]
struct Struct {
    size: usize,
    align: usize,
    members: Vec<Member>,
}

/// A parsed container.
#[derive(Debug)]
pub struct Psin<'a> {
    data: &'a [u8],
    structs: HashMap<u32, Struct>,
    /// Per enum: value and the hash of its name.
    enums: HashMap<u32, Vec<(i64, u32)>>,
    /// Per block: type, offset in the file, size.
    blocks: Vec<(u32, usize, usize)>,
    root: usize,
}

/// Whether this is a container of the GTA VI kind: `PSIN`, and `LSCH` where
/// the header says the sections start.
pub fn is_psin(data: &[u8]) -> bool {
    data.starts_with(b"PSIN") && be32(data, 4).and_then(|first| data.get(first..first + 4)) == Some(b"LSCH")
}

fn be32(d: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_be_bytes(d.get(at..at + 4)?.try_into().ok()?) as usize)
}

pub fn parse(data: &[u8]) -> Result<Psin<'_>, PsinError> {
    if !is_psin(data) {
        return Err(invalid("no LSCH section"));
    }
    let first = be32(data, 4).ok_or_else(|| invalid("truncated"))?;
    let sections = schema::read_sections(data, first)?;
    let (structs, enums) = schema::read_schema(&sections)?;
    // The block table, then the blocks.
    let blocks = schema::read_blocks(data, first)?;
    let root = schema::find_root(&sections, &blocks, &structs)?;
    Ok(Psin { data, structs, enums, blocks, root })
}

fn hash_name(hash: u32) -> String {
    format!("hash_{hash:08X}")
}

impl Psin<'_> {
    /// The name (as a hash) of the root struct.
    pub fn root_type(&self) -> String {
        hash_name(self.blocks[self.root - 1].0)
    }

    pub fn to_xml(&self) -> (String, Vec<String>) {
        self.write(Writer::new()).finish()
    }

    fn write(&self, mut w: Writer) -> Writer {
        let (kind, at, _) = self.blocks[self.root - 1];
        let name = hash_name(kind);
        let mut open = HashSet::new();
        self.members(&mut w, 0, &name, &name, kind, at, &mut open);
        w
    }

    /// Size of a member's value in its struct, if its type is understood.
    fn size_of(&self, m: &Member) -> Option<usize> {
        if let Some((size, _)) = wide_flags(m) {
            return Some(size);
        }
        Some(match m.kind {
            0x01 | 0x10 | 0x11 | 0x60 | 0x63 => 1,
            0x12 | 0x13 | 0x20 | 0x61 | 0x64 => 2,
            0x14 | 0x15 | 0x21 | 0x4A | 0x4B | 0x4D | 0x62 | 0x65 => 4,
            0x07 | 0x08 | 0x16 | 0x17 | 0x30 | 0x42 | 0x4F | 0x68 => 8,
            0x32 => 12,
            0x0C | 0x0D | 0x31 | 0x33 | 0x34 | 0x35 | 0x44 | 0x52 | 0x5C | 0x73 | 0x75 => 16,
            0x71 => 24,
            0x36 => 64,
            0x05 => self.structs.get(&m.reference)?.size,
            0x40 => m.reference as usize,
            _ => return None,
        })
    }

    fn align_of(&self, m: &Member) -> usize {
        match m.kind {
            0x05 => self.structs.get(&m.reference).map_or(8, |s| s.align),
            0x0C | 0x0D | 0x31 | 0x33 | 0x34 | 0x35 | 0x36 => 16,
            0x32 => 4,
            0x40 => 1,
            0x63..=0x65 => 1 << (m.kind - 0x63),
            _ => self.size_of(m).filter(|n| matches!(n, 1 | 2 | 4)).unwrap_or(8),
        }
    }

    /// Where a pointer leads: the block's type, the offset in the file, and
    /// the end of the block. `None` for no target or one outside its block.
    fn pointer(&self, at: usize) -> Option<(u32, usize, usize)> {
        self.resolve(self.data.u64_at(at)?)
    }

    /// Where the pointer `v` leads, like [`Self::pointer`].
    fn resolve(&self, v: u64) -> Option<(u32, usize, usize)> {
        let (number, offset) = ((v & 0xF_FFFF) as usize, usize::try_from(v >> 20).ok()?);
        let (kind, base, size) = *self.blocks.get(number.checked_sub(1)?)?;
        (offset < size).then_some((kind, base + offset, base + size))
    }

    /// The end of the block that holds `at`.
    fn block_end(&self, at: usize) -> Option<usize> {
        self.blocks.iter().find(|(_, base, size)| (*base..*base + *size).contains(&at)).map(|(_, b, s)| b + s)
    }

    fn string_at(&self, at: usize, end: usize) -> Option<String> {
        let bytes = self.data.get(at..end)?;
        let len = bytes.iter().position(|b| *b == 0)?;
        Some(String::from_utf8_lossy(&bytes[..len]).into_owned())
    }

    fn floats(&self, at: usize, n: usize) -> Option<Vec<String>> {
        (0..n).map(|i| Some(xml::float(f32::from_bits(self.data.u32_at(at + 4 * i)?)))).collect()
    }

    /// Writes a struct: its members between an opening and a closing tag.
    #[allow(clippy::too_many_arguments)]
    fn members(
        &self,
        w: &mut Writer,
        level: usize,
        tag: &str,
        name: &str,
        kind: u32,
        at: usize,
        open: &mut HashSet<(u32, usize)>,
    ) {
        let Some(s) = self.structs.get(&kind) else {
            return w.error(level, format!("{name}: struct {} is not described in this file", hash_name(kind)));
        };
        if self.data.len() < at + s.size {
            return w.error(level, format!("{name}: outside the file"));
        }
        // A struct that points back to itself, or far too deep.
        if open.len() > MAX_DEPTH || !open.insert((kind, at)) {
            return w.error(level, format!("{name}: refers back to itself"));
        }
        if s.members.iter().all(|m| m.name == ELEMENT) {
            w.empty(level, tag);
        } else {
            w.open(level, tag);
            for m in s.members.iter().filter(|m| m.name != ELEMENT) {
                if w.full() {
                    break;
                }
                self.value(w, level + 1, &hash_name(m.name), m, &s.members, at + m.offset, open);
            }
            w.close(level, name);
        }
        open.remove(&(kind, at));
    }

    /// Writes one value: a member of a struct, or an element of an array.
    #[allow(clippy::too_many_arguments)]
    fn value(
        &self,
        w: &mut Writer,
        level: usize,
        name: &str,
        m: &Member,
        members: &[Member],
        at: usize,
        open: &mut HashSet<(u32, usize)>,
    ) {
        if let Some(text) = self.number_text(m.kind, at) {
            return match text {
                Some(v) => {
                    if let Some(code) = number_code(m.kind) {
                        w.mark_value(level, code, at as u64);
                    }
                    w.value(level, name, &v)
                }
                None => outside(w, level, name),
            };
        }
        match m.kind {
            0x30 | 0x32 | 0x31 | 0x33 | 0x34 | 0x35 | 0x0C | 0x0D | 0x36 => {
                self.float_value(w, level, name, m.kind, at)
            }
            0x60 | 0x61 | 0x63 | 0x64 | 0x62 | 0x65 | 0x68 => self.enumeration(w, level, name, m, at),
            0x05 | 0x07 => self.struct_value(w, level, name, m, at, open),
            0x42 | 0x44 | 0x40 => self.text_value(w, level, name, m, at),
            0x50 | 0x53 | 0x54 | 0x5C | 0x52 => self.array(w, level, name, m, members, at, open),
            0x71 | 0x73 | 0x75 => self.map(w, level, name, m, members, at, open),
            other => w.error(level, format!("{name}: type {other:#04x} is not understood")),
        }
    }

    /// The text of a scalar member: `None` for other kinds, `Some(None)` when it lies outside the file.
    fn number_text(&self, kind: u8, at: usize) -> Option<Option<String>> {
        self.byte_text(kind, at)
            .or_else(|| self.word_text(kind, at))
            .or_else(|| self.dword_text(kind, at))
            .or_else(|| self.qword_text(kind, at))
    }

    fn byte_text(&self, kind: u8, at: usize) -> Option<Option<String>> {
        let d = self.data;
        Some(match kind {
            0x01 => d.get(at).map(|b| (*b != 0).to_string()),
            0x10 => d.get(at).map(|b| (*b as i8).to_string()),
            0x11 => d.get(at).map(u8::to_string),
            _ => return None,
        })
    }

    fn word_text(&self, kind: u8, at: usize) -> Option<Option<String>> {
        let d = self.data;
        Some(match kind {
            0x12 => d.u16_at(at).map(|v| (v as i16).to_string()),
            0x13 => d.u16_at(at).map(|v| v.to_string()),
            0x20 => d.u16_at(at).map(|v| xml::float(half(v))),
            _ => return None,
        })
    }

    fn dword_text(&self, kind: u8, at: usize) -> Option<Option<String>> {
        let d = self.data;
        Some(match kind {
            0x14 => d.u32_at(at).map(|v| (v as i32).to_string()),
            0x15 => d.u32_at(at).map(|v| v.to_string()),
            0x21 => self.floats(at, 1).map(|f| f[0].clone()),
            0x4A | 0x4B | 0x4D => d.u32_at(at).map(|v| format!("0x{v:08X}")),
            _ => return None,
        })
    }

    fn qword_text(&self, kind: u8, at: usize) -> Option<Option<String>> {
        let d = self.data;
        Some(match kind {
            0x16 | 0x08 => d.u64_at(at).map(|v| (v as i64).to_string()),
            0x17 => d.u64_at(at).map(|v| v.to_string()),
            0x4F => d.u64_at(at).map(|v| format!("0x{v:016X}")),
            _ => return None,
        })
    }

    /// Floats: a vector of two to four as attributes, or a 4 x 4 matrix.
    fn float_value(&self, w: &mut Writer, level: usize, name: &str, kind: u8, at: usize) {
        if kind != 0x36 {
            return self.vector_value(w, level, name, kind, at);
        }
        match self.floats(at, 16) {
            Some(f) => {
                w.mark(level, Part::Numbers, Code::Float, || (0..16).map(|i| (at + 4 * i) as u64).collect());
                w.raw_array(level, name, &f, 4)
            }
            None => outside(w, level, name),
        }
    }

    fn vector_value(&self, w: &mut Writer, level: usize, name: &str, kind: u8, at: usize) {
        let n = match kind {
            0x30 => 2,
            0x32 => 3,
            _ => 4,
        };
        match self.floats(at, n) {
            Some(f) => {
                let parts: Vec<String> =
                    f.iter().zip(["x", "y", "z", "w"]).map(|(v, axis)| format!("{axis}=\"{v}\"")).collect();
                w.mark_axes(level, n, at as u64);
                w.empty(level, &format!("{name} {}", parts.join(" ")));
            }
            None => outside(w, level, name),
        }
    }

    /// A struct inline, or behind a pointer that names its type.
    fn struct_value(
        &self,
        w: &mut Writer,
        level: usize,
        name: &str,
        m: &Member,
        at: usize,
        open: &mut HashSet<(u32, usize)>,
    ) {
        if m.kind == 0x05 {
            return self.members(w, level, name, name, m.reference, at, open);
        }
        self.struct_pointer_value(w, level, name, at, open)
    }

    /// A pointer to a struct whose type it names.
    fn struct_pointer_value(
        &self,
        w: &mut Writer,
        level: usize,
        name: &str,
        at: usize,
        open: &mut HashSet<(u32, usize)>,
    ) {
        match self.pointer(at) {
            Some((kind, target, _)) => {
                let tag = format!("{name} type=\"{}\"", hash_name(kind));
                self.members(w, level, &tag, name, kind, target, open);
            }
            None => w.empty(level, name),
        }
    }

    fn text_value(&self, w: &mut Writer, level: usize, name: &str, m: &Member, at: usize) {
        if m.kind == 0x40 {
            return self.fixed_string_value(w, level, name, m, at);
        }
        self.string_value(w, level, name, m.kind, at)
    }

    /// A string inline in the member (up to 15 bytes) or behind a pointer.
    fn string_value(&self, w: &mut Writer, level: usize, name: &str, kind: u8, at: usize) {
        let d = self.data;
        if kind == 0x44 && d.get(at + 15).is_some_and(|b| b & 0x80 != 0) {
            let len = usize::from(d[at + 15] & 0x7F).min(15);
            w.mark(level, Part::Text, Code::ShortText, || vec![at as u64]);
            return w.string(level, name, &String::from_utf8_lossy(&d[at..at + len]));
        }
        match self.pointer(at) {
            Some((_, target, end)) => match self.string_at(target, end) {
                Some(text) => {
                    w.mark(level, Part::Text, Code::Apart, || vec![target as u64]);
                    w.string(level, name, &text);
                }
                None => w.error(level, format!("{name}: a string without an end")),
            },
            None => w.empty(level, name),
        }
    }

    /// A string in a buffer of fixed size.
    fn fixed_string_value(&self, w: &mut Writer, level: usize, name: &str, m: &Member, at: usize) {
        match self.data.get(at..at + m.reference as usize) {
            Some(bytes) => {
                let len = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
                w.mark(level, Part::Text, Code::FixedText(bytes.len()), || vec![at as u64]);
                w.string(level, name, &String::from_utf8_lossy(&bytes[..len]));
            }
            None => outside(w, level, name),
        }
    }

    fn enumeration(&self, w: &mut Writer, level: usize, name: &str, m: &Member, at: usize) {
        let d = self.data;
        if let Some((size, _)) = wide_flags(m) {
            let Some(bytes) = d.get(at..at + size) else { return w.error(level, format!("{name}: outside the file")) };
            let values = self.enums.get(&m.reference).map(Vec::as_slice).unwrap_or_default();
            let named = |bit: usize| values.iter().find(|(value, _)| usize::try_from(*value) == Ok(bit));
            w.mark_value(level, Code::Flags { key: m.reference, size, all: true }, at as u64);
            return w.value(level, name, &edit::bit_names(bytes, |bit| named(bit).map(|(_, hash)| hash_name(*hash))));
        }
        let raw = match m.kind {
            0x60 | 0x63 => d.get(at).map(|b| i64::from(*b)),
            0x61 | 0x64 => d.u16_at(at).map(i64::from),
            0x62 => d.u32_at(at).map(|v| i64::from(v as i32)),
            0x65 => d.u32_at(at).map(i64::from),
            _ => d.u64_at(at).map(|v| v as i64),
        };
        let Some(raw) = raw else { return w.error(level, format!("{name}: outside the file")) };
        let values = self.enums.get(&m.reference).map(Vec::as_slice).unwrap_or_default();
        let (key, size) = (m.reference, self.size_of(m).unwrap_or(8));
        let code = if m.kind == 0x65 { Code::Flags { key, size, all: true } } else { Code::Enum { key, size } };
        w.mark_value(level, code, at as u64);
        // A set of flags: the names of the bits that are set.
        if m.kind == 0x65 {
            let flags: Vec<String> = (0..32)
                .filter(|bit| raw >> bit & 1 != 0)
                .map(|bit| match values.iter().find(|(v, _)| *v == bit) {
                    Some((_, hash)) => hash_name(*hash),
                    None => format!("bit{bit}"),
                })
                .collect();
            return w.value(level, name, &flags.join(" "));
        }
        // A 32-bit enum lists its values as negative numbers or as numbers
        // from 2^31 on.
        let listed = values.iter().find(|(v, _)| *v == raw || (m.kind == 0x62 && *v == i64::from(raw as i32 as u32)));
        match listed {
            Some((_, hash)) => w.value(level, name, &hash_name(*hash)),
            None => w.value(level, name, &raw.to_string()),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn array(
        &self,
        w: &mut Writer,
        level: usize,
        name: &str,
        m: &Member,
        members: &[Member],
        at: usize,
        open: &mut HashSet<(u32, usize)>,
    ) {
        let (element, start, size, count) = match self.array_items(name, m, members, at) {
            Ok(Some(items)) => items,
            Ok(None) => return w.empty(level, name),
            Err(message) => return w.error(level, message),
        };
        w.open(level, name);
        for i in 0..count {
            if w.full() {
                break;
            }
            self.value(w, level + 1, "Item", element, members, start + i * size, open);
        }
        w.close(level, name);
    }

    /// The elements of an array: their member, where they start, the size of
    /// one and how many; `None` when there are none, the error when they
    /// cannot be written.
    fn array_items<'m>(
        &self,
        name: &str,
        m: &Member,
        members: &'m [Member],
        at: usize,
    ) -> Result<Option<(&'m Member, usize, usize, usize)>, String> {
        // An empty array may name a struct that this file does not describe.
        if self.array_is_empty(m.kind, at) {
            return Ok(None);
        }
        let (element, size) = self.array_element(name, m, members)?;
        let (start, count) = match self.array_extent(m, at) {
            Extent::Elements(start, count, end) if end.is_some_and(|end| start + size * count <= end) => (start, count),
            Extent::Empty => return Ok(None),
            _ => return Err(format!("{name}: array outside its block")),
        };
        Ok((count != 0).then_some((element, start, size, count)))
    }

    /// Whether the header of an array says it has no elements.
    fn array_is_empty(&self, kind: u8, at: usize) -> bool {
        match kind {
            0x5C => self.data.u32_at(at) == Some(0),
            0x52 => self.data.u16_at(at + 8) == Some(0),
            _ => false,
        }
    }

    /// The member that describes an array's elements, and their size.
    fn array_element<'m>(&self, name: &str, m: &Member, members: &'m [Member]) -> Result<(&'m Member, usize), String> {
        let element = members.get(m.index).filter(|e| e.name == ELEMENT);
        match element.and_then(|e| Some((e, self.size_of(e).filter(|s| *s > 0)?))) {
            Some(found) => Ok(found),
            None => {
                let kind = members.get(m.index).map_or(0, |e| e.kind);
                Err(format!("{name}: an array of type {kind:#04x}, which is not understood"))
            }
        }
    }

    /// Where the elements of an array are, how many, and where their block
    /// ends.
    fn array_extent(&self, m: &Member, at: usize) -> Extent {
        let d = self.data;
        match m.kind {
            0x50 | 0x53 => Extent::Elements(at, (m.reference & 0xFFFF) as usize, self.block_end(at)),
            0x54 => match (d.u32_at(at), d.u32_at(at + 4)) {
                (Some(capacity), Some(count)) => {
                    Extent::Elements(at + 8, count.min(capacity) as usize, self.block_end(at))
                }
                _ => Extent::Outside,
            },
            _ => self.pointed_extent(m.kind, at),
        }
    }

    /// The extent of an array whose elements are behind a pointer.
    fn pointed_extent(&self, kind: u8, at: usize) -> Extent {
        let d = self.data;
        let (count, pointer) = if kind == 0x5C {
            (d.u32_at(at).map(|c| c as usize), at + 8)
        } else {
            (d.u16_at(at + 8).map(usize::from), at)
        };
        let Some(count) = count else { return Extent::Outside };
        if count == 0 {
            return Extent::Empty;
        }
        match self.pointer(pointer) {
            Some((_, target, end)) => Extent::Elements(target, count, Some(end)),
            None => Extent::Outside,
        }
    }

    /// The offset of a map's value within a pair, and the size of a pair. The
    /// value starts where its alignment allows; the pair is rounded up to the
    /// larger alignment.
    fn map_layout(&self, key: &Member, value: &Member, key_size: usize, value_size: usize) -> (usize, usize) {
        let value_at = key_size.next_multiple_of(self.align_of(value));
        let pair = (value_at + value_size).next_multiple_of(self.align_of(key).max(self.align_of(value)));
        (value_at, pair)
    }

    /// Where the pairs of a map are, or `None` if it does not fit its block.
    fn map_pairs(&self, kind: u8, at: usize, pair: usize, key_size: usize) -> Option<Vec<usize>> {
        match kind {
            0x71 => self.sorted_map_pairs(at, pair),
            0x75 => self.grouped_map_pairs(at, pair),
            _ => self.slot_map_pairs(at, pair, key_size),
        }
    }

    /// Pairs sorted by key.
    fn sorted_map_pairs(&self, at: usize, pair: usize) -> Option<Vec<usize>> {
        let count = self.data.u16_at(at + 16).map(usize::from)?;
        if count == 0 {
            return Some(Vec::new());
        }
        let (_, start, end) = self.pointer(at + 8)?;
        if start + count * pair > end.next_multiple_of(16) {
            return None;
        }
        Some((0..count).map(|i| start + i * pair).collect())
    }

    /// Groups of 16 control bytes and 16 pairs; bit 7 marks a free one.
    fn grouped_map_pairs(&self, at: usize, pair: usize) -> Option<Vec<usize>> {
        let d = self.data;
        let (groups, count) = (d.u32_at(at)?, d.u32_at(at + 4)?);
        let mut pairs = Vec::new();
        if count > 0 {
            let group = 16 + 16 * pair;
            let (_, start, end) = self.pointer(at + 8)?;
            if start + groups as usize * group > end.next_multiple_of(16) {
                return None;
            }
            for g in 0..groups as usize {
                let base = start + g * group;
                pairs.extend((0..16).filter(|i| d[base + i] & 0x80 == 0).map(|i| base + 16 + i * pair));
            }
        }
        Some(pairs)
    }

    /// Slots; a key of zeros marks a free one.
    fn slot_map_pairs(&self, at: usize, pair: usize, key_size: usize) -> Option<Vec<usize>> {
        let d = self.data;
        let (capacity, count) = (d.u32_at(at)?, d.u32_at(at + 4)?);
        let mut pairs = Vec::new();
        if count > 0 {
            let (_, start, end) = self.pointer(at + 8)?;
            if start + capacity as usize * pair > end.next_multiple_of(16) {
                return None;
            }
            let used = |slot: &usize| d[*slot..*slot + key_size].iter().any(|b| *b != 0);
            pairs.extend((0..capacity as usize).map(|i| start + i * pair).filter(used));
        }
        Some(pairs)
    }

    #[allow(clippy::too_many_arguments)]
    fn map(
        &self,
        w: &mut Writer,
        level: usize,
        name: &str,
        m: &Member,
        members: &[Member],
        at: usize,
        open: &mut HashSet<(u32, usize)>,
    ) {
        let part = |i: u32| members.get(i as usize).filter(|e| e.name == ELEMENT);
        let (Some(key), Some(value)) = (part(m.reference & 0xFFFF), part(m.reference >> 16)) else {
            return w.error(level, format!("{name}: a map without a description of its entries"));
        };
        let (Some(key_size), Some(value_size)) = (self.size_of(key), self.size_of(value)) else {
            return w.error(level, format!("{name}: a map of types that are not understood"));
        };
        let (value_at, pair) = self.map_layout(key, value, key_size, value_size);
        let bad = |w: &mut Writer| w.error(level, format!("{name}: map outside its block"));
        let Some(pairs) = self.map_pairs(m.kind, at, pair, key_size) else { return bad(w) };
        if pairs.iter().any(|p| p + pair > self.data.len()) {
            return bad(w);
        }
        if pairs.is_empty() {
            return w.empty(level, name);
        }
        w.open(level, name);
        for at in pairs {
            if w.full() {
                break;
            }
            w.open(level + 1, "Item");
            // A key decides where its pair is, so it is shown but not to be changed.
            let spots = w.spots.take();
            self.value(w, level + 2, "key", key, members, at, open);
            w.spots = spots;
            self.value(w, level + 2, "value", value, members, at + value_at, open);
            w.close(level + 1, "Item");
        }
        w.close(level, name);
    }
}

/// The size of a field with more flags than fit into one of its units (of 1, 2 or 4 bytes), and that of a unit.
fn wide_flags(m: &Member) -> Option<(usize, usize)> {
    let unit = match m.kind {
        0x63 => 1,
        0x64 => 2,
        0x65 => 4,
        _ => return None,
    };
    let size = m.index.div_ceil(unit * 8) * unit;
    (size > unit).then_some((size, unit))
}

/// How a scalar member is stored.
fn number_code(kind: u8) -> Option<Code> {
    let int = |size, signed| Some(Code::Int { size, signed });
    match kind {
        0x01 => Some(Code::Bool),
        0x10 => int(1, true),
        0x11 => int(1, false),
        0x12 => int(2, true),
        0x13 => int(2, false),
        0x14 => int(4, true),
        0x15 | 0x4A | 0x4B | 0x4D => int(4, false),
        0x16 | 0x08 => int(8, true),
        0x17 | 0x4F => int(8, false),
        0x20 => Some(Code::Half),
        0x21 => Some(Code::Float),
        _ => None,
    }
}

/// The bytes of a container, to change values in.
struct File(Vec<u8>);

impl edit::Source for File {
    fn show(&self) -> Result<edit::Shown, String> {
        let psin = parse(&self.0).map_err(|e| e.to_string())?;
        let w = psin.write(Writer::marking());
        let enums = psin.enums.iter().map(|(k, v)| (*k, v.iter().map(|(v, n)| (*n, *v)).collect())).collect();
        edit::Shown::new(w, enums)
    }

    fn bytes(&self, at: u64, len: usize) -> Option<&[u8]> {
        self.0.get(at as usize..(at as usize).checked_add(len)?)
    }

    fn patched(&self, patches: &[edit::Patch]) -> Result<Self, String> {
        Ok(File(edit::splice(&self.0, patches)))
    }
}

/// The file with the values of an edited XML of it (from [`Psin::to_xml`]),
/// and what was changed. Only values can be changed, see [`crate::meta::edit`].
pub fn edit_xml(data: &[u8], xml: &str) -> Result<(Vec<u8>, Vec<edit::Change>), PsinError> {
    let (file, changes) = edit::edit(&File(data.to_vec()), xml).map_err(PsinError::Invalid)?;
    Ok((file.0, changes))
}

/// Checks that every value would be written the way it is stored.
pub fn check_values(data: &[u8]) -> Result<edit::Checked, PsinError> {
    edit::check(&File(data.to_vec())).map_err(PsinError::Invalid)
}

/// Where the elements of an array are.
enum Extent {
    /// Where they start, how many, and where their block ends.
    Elements(usize, usize, Option<usize>),
    /// None, by the array's header.
    Empty,
    /// The header or the elements lie outside the file or their block.
    Outside,
}

fn outside(w: &mut Writer, level: usize, name: &str) {
    w.error(level, format!("{name}: outside the file"))
}

/// A 16-bit float.
fn half(v: u16) -> f32 {
    let (sign, exponent, fraction) = (v >> 15, i32::from(v >> 10 & 0x1F), f32::from(v & 0x3FF));
    let magnitude = match exponent {
        0 => fraction / 1024.0 * 2f32.powi(-14),
        31 if fraction == 0.0 => f32::INFINITY,
        31 => f32::NAN,
        e => (1.0 + fraction / 1024.0) * 2f32.powi(e - 15),
    };
    if sign == 1 { -magnitude } else { magnitude }
}

#[cfg(test)]
mod read_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn section(tag: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut out = tag.to_vec();
        out.extend_from_slice(&(payload.len() as u32 + 8).to_be_bytes());
        out.extend_from_slice(payload);
        out
    }

    fn member(name: u32, offset: u32, kind: u8, index: u16, reference: u32) -> Vec<u8> {
        let mut m = Vec::new();
        m.extend_from_slice(&name.to_le_bytes());
        m.extend_from_slice(&offset.to_le_bytes());
        m.extend_from_slice(&[kind, 0]);
        m.extend_from_slice(&index.to_le_bytes());
        m.extend_from_slice(&reference.to_le_bytes());
        m
    }

    /// A root struct with a number, a float, an enum, a string pointer and
    /// an array of numbers in a second block.
    fn container() -> Vec<u8> {
        let pointer = |block: u64, offset: u64| (block | offset << 20).to_le_bytes();
        let mut root = Vec::new();
        root.extend_from_slice(&(-5i32).to_le_bytes()); // 0: s32
        root.extend_from_slice(&1.5f32.to_le_bytes()); // 4: f32
        root.extend_from_slice(&2u32.to_le_bytes()); // 8: enum
        root.extend_from_slice(&[0; 4]);
        root.extend_from_slice(&pointer(2, 0)); // 16: string
        root.extend_from_slice(&3u32.to_le_bytes()); // 24: array {count, capacity, pointer}
        root.extend_from_slice(&4u32.to_le_bytes());
        root.extend_from_slice(&pointer(3, 2));
        let blocks: [(u32, Vec<u8>); 3] =
            [(0xAA01, root), (0x10, b"hello\0".to_vec()), (0x13, vec![9, 9, 1, 0, 2, 0, 3, 0])];

        let mut out = b"PSIN\0\0\0\0".to_vec();
        for (kind, data) in &blocks {
            out.extend_from_slice(&kind.to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&[0xAA; 8]);
        }
        out.extend_from_slice(&[0x70; 8]);
        for (_, data) in &blocks {
            out.extend_from_slice(data);
            out.resize(out.len().next_multiple_of(16), 0);
        }
        let first = out.len() as u32;
        out[4..8].copy_from_slice(&first.to_be_bytes());

        let mut lsch = Vec::new();
        lsch.extend_from_slice(&0xAA01u32.to_le_bytes());
        lsch.extend_from_slice(&[0; 5]);
        lsch.push(3); // aligned to 8
        lsch.extend_from_slice(&[0; 6]);
        lsch.extend_from_slice(&[0xAA; 8]);
        lsch.extend_from_slice(&40u32.to_le_bytes());
        lsch.extend_from_slice(&[0, 0, 6, 0]);
        lsch.extend(member(0x11, 0, 0x14, 0, 0));
        lsch.extend(member(0x22, 4, 0x21, 0, 0));
        lsch.extend(member(0x33, 8, 0x62, 0, 0xE001));
        lsch.extend(member(0x44, 16, 0x42, 0, 0));
        lsch.extend(member(0x55, 24, 0x5C, 5, 0));
        lsch.extend(member(ELEMENT, 0, 0x13, 0, 0));
        let mut lenm = Vec::new();
        lenm.extend_from_slice(&0xE001u32.to_le_bytes());
        lenm.extend_from_slice(&[0; 4]);
        lenm.extend_from_slice(&[0xEE; 8]);
        lenm.extend_from_slice(&1u32.to_le_bytes());
        lenm.extend_from_slice(&[0; 4]);
        lenm.extend_from_slice(&2i64.to_le_bytes());
        lenm.extend_from_slice(&0xBEEFu64.to_le_bytes());
        let mut lrsc = b"0DRP".to_vec();
        lrsc.extend_from_slice(&122u32.to_le_bytes());
        lrsc.extend_from_slice(&[0; 8]);
        lrsc.extend_from_slice(&1u32.to_le_bytes());
        out.extend(section(b"LSCH", &lsch));
        out.extend(section(b"LENM", &lenm));
        out.extend(section(b"LGID", &[]));
        out.extend(section(b"LRSC", &lrsc));
        out
    }

    #[test]
    fn changing_values_touches_only_their_bytes() {
        let data = container();
        let (xml, _) = parse(&data).unwrap().to_xml();
        assert_eq!(edit_xml(&data, &xml).unwrap().0, data);
        // The number, the float, the enum and three items; the string lies outside the struct.
        let checked = check_values(&data).unwrap();
        assert_eq!((checked.values, checked.fixed.len()), (6, 0));

        let edited = xml
            .replace("\"-5\"", "\"-6\"")
            .replace("\"1.5\"", "\"2.5\"")
            .replace("Item value=\"2\"", "Item value=\"700\"");
        let (new, changes) = edit_xml(&data, &edited).unwrap();
        let mut expected = data.clone();
        for change in &changes {
            let at = change.at as usize;
            match change.new.as_str() {
                "-6" => expected[at..at + 4].copy_from_slice(&(-6i32).to_le_bytes()),
                "2.5" => expected[at..at + 4].copy_from_slice(&2.5f32.to_le_bytes()),
                _ => expected[at..at + 2].copy_from_slice(&700u16.to_le_bytes()),
            }
        }
        assert_eq!((changes.len(), &new), (3, &expected));
        assert_eq!(changes[2].path, "hash_0000AA01/hash_00000055/Item[1]");
        assert_eq!(parse(&new).unwrap().to_xml().0, edited);

        let refused = edit_xml(&data, &xml.replace("hello", "hullo")).unwrap_err().to_string();
        assert!(refused.contains("this text is stored outside its record"), "{refused}");
        for (from, to) in [("\"-5\"", "\"x\""), ("\"hash_0000BEEF\"", "\"hash_0000BEE0\"")] {
            assert!(edit_xml(&data, &xml.replace(from, to)).is_err(), "{to}");
        }
    }

    #[test]
    fn reads_a_container_as_xml() {
        let data = container();
        assert!(is_psin(&data));
        let psin = parse(&data).unwrap();
        assert_eq!(psin.root_type(), "hash_0000AA01");
        let (text, errors) = psin.to_xml();
        assert!(errors.is_empty(), "{errors:?}");
        for line in [
            "<hash_0000AA01>",
            " <hash_00000011 value=\"-5\" />",
            " <hash_00000022 value=\"1.5\" />",
            " <hash_00000033 value=\"hash_0000BEEF\" />",
            " <hash_00000044>hello</hash_00000044>",
            "  <Item value=\"1\" />",
            "  <Item value=\"3\" />",
            "</hash_0000AA01>",
        ] {
            assert!(text.contains(line), "{line} is missing in\n{text}");
        }
    }

    #[test]
    fn rejects_what_is_cut_off() {
        let data = container();
        assert!(parse(&data[..data.len() - 4]).is_err());
        assert!(!is_psin(b"PSIN\0\0\0\x10PMAP"));
        let mut no_root = data.clone();
        let at = no_root.len() - 4;
        no_root[at] = 9;
        assert!(parse(&no_root).is_err());
    }

    #[test]
    fn half_floats() {
        assert_eq!((half(0x3C00), half(0xC000), half(0x0000), half(0x3800)), (1.0, -2.0, 0.0, 0.5));
    }
}
