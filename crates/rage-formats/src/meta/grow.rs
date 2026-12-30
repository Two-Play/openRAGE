//! Lists and strings of a GTA VI meta resource with another length than
//! before, from an edited XML of the file.
//!
//! [`super::edit`] puts values where the old ones were. A list with more or
//! fewer entries or a longer string has no room there. It is written anew into
//! a data block added at the end of the system part, and its pointer and count
//! are changed; nothing that was in the file moves or goes away. That is
//! possible as pointers inside the data name a block and an offset in it.
//!
//! A new entry starts as a copy of a neighbour without what that points to
//! (its lists, strings and maps), so bytes the XML does not show are those of
//! an entry of the same kind. Its values then come from the XML with
//! [`super::edit`]; lists in it are empty first and grow in the next round.
//!
//! The file around the data (measured over 30,000 files): the system part is
//! one memory page with any size, a multiple of 64 KB if larger than that, or
//! several pages, whose number the pages info has. The grown file is one page.
//! Root `+0x4E` is the number of 4 KB pages that must stay in memory after
//! loading, up to the end of the last data block and before the description of
//! the types; 0 if that would save nothing, as here, where data is at the end.
//!
//! Refused are maps with other entries, lists inside lists, and every list of
//! another length in a file with object ids: root `+0x50` leads to a count and
//! 16 random bytes for each of the file's objects (archetypes, entities, …).
//! They are in no other place, so which object has which is not known, and a
//! new object would need one of its own.

use std::collections::{HashMap, hash_map::DefaultHasher};
use std::hash::{Hash, Hasher};

use roxmltree::{Document, Node};

use super::edit::{self, Change};
use super::*;

type R<T> = Result<T, String>;

/// Most rounds: each reaches the lists one level further in.
const MAX_ROUNDS: usize = 64;
/// Pointers have 20 bits for the offset in a block, and 12 for the block.
const MAX_BLOCK: usize = 1 << 20;
const MAX_BLOCKS: usize = 0xFFF;
/// Lists with more differing entries than this are paired in order only.
const MAX_COMPARED: usize = 4_000_000;
/// Characters a string holds in its own 16 bytes.
const SHORT: usize = 15;
/// Blocks of characters are named after their type, those of pointers too.
const CHARS: u32 = ty::SBYTE as u32;
const POINTERS: u32 = ty::STRUCTURE_POINTER as u32;
/// A system part larger than this is a multiple of it.
const PAGE: usize = 0x1_0000;
/// Where the root has how many pages are kept after loading.
const KEPT_PAGES: usize = 0x4E;
/// Where the root points to the ids of the objects.
const OBJECT_IDS: u64 = 0x50;

/// What an element's text or children are kept in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Form {
    /// Pointer, length and capacity of characters, or up to 15 of them.
    Chars,
    /// A pointer to characters ended by a zero.
    ZeroEnded,
    /// `wide`: counts of 32 bits in front of the pointer.
    Array { wide: bool, items: Items },
    /// Something else of this size with pointers (maps, single structures).
    Fixed(usize),
}

/// What an array holds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Items {
    Structures {
        name: u32,
        size: usize,
    },
    Pointers,
    /// Values of `size` bytes; shown one per element, or else separated by spaces.
    Values {
        kind: u8,
        size: usize,
        elements: bool,
    },
    Unknown,
}

/// Where the element that starts at `element` in the XML has its pointer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Container {
    pub element: usize,
    pub header: u64,
    pub form: Form,
}

impl Meta {
    pub(super) fn item_form(&self, item: &Entry) -> Items {
        match item.kind {
            ty::STRUCTURE => match self.structs.get(&item.key) {
                Some(info) => Items::Structures { name: item.key, size: info.size },
                None => Items::Unknown,
            },
            ty::STRUCTURE_POINTER => Items::Pointers,
            kind @ (ty::INT_ENUM | ty::INT_FLAGS1 | ty::INT_FLAGS2) => Items::Values { kind, size: 4, elements: true },
            kind => match array_items(kind) {
                Some(items) => Items::Values { kind, size: items.size, elements: items.columns.is_none() },
                None => Items::Unknown,
            },
        }
    }

