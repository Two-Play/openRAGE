//! New `.ymap` and `.ytyp` files that hold nothing yet.
//!
//! A metadata file describes the structures it uses, and [`from_xml`](super::write::from_xml) writes a file with the
//! descriptions of the file it came from. A new one comes from none, so the descriptions are kept here (`schema/`):
//! all that any map or object type file of the game has, in one table for both. An entity can have extensions in
//! either. They are facts about the format, as read from every such file: in each game a structure is described the
//! same way in all of them, except the base archetype in 13 old files of GTA V, whose shorter form is left out.
//!
//! A new file describes all of these, more than any of the game's own does, so that its XML can use them.

use super::pso::write::int;
use super::*;
use rage_core::hash::joaat;

/// What a new file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `.ymap`: the objects of a part of the map.
    Map,
    /// `.ytyp`: object types.
    Types,
}

impl Kind {
    pub fn of_extension(extension: &str) -> Option<Self> {
        match extension {
            "ymap" => Some(Self::Map),
            "ytyp" => Some(Self::Types),
            _ => None,
        }
    }

    /// The name of the root structure.
    fn root(self) -> &'static str {
        match self {
            Self::Map => "CMapData",
            Self::Types => "CMapTypes",
        }
    }
}

/// The game a new file is for, as far as the structures differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    Gta5,
    Gta5Enhanced,
    Rdr2,
}

impl Layout {
    /// The tables of its structures; of two descriptions, the first counts.
    fn tables(self) -> &'static [&'static str] {
        const GTA5: &str = include_str!("schema/gta5.txt");
        match self {
            Self::Gta5 => &[GTA5],
            Self::Gta5Enhanced => &[include_str!("schema/gta5_enhanced.txt"), GTA5],
            Self::Rdr2 => &[include_str!("schema/rdr2.txt")],
        }
    }
}

/// A new file for GTA V named `name` (without the extension), as a standalone RSC7 file.
pub fn gta5(kind: Kind, enhanced: bool, name: &str) -> Result<Vec<u8>, MetaError> {
    let layout = if enhanced { Layout::Gta5Enhanced } else { Layout::Gta5 };
    let first = Resource::from_rsc7(&super::write::from_xml(&template(kind, layout)?, &empty_xml(kind, name))?)?;
    // From its own XML once more, which names every field: the unused fourth number of a vector is then as in the
    // game's files, not zero as in a field the XML leaves out.
    super::write::from_xml(&first, &to_xml(&first)?.0)
}

/// A new file for Red Dead Redemption 2 named `name` (without the extension).
pub fn rdr2(kind: Kind, name: &str) -> Result<Resource, MetaError> {
    write_rdr2::new_from_xml(&template(kind, Layout::Rdr2)?, &[], &empty_xml(kind, name))
}

/// The XML of a file that holds only its name: the game's files hold the hash of their file name.
fn empty_xml(kind: Kind, name: &str) -> String {
    let (root, hash) = (kind.root(), joaat(name));
    format!("<{root}><name>hash_{hash:08X}</name></{root}>")
}

/// A description of a structure or an enum: its info without the pointer to its entries, and those.
struct Described {
    info: Vec<u8>,
    entries: Vec<u8>,
}

#[derive(Default)]
struct Schema {
    structs: Vec<Described>,
    enums: Vec<Described>,
}

/// A file with every description and a root structure full of zeros, for the writer to start from.
pub fn template(kind: Kind, layout: Layout) -> Result<Resource, MetaError> {
    let Schema { structs, enums } = schema(layout).map_err(MetaError::Invalid)?;
    let rdr2 = layout == Layout::Rdr2;
    // Where the root has the number of the root block and the pointers to the lists.
    let (root_size, root_block, lists) = if rdr2 { (0x60, 0x20, 0x28) } else { (0x70, 0x1C, 0x20) };
    let mut data = vec![0; root_size];
    data[0x10..0x18].copy_from_slice(if rdr2 { b"0DRPy\0\0\0" } else { b"0DRPy\0\x01\0" });
    if !rdr2 {
        // Where the game that wrote most of the files had the code of this class; it puts in its own when it loads one.
        data[..8].copy_from_slice(&0x1_405B_AFC0_u64.to_le_bytes());
    }
    data[root_block..root_block + 4].copy_from_slice(&1_u32.to_le_bytes());
    let root = names::parse(kind.root());
    let size = structs.iter().find(|s| u32_at(&s.info, 0) == Ok(root)).and_then(|s| u32_at(&s.info, 0x18).ok());
    let size = size.ok_or_else(|| MetaError::Invalid(format!("{} is not described", kind.root())))?;
    let block = add(&mut data, &vec![0; size as usize]);
    let info = [&root.to_le_bytes()[..], &size.to_le_bytes(), &block.to_le_bytes()].concat();
    for (i, (items, entries_at)) in [(&structs, 0x10), (&enums, 0x08)].into_iter().enumerate() {
        let list = add_infos(&mut data, items, entries_at);
        point(&mut data, lists + i * 8, list);
        data[0x48 + i * 2..][..2].copy_from_slice(&(items.len() as u16).to_le_bytes());
    }
    let info = add(&mut data, &info);
    point(&mut data, lists + 0x10, info);
    data[0x4C..0x4E].copy_from_slice(&1_u16.to_le_bytes());
    if rdr2 {
        // Every file has the block of checksums; the writer writes it empty.
        let checksums = add(&mut data, &[0; 0x50]);
        point(&mut data, 0x40, checksums);
    }
    data.resize(data.len().next_multiple_of(16), 0);
    let version = if rdr2 { VERSION_RDR2 } else { VERSION };
    Ok(Resource { version, system: data, graphics: Vec::new() })
}

