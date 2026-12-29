//! Audio data files as XML, and back.
//!
//! Every entry is an `<Item>` with its name and type; numbers are in `value`
//! attributes, names and text in the elements, as in the XML of metadata. An
//! entry whose layout is not known, or does not give back its own bytes, has
//! its `<Bytes>` instead. Reading the XML takes the file it was made from as a
//! template: what the XML does not say (the order of the index, the places of
//! names) comes from there, and an entry that says the same keeps its bytes.

use std::collections::{HashMap, VecDeque};
use std::fmt::Write as _;

use roxmltree::{Document, Node, ParsingOptions};

use super::describe::hex_line;
use super::item::{Item, Value, Values, at, bytes_of, hash_of, items_of};
use super::write::New;
use super::{Entry, Kind, Rel, RelError, err, layout};
use crate::xml::escape;

/// The root element.
pub const ROOT: &str = "AudioData";

fn write_values(values: &Values, level: usize, out: &mut String) {
    for (name, value) in values {
        // The items of a plain list have no name.
        let name = if name.is_empty() { "Item" } else { name };
        write_value(name, value, level, out);
    }
}

fn write_value(name: &str, value: &Value, level: usize, out: &mut String) {
    let pad = " ".repeat(level);
    let _ = match value {
        Value::Number(v) => writeln!(out, "{pad}<{name} value=\"{v}\" />"),
        Value::Name(v) | Value::Text(v) if v.is_empty() => writeln!(out, "{pad}<{name} />"),
        Value::Name(v) | Value::Text(v) => writeln!(out, "{pad}<{name}>{}</{name}>", escape(v)),
        Value::Bytes(v) => writeln!(out, "{pad}<{name}>{}</{name}>", hex_line(v)),
        Value::Items(items) if items.is_empty() => writeln!(out, "{pad}<{name} />"),
        Value::Items(items) => {
            let _ = writeln!(out, "{pad}<{name}>");
            for item in items {
                if let [("", _)] = item[..] {
                    write_values(item, level + 1, out);
                    continue;
                }
                let _ = writeln!(out, "{pad} <Item>");
                write_values(item, level + 2, out);
                let _ = writeln!(out, "{pad} </Item>");
            }
            writeln!(out, "{pad}</{name}>")
        }
    };
}

fn document(xml: &str) -> Result<Document<'_>, RelError> {
    let options = ParsingOptions { nodes_limit: u32::MAX, ..Default::default() };
    Document::parse_with_options(xml, options).map_err(|e| err(format!("the XML cannot be read: {e}")))
}

impl Rel {
    /// The file as XML.
    pub fn to_xml(&self) -> String {
        let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
        let _ = writeln!(out, "<{ROOT} type=\"{}\">", self.type_number);
        let packs = self.pack_names.iter().map(|n| vec![("", Value::Text(n.clone()))]).collect();
        write_value("WavePacks", &Value::Items(packs), 1, &mut out);
        out.push_str(" <Items>\n");
        // In the order of the data, which keeps what belongs together: the index is ordered by hash.
        for index in self.by_offset() {
            self.write_item(&self.entries[index], &mut out);
        }
        let _ = writeln!(out, " </Items>\n</{ROOT}>");
        out
    }

    fn write_item(&self, entry: &Entry, out: &mut String) {
        let start = out.len();
        let decoded = self.decode(entry);
        if decoded.complete {
            self.open_item(entry, out);
            if let Some(header) = &decoded.header {
                write_value("Header", &Value::Items(Vec::new()), 3, out);
                if !header.is_empty() {
                    out.truncate(out.len() - " />\n".len());
                    out.push_str(">\n");
                    write_values(header, 4, out);
                    out.push_str("   </Header>\n");
                }
            }
            write_values(&decoded.fields, 3, out);
            out.push_str("  </Item>\n");
            if self.says(entry, &out[start..]) {
                return;
            }
            out.truncate(start);
        }
        self.open_item(entry, out);
        let _ = writeln!(out, "   <Bytes>{}</Bytes>\n  </Item>", hex_line(self.bytes(entry)));
    }

    fn open_item(&self, entry: &Entry, out: &mut String) {
        let kind = match (self.layout(entry).and_then(|l| l.name), self.entry_type(entry)) {
            (Some(name), _) => format!(" type=\"{name}\""),
            (None, Some(number)) => format!(" type=\"{number}\""),
            (None, None) => String::new(),
        };
        let name = entry.name.clone().unwrap_or_else(|| self.xml_name(entry.hash));
        let _ = writeln!(out, "  <Item name=\"{}\"{kind}>", escape(&name));
    }

    fn xml_name(&self, hash: u32) -> String {
        if hash == 0 { "hash_00000000".to_owned() } else { self.text_of(hash) }
    }

    /// Whether the XML of an entry gives the entry again, with the references the file lists.
    fn says(&self, entry: &Entry, xml: &str) -> bool {
        let read = document(xml).and_then(|doc| self.item_from_xml(doc.root_element(), Some(entry)));
        read.is_ok_and(|item| item == self.item(entry))
    }

    /// An entry as it is in the file.
    pub(super) fn item(&self, entry: &Entry) -> Item {
        let (packs, entries): (Vec<_>, Vec<_>) = self.references(entry).into_iter().partition(|r| r.pack);
        let places = |list: Vec<super::Reference>| list.into_iter().map(|r| r.offset).collect();
        Item { bytes: self.bytes(entry).to_vec(), entries: places(entries), packs: places(packs) }
    }