    fn shown_with_containers(&self) -> R<(String, Vec<Container>)> {
        let mut w = self.write(Writer::marking());
        if w.full() {
            return Err("the XML of this file is too long to change it this way".into());
        }
        let containers = std::mem::take(&mut w.containers);
        let (xml, problems) = w.finish();
        match problems.first() {
            Some(p) => Err(format!("parts of the file cannot be read ({p}), so only values can be changed in it")),
            None => Ok((xml, containers)),
        }
    }
}

/// What becomes of a container.
#[derive(Debug, Clone, PartialEq)]
enum Wanted {
    Text(String),
    /// The entries of the new list, each from an old one or new.
    Entries(Vec<Origin>),
    /// So many plain values.
    Values(usize),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Origin {
    Old(usize),
    /// A new entry of this type (0: the list's).
    New(u32),
}

fn elements<'a, 'i>(node: Node<'a, 'i>) -> impl Iterator<Item = Node<'a, 'i>> {
    node.children().filter(Node::is_element)
}

fn own_text(node: Node) -> String {
    node.children().filter(Node::is_text).filter_map(|t| t.text()).collect()
}

/// A number for an element and all in it, the same for the same content.
fn digest(node: Node) -> u64 {
    let mut hasher = DefaultHasher::new();
    for n in node.descendants() {
        if n.is_element() {
            n.tag_name().name().hash(&mut hasher);
            elements(n).count().hash(&mut hasher);
            n.attributes().for_each(|a| (a.name(), a.value()).hash(&mut hasher));
        } else if let Some(text) = n.text().map(str::trim).filter(|t| !t.is_empty()) {
            text.hash(&mut hasher);
        }
    }
    hasher.finish()
}

/// The type an entry names (lists of pointers), 0 without.
fn type_of(node: Node) -> u32 {
    node.attribute("type").map_or(0, names::parse)
}

/// A changed list or string for the list of changes.
fn change(c: &Container, wanted: &Wanted, old: Node) -> Change {
    let entries = |n: usize| format!("{n} entries");
    let (old_text, new) = match wanted {
        Wanted::Text(text) => (own_text(old), text.clone()),
        Wanted::Entries(new) => (entries(elements(old).count()), entries(new.len())),
        Wanted::Values(new) => ("a list of another length".to_owned(), entries(*new)),
    };
    Change { path: edit::path(old), at: c.header, old: old_text, new }
}

/// Finds the outermost lists and strings with another length.
struct Search {
    at: HashMap<usize, Container>,
    wanted: Vec<(Container, Wanted)>,
    changes: Vec<Change>,
}

impl Search {
    fn walk(&mut self, a: Node, b: Node) {
        let container = self.at.get(&a.range().start).copied();
        match container.map(|c| (c, self.wanted_of(&c, a, b))) {
            Some((c, Some(wanted))) => {
                self.changes.push(change(&c, &wanted, a));
                self.wanted.push((c, wanted));
            }
            // Everything else that differs in number is for `edit` to refuse.
            _ if elements(a).count() == elements(b).count() => {
                elements(a).zip(elements(b)).for_each(|(x, y)| self.walk(x, y));
            }
            _ => {}
        }
    }

