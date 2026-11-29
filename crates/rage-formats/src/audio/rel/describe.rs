//! What an entry says: its decoded fields, and the references the file's own
//! tables mark in it.

use rage_core::bytes::{Cursor, LeRead};

use super::{Entry, Kind, Rel, sound};

/// One decoded value of an entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub value: String,
}

pub(super) fn field(name: &str, value: impl Into<String>) -> Field {
    Field { name: name.to_owned(), value: value.into() }
}

/// Bytes as hex pairs on one line.
pub(super) fn hex_line(bytes: &[u8]) -> String {
    let pairs: Vec<String> = bytes.iter().map(|b| format!("{b:02X}")).collect();
    pairs.join(" ")
}

/// A place in an entry that names another entry or a wave pack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    /// Offset in the entry.
    pub offset: usize,
    /// A wave pack (else another entry).
    pub pack: bool,
    pub hash: u32,
    /// The name behind the hash, or `hash_XXXXXXXX`; empty for 0.
    pub name: String,
}

/// An entry taken apart as far as its layout is known.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Description {
    pub fields: Vec<Field>,
    /// The fields account for every byte of the entry.
    pub complete: bool,
    /// What the file's reference tables mark in the entry.
    pub references: Vec<Reference>,
}

/// The game data types that are a count and that many names of other entries.
const GAME_LISTS: [u8; 7] = [15, 24, 32, 36, 39, 66, 94];

impl Rel {
    /// Takes an entry apart: decoded fields where the type's layout is known,
    /// and the references the file marks in it either way.
    pub fn describe(&self, entry: &Entry) -> Description {
        let (fields, complete) = match self.kind {
            Kind::Sounds => sound::describe(self, entry),
            Kind::Game => self.game_fields(entry),
            Kind::Config => self.config_fields(entry),
            _ => (Vec::new(), false),
        };
        Description { fields, complete, references: self.references(entry) }
    }

    /// The marked references inside an entry, in order.
    pub fn references(&self, entry: &Entry) -> Vec<Reference> {
        let end = entry.offset + entry.len;
        let mut refs: Vec<Reference> = Vec::new();
        for (table, pack) in [(&self.hash_refs, false), (&self.pack_refs, true)] {
            let from = table.partition_point(|&o| o < entry.offset);
            for &o in table[from..].iter().take_while(|&&o| o + 4 <= end) {
                let hash = self.data.u32_at(o).unwrap_or(0);
                refs.push(Reference { offset: o - entry.offset, pack, hash, name: self.name_of(hash) });
            }
        }
        refs.sort_by_key(|r| r.offset);
        refs
    }

    /// Game data: the plain lists of other entries.
    fn game_fields(&self, entry: &Entry) -> (Vec<Field>, bool) {
        let bytes = self.bytes(entry);
        if !bytes.first().is_some_and(|t| GAME_LISTS.contains(t)) {
            return (Vec::new(), false);
        }
        let mut c = Cursor::at(bytes, 4);
        let items = c.u32().and_then(|n| sound::hashes(self, &mut c, n as usize, "Items", "Item"));
        match items {
            Some(fields) if c.remaining() == 0 => (fields, true),
            _ => (Vec::new(), false),
        }
    }

    /// Settings: the numbers and the text.
    fn config_fields(&self, entry: &Entry) -> (Vec<Field>, bool) {
        let bytes = self.bytes(entry);
        let number = bytes.len() == 12;
        let value = match bytes.first() {
            Some(0) if number => bytes.i32_at(8).map(|v| v.to_string()),
            Some(1) if number => bytes.u32_at(8).map(|v| v.to_string()),
            Some(2) if number => bytes.f32_at(8).map(|v| v.to_string()),
            Some(3) => bytes.get(8..).and_then(text),
            _ => None,
        };
        match (value, bytes.u32_at(4)) {
            (Some(value), Some(flags)) => (vec![field("Flags", format!("0x{flags:08X}")), field("Value", value)], true),
            _ => (Vec::new(), false),
        }
    }
}

/// Zero-padded text; nothing but zeros may follow its end.
fn text(bytes: &[u8]) -> Option<String> {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    let (text, rest) = bytes.split_at(end);
    let clean = text.iter().all(|b| b.is_ascii_graphic() || *b == b' ') && rest.iter().all(|&b| b == 0);
    clean.then(|| String::from_utf8_lossy(text).into_owned())
}