/// Adds bytes at the next multiple of 16; returns their address.
fn add(data: &mut Vec<u8>, bytes: &[u8]) -> u64 {
    data.resize(data.len().next_multiple_of(16), 0);
    let at = data.len();
    data.extend_from_slice(bytes);
    Resource::ROOT + at as u64
}

fn point(data: &mut [u8], at: usize, to: u64) {
    data[at..at + 8].copy_from_slice(&to.to_le_bytes());
}

/// The infos with their entries; `entries_at` is where an info points to them.
fn add_infos(data: &mut Vec<u8>, items: &[Described], entries_at: usize) -> u64 {
    let mut infos = Vec::new();
    for item in items {
        let entries = add(data, &item.entries);
        let mut info = item.info.clone();
        point(&mut info, entries_at, entries);
        infos.extend(info);
    }
    add(data, &infos)
}

/// Reads the tables of a game.
fn schema(layout: Layout) -> Result<Schema, String> {
    let mut out = Schema::default();
    let mut seen = std::collections::HashSet::new();
    for table in layout.tables() {
        let mut lines = table.lines().filter(|l| !l.starts_with('#')).peekable();
        while let Some(head) = lines.next() {
            let mut entries = Vec::new();
            while let Some(line) = lines.next_if(|l| l.starts_with(' ')) {
                entries.push(line.split_whitespace().collect::<Vec<_>>());
            }
            let words: Vec<&str> = head.split_whitespace().collect();
            let [_, name, ..] = words[..] else { return Err(bad(head)) };
            if !seen.insert(names::parse(name)) {
                continue;
            }
            match words[..] {
                ["struct", name, key, flags, size] => {
                    out.structs.push(structure([name, key, flags, size], &entries).ok_or_else(|| bad(head))?);
                }
                ["enum", name, key] => {
                    out.enums.push(enumeration([name, key], &entries, layout).ok_or_else(|| bad(head))?);
                }
                _ => return Err(bad(head)),
            }
        }
    }
    Ok(out)
}

fn bad(line: &str) -> String {
    format!("the table of structures cannot be read at `{line}`")
}

fn hex(text: &str) -> Option<u32> {
    u32::from_str_radix(text, 16).ok()
}

fn number<T: TryFrom<i128>>(text: &str) -> Option<T> {
    T::try_from(int(text).ok()?).ok()
}

/// A structure info (32 bytes) and its entries (16 bytes each).
fn structure([name, key, flags, size]: [&str; 4], entries: &[Vec<&str>]) -> Option<Described> {
    let mut info = Vec::with_capacity(STRUCT_INFO_SIZE as usize);
    for n in [names::parse(name), hex(key)?, hex(flags)?, 0, 0, 0, number(size)?] {
        info.extend(u32::to_le_bytes(n));
    }
    info.extend([0; 2]);
    info.extend(u16::try_from(entries.len()).ok()?.to_le_bytes());
    let mut out = Vec::new();
    for entry in entries {
        let [name, offset, kind, flags, index, reference] = entry[..] else { return None };
        // The entry that describes the items of the array after it has no name of its own.
        let name = if name == "-" { ARRAYINFO } else { names::parse(name) };
        out.extend(name.to_le_bytes());
        out.extend(number::<u32>(offset)?.to_le_bytes());
        out.extend([u8::try_from(hex(kind)?).ok()?, number(flags)?]);
        out.extend(number::<u16>(index)?.to_le_bytes());
        out.extend(number::<u32>(reference).unwrap_or_else(|| names::parse(reference)).to_le_bytes());
    }
    Some(Described { info, entries: out })
}

/// An enum info (24 bytes) and its values: name and value, in Red Dead Redemption 2 the other way round in 64 bits.
fn enumeration([name, key]: [&str; 2], values: &[Vec<&str>], layout: Layout) -> Option<Described> {
    let mut info = Vec::with_capacity(ENUM_INFO_SIZE as usize);
    for n in [names::parse(name), hex(key)?, 0, 0, u32::try_from(values.len()).ok()?, 0] {
        info.extend(n.to_le_bytes());
    }
    let mut out = Vec::new();
    for entry in values {
        let [name, value] = entry[..] else { return None };
        let name = names::parse(name);
        if layout == Layout::Rdr2 {
            out.extend(number::<u64>(value)?.to_le_bytes());
            out.extend(u64::from(name).to_le_bytes());
        } else {
            out.extend(name.to_le_bytes());
            out.extend(number::<i32>(value)?.to_le_bytes());
        }
    }
    Some(Described { info, entries: out })
}

#[cfg(test)]
mod tests;