    fn wanted_of(&self, c: &Container, a: Node, b: Node) -> Option<Wanted> {
        match c.form {
            Form::Chars | Form::ZeroEnded => {
                let (old, new) = (own_text(a), own_text(b));
                (old != new).then_some(Wanted::Text(new))
            }
            Form::Array { items: Items::Values { elements: true, .. }, .. } => {
                let new = elements(b).count();
                (elements(a).count() != new).then_some(Wanted::Values(new))
            }
            Form::Array { items: Items::Values { .. }, .. } => {
                let count =
                    |n| own_text(n).split(|c: char| c.is_whitespace() || c == ',').filter(|t| !t.is_empty()).count();
                (count(a) != count(b)).then(|| Wanted::Values(count(b)))
            }
            Form::Array { items: Items::Structures { .. } | Items::Pointers, .. } => {
                let (old, new): (Vec<_>, Vec<_>) = (elements(a).collect(), elements(b).collect());
                let same_types = old.iter().map(|n| type_of(*n)).eq(new.iter().map(|n| type_of(*n)));
                (!same_types).then(|| Wanted::Entries(align(&old, &new)))
            }
            Form::Array { items: Items::Unknown, .. } | Form::Fixed(_) => None,
        }
    }
}

/// Which old entry each new one is: those that did not change first (the
/// longest run of them in order), then between them by their order.
fn align(old: &[Node], new: &[Node]) -> Vec<Origin> {
    let digests = |nodes: &[Node]| nodes.iter().map(|n| digest(*n)).collect::<Vec<_>>();
    let (a, b) = (digests(old), digests(new));
    let start = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let end = a[start..].iter().rev().zip(b[start..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (m, n) = (a.len() - start - end, b.len() - start - end);
    let mut pairs: Vec<(usize, usize)> = (0..start).map(|i| (i, i)).collect();
    pairs.extend(common(&a[start..start + m], &b[start..start + n]).into_iter().map(|(i, j)| (start + i, start + j)));
    pairs.extend((0..end).map(|i| (start + m + i, start + n + i)));
    let mut out = Vec::with_capacity(new.len());
    let mut next_old = 0;
    for (i, j) in pairs.into_iter().chain([(old.len(), new.len())]) {
        // Changed entries between two that did not change.
        while out.len() < j {
            let (kind, reused) =
                (type_of(new[out.len()]), next_old < i && type_of(old[next_old]) == type_of(new[out.len()]));
            out.push(if reused { Origin::Old(next_old) } else { Origin::New(kind) });
            next_old += usize::from(next_old < i);
        }
        if i < old.len() {
            out.push(Origin::Old(i));
        }
        next_old = i + 1;
    }
    out
}

/// The longest common run, in order but not without gaps, of two lists.
fn common(a: &[u64], b: &[u64]) -> Vec<(usize, usize)> {
    if a.is_empty() || b.is_empty() || a.len().saturating_mul(b.len()) > MAX_COMPARED {
        return Vec::new();
    }
    let width = b.len() + 1;
    let mut best = vec![0u32; (a.len() + 1) * width];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            let next = if a[i] == b[j] { best[(i + 1) * width + j + 1] + 1 } else { 0 };
            best[i * width + j] = next.max(best[(i + 1) * width + j]).max(best[i * width + j + 1]);
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::new();
    while i < a.len() && j < b.len() {
        if a[i] == b[j] && best[i * width + j] == best[(i + 1) * width + j + 1] + 1 {
            out.push((i, j));
            (i, j) = (i + 1, j + 1);
        } else if best[(i + 1) * width + j] >= best[i * width + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

/// A resource getting new data at the end.
struct Growing<'a> {
    file: &'a File,
    containers: &'a [Container],
    /// The new data blocks, after the file's own.
    blocks: Vec<(u32, Vec<u8>)>,
    /// New bytes for headers in the old data.
    patches: Vec<(u64, Vec<u8>)>,
}

impl Growing<'_> {
    fn old(&self, at: u64, len: usize) -> R<Vec<u8>> {
        self.file.res.bytes(at, len).map(<[u8]>::to_vec).map_err(|e| e.to_string())
    }

    /// Puts `bytes` into a new block named `name`; the packed pointer to them.
    fn add(&mut self, name: u32, bytes: &[u8]) -> R<u64> {
        if bytes.len() > MAX_BLOCK {
            return Err("a list or string would be larger than a data block can be".into());
        }
        let has_room =
            |(n, data): &(u32, Vec<u8>)| *n == name && data.len().next_multiple_of(16) + bytes.len() <= MAX_BLOCK;
        let index = self.blocks.iter().position(has_room).unwrap_or_else(|| {
            self.blocks.push((name, Vec::new()));
            self.blocks.len() - 1
        });
        let data = &mut self.blocks[index].1;
        data.resize(data.len().next_multiple_of(16), 0);
        let offset = data.len() as u64;
        data.extend_from_slice(bytes);
        let block = self.file.meta.blocks.len() + index + 1;
        if block > MAX_BLOCKS {
            return Err("the file cannot have more data blocks".into());
        }
        Ok(block as u64 | offset << self.file.meta.offset_shift)
    }

    fn apply(&mut self, c: &Container, wanted: &Wanted) -> R<()> {
        let header = match (c.form, wanted) {
            (Form::Chars, Wanted::Text(text)) => self.chars(text)?,
            (Form::ZeroEnded, Wanted::Text(text)) => {
                let pointer = if text.is_empty() { 0 } else { self.zero_ended(text)? };
                pointer.to_le_bytes().to_vec()
            }
            (Form::Array { wide, items }, wanted) => self.array(c.header, wide, items, wanted)?,
            _ => return Err("a list of an unknown kind".into()),
        };
        self.patches.push((c.header, header));
        Ok(())
    }

    fn zero_ended(&mut self, text: &str) -> R<u64> {
        if text.contains('\0') {
            return Err("a string cannot hold a zero character".into());
        }
        self.add(CHARS, &[text.as_bytes(), &[0]].concat())
    }

    /// The 16 bytes of a string.
    fn chars(&mut self, text: &str) -> R<Vec<u8>> {
        let mut header = vec![0u8; 16];
        if text.len() <= SHORT {
            header[..text.len()].copy_from_slice(text.as_bytes());
            // (An empty one is all zeros in the game's files.)
            header[SHORT] = if text.is_empty() { 0 } else { 0x80 | text.len() as u8 };
            return Ok(header);
        }
        let len =
            u16::try_from(text.len()).ok().filter(|n| *n < u16::MAX).ok_or("a string of more than 65,534 bytes")?;
        header[..8].copy_from_slice(&self.zero_ended(text)?.to_le_bytes());
        header[8..10].copy_from_slice(&len.to_le_bytes());
        header[10..12].copy_from_slice(&(len + 1).to_le_bytes());
        Ok(header)
    }

    /// The header of an array with other entries, which are added as new data.
    fn array(&mut self, at: u64, wide: bool, items: Items, wanted: &Wanted) -> R<Vec<u8>> {
        if self.file.res.u64(Resource::ROOT + OBJECT_IDS).map_err(|e| e.to_string())? != 0 {
            return Err("this file has a list of ids for its objects, and which belongs to which is not known: \
                        entries cannot be added or removed, only values and texts changed"
                .into());
        }
        let mut header = self.old(at, 16)?;
        let (pointer, old_count) = array_header(&header, 0, if wide { ty::ARRAY32 } else { ty::ARRAY })?;
        let (name, size) = match items {
            Items::Structures { name, size } => (name, size),
            Items::Pointers => (POINTERS, 8),
            Items::Values { kind, size, .. } => (u32::from(kind), size),
            Items::Unknown => return Err("a list of an unknown kind".into()),
        };
        let old = self.file.meta.array(pointer, old_count, size)?;
        let places = self.file.meta.array_places(pointer, old_count, size);
        let (count, bytes) = match wanted {
            Wanted::Values(count) => {
                let mut bytes = old;
                bytes.resize(count * size, 0);
                (*count, bytes)
            }
            Wanted::Entries(from) => (from.len(), self.entries(items, size, (&old, &places), from)?),
            Wanted::Text(_) => return Err("a list cannot become a text".into()),
        };
        let name = match self.file.meta.block(self.file.meta.unpack(pointer).0) {
            Some(block) if pointer != 0 => block.name,
            _ => name,
        };
        let pointer = if count == 0 { 0 } else { self.add(name, &bytes)? };
        if wide {
            let count = u32::try_from(count).map_err(|_| "too many entries")?;
            header[..4].copy_from_slice(&count.to_le_bytes());
            header[4..8].copy_from_slice(&count.to_le_bytes());
            header[8..].copy_from_slice(&pointer.to_le_bytes());
        } else {
            let count = u16::try_from(count).map_err(|_| "this list cannot have more than 65,535 entries")?;
            header[..8].copy_from_slice(&pointer.to_le_bytes());
            header[8..10].copy_from_slice(&count.to_le_bytes());
            header[10..12].copy_from_slice(&count.to_le_bytes());
        }
        Ok(header)
    }

    /// The bytes of the entries of a list of structures or of pointers to them.
    fn entries(&mut self, items: Items, size: usize, old: (&[u8], &[u64]), from: &[Origin]) -> R<Vec<u8>> {
        let (bytes, places) = old;
        let mut out = Vec::with_capacity(from.len() * size);
        let mut neighbour = None;
        for (i, from_what) in from.iter().enumerate() {
            match *from_what {
                Origin::Old(k) => {
                    out.extend(bytes.get(k * size..(k + 1) * size).ok_or("a list with entries outside its block")?);
                    neighbour = Some(k);
                }
                Origin::New(kind) => match items {
                    Items::Structures { name, .. } => {
                        // The one before, or the next that was there.
                        let next =
                            || from[i..].iter().find_map(|f| if let Origin::Old(k) = f { Some(*k) } else { None });
                        let model = neighbour.or_else(next).or((!places.is_empty()).then_some(0));
                        out.extend(self.new_structure(name, model.and_then(|k| places.get(k).copied()))?);
                    }
                    _ if kind == 0 => out.extend([0; 8]),
                    _ => {
                        let model = self.pointed_to(bytes, kind);
                        let structure = self.new_structure(kind, model)?;
                        out.extend(self.add(kind, &structure)?.to_le_bytes());
                    }
                },
            }
        }
        Ok(out)
    }

    /// Where the first structure of type `kind` is that these pointers lead to.
    fn pointed_to(&self, pointers: &[u8], kind: u32) -> Option<u64> {
        let meta = &self.file.meta;
        pointers
            .as_chunks::<8>()
            .0
            .iter()
            .map(|p| meta.unpack(u64::from_le_bytes(*p)))
            .find_map(|(id, offset)| meta.block(id).filter(|b| b.name == kind).map(|b| b.at + offset as u64))
    }

    /// A structure like the one at `model` without its lists, strings and
    /// other things outside it; all zeros without a model.
    fn new_structure(&self, kind: u32, model: Option<u64>) -> R<Vec<u8>> {
        let size = self.file.meta.structs.get(&kind).map(|s| s.size);
        let size = size.ok_or_else(|| format!("the file does not know the type {}", names::field(kind)))?;
        let Some(at) = model else { return Ok(vec![0; size]) };
        let mut bytes = self.old(at, size)?;
        for c in self.containers.iter().filter(|c| (at..at + size as u64).contains(&c.header)) {
            let from = (c.header - at) as usize;
            let cleared: std::ops::Range<usize> = match c.form {
                Form::Chars | Form::Array { .. } => from..from + 16,
                Form::ZeroEnded => from..from + 8,
                // A sorted map has a one in front.
                Form::Fixed(24) => from + 8..from + 24,
                Form::Fixed(size) => from..from + size,
            };
            bytes.get_mut(cleared).ok_or("a structure that ends inside one of its lists")?.fill(0);
        }
        Ok(bytes)
    }

    /// The file with the new blocks behind its own data.
    fn finish(self) -> R<File> {
        let Resource { version, system, graphics } = &self.file.res;
        let mut data = system.clone();
        let count = self.file.meta.blocks.len();
        let table = self.file.res.u64(Resource::ROOT + 0x38).and_then(|at| self.file.res.bytes(at, count * 16));
        let mut table = table.map_err(|e| e.to_string())?.to_vec();
        for (at, bytes) in &self.patches {
            let at = (at - Resource::ROOT) as usize;
            data.get_mut(at..at + bytes.len()).ok_or("a list outside the file")?.copy_from_slice(bytes);
        }
        let mut add = |bytes: &[u8]| {
            data.resize(data.len().next_multiple_of(16), 0);
            data.extend_from_slice(bytes);
            Resource::ROOT + (data.len() - bytes.len()) as u64
        };
        for (name, bytes) in &self.blocks {
            let at = add(bytes);
            table.extend(name.to_le_bytes());
            table.extend((bytes.len() as u32).to_le_bytes());
            table.extend(at.to_le_bytes());
        }
        if !self.blocks.is_empty() {
            let table = add(&table);
            data[0x38..0x40].copy_from_slice(&table.to_le_bytes());
            let count = (count + self.blocks.len()) as u16;
            data[0x4C..0x4E].copy_from_slice(&count.to_le_bytes());
            // What is needed after loading reaches to the end now.
            data[KEPT_PAGES..KEPT_PAGES + 2].fill(0);
            let pages = self.file.res.u64(Resource::ROOT + 8).map_err(|e| e.to_string())?;
            let count = pages.checked_sub(Resource::ROOT).and_then(|at| usize::try_from(at).ok()?.checked_add(8));
            *count.and_then(|at| data.get_mut(at)).ok_or("the page table is outside the file")? = 1;
        }
        let len = if data.len() > PAGE { data.len().next_multiple_of(PAGE) } else { data.len().next_multiple_of(16) };
        data.resize(len.max(system.len()), 0);
        File::new(Resource { version: *version, system: data, graphics: graphics.clone() }).map_err(|e| e.to_string())
    }
}

fn parse_xml(xml: &str) -> R<Document<'_>> {
    let options = roxmltree::ParsingOptions { nodes_limit: u32::MAX, ..Default::default() };
    Document::parse_with_options(xml, options).map_err(|e| format!("not valid XML: {e}"))
}

/// The file with room for the lists and strings of `xml` that have another
/// length than its own; `None` when all have the same.
pub(super) fn grow(file: &File, xml: &str) -> R<Option<(File, Vec<Change>)>> {
    let new = parse_xml(xml)?;
    let mut current: Option<File> = None;
    let mut changes = Vec::new();
    for _ in 0..MAX_ROUNDS {
        let now = current.as_ref().unwrap_or(file);
        let (shown, containers) = match now.meta.shown_with_containers() {
            Ok(shown) => shown,
            // Values can still be changed.
            Err(_) if current.is_none() => return Ok(None),
            Err(e) => return Err(e),
        };
        let old = parse_xml(&shown)?;
        let mut search = Search {
            at: containers.iter().map(|c| (c.element, *c)).collect(),
            wanted: Vec::new(),
            changes: Vec::new(),
        };
        search.walk(old.root_element(), new.root_element());
        if search.wanted.is_empty() {
            return Ok(current.map(|file| (file, changes)));
        }
        changes.append(&mut search.changes);
        let mut growing = Growing { file: now, containers: &containers, blocks: Vec::new(), patches: Vec::new() };
        let mut done: HashMap<u64, &Wanted> = HashMap::new();
        for (container, wanted) in &search.wanted {
            // Something stored once can be shown twice.
            match done.insert(container.header, wanted) {
                None => growing.apply(container, wanted)?,
                Some(before) if before == wanted => {}
                Some(_) => return Err("a list is shown in several places of the XML; change all of them alike".into()),
            }
        }
        current = Some(growing.finish()?);
    }
    Err("lists nested too deeply".into())
}

/// [`edit::edit`] for lists and strings of other lengths too.
pub(super) fn edit(file: &File, xml: &str) -> R<(File, Vec<edit::Change>)> {
    match grow(file, xml)? {
        None => edit::edit(file, xml),
        Some((grown, mut changes)) => {
            let (result, values) = edit::edit(&grown, xml)?;
            changes.extend(values);
            Ok((result, changes))
        }
    }
}

#[cfg(test)]
mod tests;