    /// Reads an `<Item>`; `old`: the entry of the same name in the file.
    fn item_from_xml(&self, node: Node, old: Option<&Entry>) -> Result<Item, RelError> {
        if let Some(raw) = node.children().find(|n| n.has_tag_name("Bytes")) {
            let bytes = bytes_of(raw)?;
            let old = old.map(|e| self.item(e)).unwrap_or_default();
            if bytes.len() == old.bytes.len() {
                return Ok(Item { bytes, ..old });
            }
            if !old.entries.is_empty() || !old.packs.is_empty() {
                return Err(at(raw, "bytes that hold references must keep their length"));
            }
            return Ok(Item { bytes, ..Item::default() });
        }
        let kind = node.attribute("type").unwrap_or("").trim();
        let layout = layout::named(self.kind, kind)
            .or_else(|| layout::of(self.kind, kind.parse().ok()?).filter(|_| self.kind != Kind::Speech))
            .ok_or_else(|| at(node, format!("{kind:?} is no known type; an item of another needs its <Bytes>")))?;
        let name_place = old.and_then(|e| self.bytes(e).get(1..4)?.try_into().ok()).unwrap_or_default();
        Item::from_xml(self.kind, layout, name_place, node)
    }

    /// The items of the XML, matched with the entries of their names.
    fn items_from_xml(&self, items: Node) -> Result<Vec<(Option<usize>, New)>, RelError> {
        let mut known: HashMap<u32, VecDeque<usize>> = HashMap::new();
        for index in self.by_offset() {
            known.entry(self.entries[index].hash).or_default().push_back(index);
        }
        let mut out = Vec::with_capacity(self.entries.len());
        for node in items_of(items)? {
            let name = node.attribute("name").map(str::trim).filter(|n| !n.is_empty());
            let name = name.ok_or_else(|| at(node, "the item has no name"))?;
            let hash = hash_of(name);
            let old = known.get_mut(&hash).and_then(VecDeque::pop_front);
            if old.is_none() && known.contains_key(&hash) {
                return Err(at(node, format!("{name} is there more often than in the file")));
            }
            if old.is_none()
                && self.kind == Kind::Config
                && (!name.bytes().all(|b| b.is_ascii_graphic()) || name.len() > 255)
            {
                return Err(at(node, format!("{name} cannot be the name of a setting")));
            }
            let item = self.item_from_xml(node, old.map(|i| &self.entries[i]))?;
            if old.is_none() {
                known.insert(hash, VecDeque::new());
            }
            out.push((old, New { hash, name: (self.kind == Kind::Config).then(|| name.to_owned()), item }));
        }
        if let Some(index) = known.values().flatten().min() {
            let count = known.values().map(VecDeque::len).sum::<usize>();
            let name = self.entry_name(&self.entries[*index]);
            return Err(err(format!("{count} items of the file are missing in the XML, {name} for one")));
        }
        Ok(out)
    }

    /// The file `original` with the content of `xml` ([`Rel::to_xml`] of it, edited). Items that
    /// say the same keep their bytes; new ones are added, but none may be missing.
    pub fn from_xml(original: &[u8], xml: &str) -> Result<Vec<u8>, RelError> {
        let rel = Rel::parse(original)?;
        let doc = document(xml)?;
        let root = doc.root_element();
        if !root.has_tag_name(ROOT)
            || root.attribute("type").and_then(|t| t.trim().parse().ok()) != Some(rel.type_number)
        {
            return Err(err(format!("the XML is not of an audio data file of type {}", rel.type_number)));
        }
        let child = |name: &str| {
            let node = root.children().find(|n| n.has_tag_name(name));
            node.ok_or_else(|| at(root, format!("<{name}> is missing")))
        };
        let packs = items_of(child("WavePacks")?)?;
        let packs: Vec<String> = packs.iter().map(|n| n.text().unwrap_or("").to_owned()).collect();
        let packs = (packs != rel.pack_names).then_some(packs);
        let mut changed = HashMap::new();
        let mut added = Vec::new();
        for (old, new) in rel.items_from_xml(child("Items")?)? {
            match old {
                Some(index) if rel.item(&rel.entries[index]) == new.item => {}
                Some(index) => {
                    changed.insert(index, new.item);
                }
                None => added.push(new),
            }
        }
        if packs.is_none() && changed.is_empty() && added.is_empty() {
            return Ok(original.to_vec());
        }
        if rel.rebuilt(None, &HashMap::new(), &[])? != original {
            return Err(err("the file is laid out in another way than the game's, so it cannot be written"));
        }
        let written = rel.rebuilt(packs.as_deref(), &changed, &added)?;
        if !rel.reads_back(&written, &changed, &added)? {
            return Err(err("the written file does not read back"));
        }
        Ok(written)
    }

    /// Whether a written file has the entries of this one with the changes, and the new ones after them.
    fn reads_back(&self, written: &[u8], changed: &HashMap<usize, Item>, added: &[New]) -> Result<bool, RelError> {
        let back = Rel::parse(written)?;
        let old = self.by_offset().into_iter().map(|i| {
            let entry = &self.entries[i];
            (entry.hash, changed.get(&i).cloned().unwrap_or_else(|| self.item(entry)))
        });
        let expected = old.chain(added.iter().map(|n| (n.hash, n.item.clone())));
        Ok(expected.eq(back.by_offset().into_iter().map(|i| (back.entries[i].hash, back.item(&back.entries[i])))))
    }
}

#[cfg(test)]
mod tests;
