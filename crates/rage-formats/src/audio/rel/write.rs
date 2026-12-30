//! Writing the container again around changed entries.

use std::collections::HashMap;

use super::item::Item;
use super::{Kind, Rel, RelError, err};

/// An entry the file does not have yet.
#[derive(Debug, Clone)]
pub(super) struct New {
    pub hash: u32,
    /// In a file whose index has names.
    pub name: Option<String>,
    pub item: Item,
}

/// A line of the index.
struct Line {
    hash: u32,
    name: Option<String>,
    offset: usize,
    len: usize,
}

fn put(out: &mut Vec<u8>, value: usize) {
    // (Nothing here comes near 4 GiB: `rebuilt` checks the data.)
    out.extend_from_slice(&(value as u32).to_le_bytes());
}

/// The table of the wave packs' names, without its length.
fn name_table(names: &[String]) -> Vec<u8> {
    let mut out = Vec::new();
    put(&mut out, names.len());
    let mut at = 0;
    for name in names {
        put(&mut out, at);
        at += name.len() + 1;
    }
    for name in names {
        out.extend_from_slice(name.as_bytes());
        out.push(0);
    }
    out
}

impl Rel {
    /// The entries in the order of their data.
    pub(super) fn by_offset(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.entries.len()).collect();
        order.sort_by_key(|&i| (self.entries[i].offset, self.entries[i].len));
        order
    }

    /// How far entries keep to multiples of when one before them grows: the entries of some types
    /// start at a multiple of 4 or 16, those of sounds and speech anywhere.
    fn alignment(&self) -> usize {
        match self.kind {
            Kind::Sounds | Kind::Speech => 1,
            Kind::Game => 16,
            _ => 4,
        }
    }

    /// The file with other wave packs (if given), changed entries (by index) and new ones.
    pub(super) fn rebuilt(
        &self,
        packs: Option<&[String]>,
        changed: &HashMap<usize, Item>,
        added: &[New],
    ) -> Result<Vec<u8>, RelError> {
        let mut data = Vec::with_capacity(self.data.len());
        let (mut entry_refs, mut pack_refs) = (Vec::new(), Vec::new());
        let mut place = |data: &mut Vec<u8>, item: &Item| {
            let offset = data.len();
            data.extend_from_slice(&item.bytes);
            entry_refs.extend(item.entries.iter().map(|at| offset + at));
            pack_refs.extend(item.packs.iter().map(|at| offset + at));
            offset
        };
        let mut lines: Vec<Line> =
            self.entries.iter().map(|e| Line { hash: e.hash, name: e.name.clone(), offset: 0, len: 0 }).collect();
        // Where the data read so far ends; what lies between entries is copied while nothing has moved.
        let mut end = 0;
        for index in self.by_offset() {
            let entry = &self.entries[index];
            let gap = self.data.get(end..entry.offset).ok_or_else(|| err("entries of the file overlap"))?;
            if data.len() == end {
                data.extend_from_slice(gap);
            } else {
                let to = self.alignment();
                let padding = (entry.offset % to + to - data.len() % to) % to;
                data.resize(data.len() + padding, 0);
            }
            let item = changed.get(&index).cloned().unwrap_or_else(|| self.item(entry));
            (lines[index].offset, lines[index].len) = (place(&mut data, &item), item.bytes.len());
            end = entry.offset + entry.len;
        }
        data.extend_from_slice(self.data.get(end..).unwrap_or_default());
        for new in added {
            data.resize(data.len().next_multiple_of(self.alignment()), 0);
            let line = Line {
                hash: new.hash,
                name: new.name.clone(),
                offset: place(&mut data, &new.item),
                len: new.item.bytes.len(),
            };
            lines.insert(self.index_place(&lines, new.hash), line);
        }
        if data.len() > i32::MAX as usize {
            return Err(err("the file would get too large"));
        }

        let mut out = Vec::with_capacity(data.len());
        put(&mut out, self.type_number as usize);
        put(&mut out, data.len());
        out.extend_from_slice(&data);
        let names = packs.map_or_else(|| self.name_table.clone(), name_table);
        put(&mut out, names.len());
        out.extend_from_slice(&names);
        self.put_index(&lines, &mut out);
        for refs in [&entry_refs, &pack_refs] {
            put(&mut out, refs.len());
            refs.iter().for_each(|at| put(&mut out, at + 8));
        }
        Ok(out)
    }

    /// Where the index takes a new entry: it is ordered by hash, in most files by the
    /// hash's lowest byte first. The settings are in no order.
    fn index_place(&self, lines: &[Line], hash: u32) -> usize {
        if self.kind == Kind::Config {
            return lines.len();
        }
        if self.kind == Kind::Speech || self.entries.is_sorted_by_key(|e| e.hash) && !self.by_low_byte() {
            return lines.partition_point(|l| l.hash < hash);
        }
        lines.partition_point(|l| (l.hash as u8, l.hash) < (hash as u8, hash))
    }

    fn by_low_byte(&self) -> bool {
        self.entries.is_sorted_by_key(|e| (e.hash as u8, e.hash))
    }

    fn put_index(&self, lines: &[Line], out: &mut Vec<u8>) {
        put(out, lines.len());
        if self.kind == Kind::Config {
            put(out, lines.iter().map(|l| 1 + l.name.as_ref().map_or(0, String::len)).sum());
        }
        for line in lines {
            if self.kind == Kind::Config {
                let name = line.name.as_deref().unwrap_or("");
                out.push(name.len() as u8);
                out.extend_from_slice(name.as_bytes());
            } else {
                put(out, line.hash as usize);
            }
            put(out, line.offset);
            put(out, line.len);
        }
    }
}
