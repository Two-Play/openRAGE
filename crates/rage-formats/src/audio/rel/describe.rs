//! What an entry says: its decoded fields, and the references the file's own
//! tables mark in it.

use rage_core::bytes::LeRead;

use super::item::{Value, Values};
use super::{Entry, Kind, Rel};

/// One decoded value of an entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub value: String,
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

/// `LowPassCutoff` as `Low pass cutoff`; a hash (as the name of an item) stays as it is.
fn label(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    for c in name.chars() {
        if c.is_ascii_uppercase() && !out.is_empty() {
            out.push(' ');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// A value on one line; the fields of an item after its first in brackets.
fn line(value: &Value) -> String {
    match value {
        Value::Name(v) if v.is_empty() => "(none)".to_owned(),
        Value::Number(v) | Value::Name(v) | Value::Text(v) => v.clone(),
        Value::Bytes(v) => hex_line(v),
        Value::Items(items) => {
            let items: Vec<String> = items.iter().map(item_line).collect();
            format!("[{}]", items.join(", "))
        }
    }
}

fn item_line(item: &Values) -> String {
    let Some(((_, first), others)) = item.split_first() else { return String::new() };
    let others: Vec<String> =
        others.iter().map(|(name, v)| format!("{} {}", label(name).to_ascii_lowercase(), line(v))).collect();
    let first = line(first);
    if others.is_empty() { first } else { format!("{first} ({})", others.join(", ")) }
}

/// The values as fields: a list as the count of its items and then each of them.
fn list(values: &Values) -> Vec<Field> {
    let mut out = Vec::new();
    for (name, value) in values {
        let name = label(name);
        let Value::Items(items) = value else {
            out.push(Field { name, value: line(value) });
            continue;
        };
        if items.iter().any(|item| matches!(item[..], [("", Value::Number(_))])) {
            let numbers: Vec<String> = items.iter().map(item_line).collect();
            out.push(Field { name, value: numbers.join(" ") });
            continue;
        }
        let one = name.strip_suffix("ies").map(|s| format!("{s}y"));
        let one = one.unwrap_or_else(|| name.strip_suffix('s').unwrap_or(&name).to_owned());
        out.push(Field { name, value: items.len().to_string() });
        let numbered = items.iter().enumerate();
        out.extend(numbered.map(|(i, item)| Field { name: format!("{one} {}", i + 1), value: item_line(item) }));
    }
    out
}

impl Rel {
    /// Takes an entry apart: decoded fields where the type's layout is known,
    /// and the references the file marks in it either way.
    pub fn describe(&self, entry: &Entry) -> Description {
        let decoded = self.decode(entry);
        let mut fields = Vec::new();
        if self.kind == Kind::Sounds
            && let Some(flags) = self.bytes(entry).u32_at(1)
            && (decoded.header.is_some() || decoded.complete || flags == 0xAAAA_AAAA)
        {
            fields.push(Field { name: "Header flags".to_owned(), value: format!("0x{flags:08X}") });
        }
        fields.extend(list(&decoded.header.unwrap_or_default()));
        fields.extend(list(&decoded.fields));
        Description { fields, complete: decoded.complete, references: self.references(entry) }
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
}
