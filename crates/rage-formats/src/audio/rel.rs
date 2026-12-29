//! GTA V audio configuration files (`*.datNN.rel` in `audio_rel.rpf/config`).
//!
//! Every file is the same container around entries of one kind (little endian):
//!
//! * `0x00` u32: the type number (the `NN` of the file name: 4, 10, 15, 16,
//!   22, 54, 149 to 151); `0x04` u32: length of the data block.
//! * The data block. Its first u32 is a tag of the build that wrote it; the
//!   entries follow. Offsets in the index count from the block's start.
//! * The name table: u32 length of what follows, u32 count, per name a u32
//!   offset into the strings after the offsets, then the zero-terminated
//!   strings. It names the wave packs (`RESIDENT\EXPLOSIONS`) and is empty in
//!   most files (length 4, count 0).
//! * The index: u32 count, then per entry a name hash, its offset and its
//!   length (12 bytes). The configuration file (`audioconfig.dat4.rel`) has
//!   names instead: a u32 with the size of all names, then per entry a length
//!   byte, the name, the offset and the length.
//! * Two tables of u32 counts and positions, counted from the file's start
//!   (the data block's offset plus 8): where the data holds the name hash of
//!   another entry, and where it holds the hash of a wave pack's name
//!   (lowercase, with `/`).
//!
//! An entry starts with its type byte, except in the speech files (type 4
//! with a hash index), whose entries are bare data.
//!
//! The index is ordered by the lowest byte of the hashes, then by the hashes;
//! speech files by the hashes alone, the configuration file not at all. The
//! bytes between entries are zero and only align them.
//!
//! The container layout was read off the game's own files and checked against
//! all of them; what the entries hold says `layouts.txt`. [`Rel::to_xml`] and
//! [`Rel::from_xml`] show a file as XML and write it back.

use std::collections::HashMap;

use rage_core::bytes::LeRead;
use rage_core::hash::joaat;

mod describe;
mod item;
mod layout;
mod write;
mod xml;

#[cfg(test)]
mod tests;

pub use describe::{Description, Field, Reference};
pub use xml::ROOT;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum RelError {
    #[error("not a GTA V audio data file: {0}")]
    Invalid(String),
}

fn err(msg: impl Into<String>) -> RelError {
    RelError::Invalid(msg.into())
}

/// What a file holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `audioconfig.dat4.rel`: named settings.
    Config,
    /// `speech*.dat4.rel`: voices and their lines.
    Speech,
    /// `*.dat10.rel`: modular synthesizers and their presets.
    Synth,
    /// `*.dat15.rel`: the dynamic mixer.
    Mixer,
    /// `*.dat16.rel`: curves.
    Curves,
    /// `*.dat22.rel`: sound categories.
    Categories,
    /// `*.dat54.rel`: sound definitions.
    Sounds,
    /// `*.dat149.rel` to `*.dat151.rel`: game data (vehicles, weapons, radio, …).
    Game,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Config => "Audio settings",
            Kind::Speech => "Speech",
            Kind::Synth => "Synthesizers",
            Kind::Mixer => "Dynamic mixer",
            Kind::Curves => "Curves",
            Kind::Categories => "Sound categories",
            Kind::Sounds => "Sound definitions",
            Kind::Game => "Game audio data",
        }
    }

    fn of(type_number: u32, named_index: bool) -> Option<Kind> {
        Some(match type_number {
            4 if named_index => Kind::Config,
            4 => Kind::Speech,
            10 => Kind::Synth,
            15 => Kind::Mixer,
            16 => Kind::Curves,
            22 => Kind::Categories,
            54 => Kind::Sounds,
            149..=151 => Kind::Game,
            _ => return None,
        })
    }
}

/// One entry of the index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The lowercase joaat hash of its name.
    pub hash: u32,
    /// Its name, in a file whose index has names.
    pub name: Option<String>,
    /// Where its data starts in the data block.
    pub offset: usize,
    pub len: usize,
}

/// A parsed audio data file.
#[derive(Debug, Clone)]
pub struct Rel {
    /// The number at the start of the file (4, 10, 15, 16, 22, 54, 149 to 151).
    pub type_number: u32,
    pub kind: Kind,
    /// The tag at the start of the data block.
    pub tag: u32,
    data: Vec<u8>,
    /// The name table without its length.
    name_table: Vec<u8>,
    /// The wave packs named by the file.
    pub pack_names: Vec<String>,
    pub entries: Vec<Entry>,
    /// Where the data holds the hash of another entry (sorted offsets into the data block).
    hash_refs: Vec<usize>,
    /// Where the data holds the hash of a wave pack.
    pack_refs: Vec<usize>,
    names: HashMap<u32, String>,
}

/// A bounds-checked cursor over the file.
#[derive(Clone, Copy)]
struct Reader<'a> {
    d: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn bytes(&mut self, n: usize, what: &str) -> Result<&'a [u8], RelError> {
        let end = self.pos.checked_add(n).filter(|&e| e <= self.d.len());
        let end = end.ok_or_else(|| err(format!("the {what} ends after the file ({n} bytes at {:#x})", self.pos)))?;
        let out = &self.d[self.pos..end];
        self.pos = end;
        Ok(out)
    }

    fn u32(&mut self, what: &str) -> Result<u32, RelError> {
        let b = self.bytes(4, what)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// A count of items of `size` bytes each, which the rest of the file must be able to hold.
    fn count(&mut self, size: usize, what: &str) -> Result<usize, RelError> {
        let n = self.u32(what)? as usize;
        if n > (self.d.len() - self.pos) / size {
            return Err(err(format!("the {what} claims {n} items, more than the file holds")));
        }
        Ok(n)
    }
}

impl Rel {
    /// Reads a file. Fails with a description of what is wrong; never panics.
    pub fn parse(file: &[u8]) -> Result<Rel, RelError> {
        let mut r = Reader { d: file, pos: 0 };
        let (type_number, data) = data_block(&mut r)?;
        let (name_table, pack_names) = name_table(&mut r)?;
        let (entries, mut r) = index(r, type_number, pack_names.is_empty(), data.len())?;
        let named_index = entries.iter().any(|e| e.name.is_some());
        let hash_refs = ref_table(&mut r, data.len(), "table of entry references")?;
        let pack_refs = ref_table(&mut r, data.len(), "table of pack references")?;
        let kind = Kind::of(type_number, named_index).ok_or_else(|| err("unknown type number"))?;
        let names = known_names(&entries, &pack_names);
        let tag = data.u32_at(0).unwrap_or(0);
        Ok(Rel { type_number, kind, tag, data, name_table, pack_names, entries, hash_refs, pack_refs, names })
    }

    /// The bytes of an entry.
    pub fn bytes(&self, entry: &Entry) -> &[u8] {
        self.data.get(entry.offset..entry.offset + entry.len).unwrap_or(&[])
    }

    /// The type byte an entry starts with; the entries of speech files have none.
    pub fn entry_type(&self, entry: &Entry) -> Option<u8> {
        if self.kind == Kind::Speech {
            return None;
        }
        self.bytes(entry).first().copied()
    }

    /// The name of an entry's type, where it is known.
    pub fn type_name(&self, entry: &Entry) -> Option<&'static str> {
        type_name(self.kind, self.entry_type(entry)?)
    }

    /// An entry's type as text: its name, or `type N`; empty in speech files.
    pub fn type_label(&self, entry: &Entry) -> String {
        match (self.type_name(entry), self.entry_type(entry)) {
            (Some(name), _) => name.to_owned(),
            (None, Some(t)) => format!("type {t}"),
            (None, None) => String::new(),
        }
    }

    /// How many entries there are of each type, by type byte.
    pub fn type_counts(&self) -> Vec<(u8, Option<&'static str>, usize)> {
        let mut counts = [0usize; 256];
        for t in self.entries.iter().filter_map(|e| self.entry_type(e)) {
            counts[t as usize] += 1;
        }
        let named = |t: usize| (t as u8, type_name(self.kind, t as u8), counts[t]);
        (0..256).filter(|&t| counts[t] > 0).map(named).collect()
    }

    /// The name behind a hash: from this file, from the names the application
    /// registered, or `hash_XXXXXXXX`; empty for 0.
    pub fn name_of(&self, hash: u32) -> String {
        match self.names.get(&hash) {
            Some(name) => name.clone(),
            None => crate::names::value(hash),
        }
    }

    /// What an entry is called: its name, or the name behind its hash.
    pub fn entry_name(&self, entry: &Entry) -> String {
        match &entry.name {
            Some(name) => name.clone(),
            None if entry.hash == 0 => "hash_00000000".to_owned(),
            None => self.name_of(entry.hash),
        }
    }
}

/// The name of the entry type `t` in a file of `kind`.
fn type_name(kind: Kind, t: u8) -> Option<&'static str> {
    layout::of(kind, t.into()).filter(|_| kind != Kind::Speech)?.name
}

/// The names the file itself gives: its named entries, its wave packs and the
/// one name every sound file uses for "no sound".
fn known_names(entries: &[Entry], pack_names: &[String]) -> HashMap<u32, String> {
    let mut names = HashMap::new();
    names.insert(joaat("null_sound"), "null_sound".to_owned());
    for name in pack_names {
        names.insert(joaat(&name.replace('\\', "/")), name.clone());
    }
    for e in entries {
        if let Some(name) = &e.name {
            names.insert(e.hash, name.clone());
        }
    }
    names
}

/// The type number and the data block at the start of the file.
fn data_block(r: &mut Reader) -> Result<(u32, Vec<u8>), RelError> {
    let type_number = r.u32("header")?;
    if Kind::of(type_number, false).is_none() {
        return Err(err(format!("unknown type number {type_number}")));
    }
    let data_len = r.u32("header")? as usize;
    if data_len < 4 {
        return Err(err("the data block is empty"));
    }
    Ok((type_number, r.bytes(data_len, "data block")?.to_vec()))
}

/// The name table and the names in it.
fn name_table(r: &mut Reader) -> Result<(Vec<u8>, Vec<String>), RelError> {
    let len = r.u32("name table")? as usize;
    let bytes = r.bytes(len, "name table")?;
    let mut table = Reader { d: bytes, pos: 0 };
    if len < 4 {
        return Ok((bytes.to_vec(), Vec::new()));
    }
    let count = table.count(4, "name table")?;
    let offsets = table.bytes(count * 4, "name table")?;
    let strings = &table.d[table.pos..];
    let mut names = Vec::with_capacity(count);
    for o in offsets.as_chunks::<4>().0 {
        let start = u32::from_le_bytes(*o) as usize;
        let rest = strings.get(start..).ok_or_else(|| err("a pack name lies outside the name table"))?;
        let end = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
        names.push(String::from_utf8_lossy(&rest[..end]).into_owned());
    }
    Ok((bytes.to_vec(), names))
}

/// The index and the reader behind it. Only the settings file has names in
/// its index; it is told apart from a speech file by trying names first.
fn index<'a>(
    r: Reader<'a>,
    type_number: u32,
    no_packs: bool,
    data_len: usize,
) -> Result<(Vec<Entry>, Reader<'a>), RelError> {
    if type_number == 4 && no_packs {
        let mut named = r;
        // (Some packs have a speech file without a line.)
        if let Ok(entries) = named_index(&mut named, data_len)
            && !entries.is_empty()
        {
            return Ok((entries, named));
        }
    }
    let mut hashed = r;
    let entries = hashed_index(&mut hashed, data_len)?;
    Ok((entries, hashed))
}

fn checked_entry(hash: u32, name: Option<String>, offset: u32, len: u32, data_len: usize) -> Result<Entry, RelError> {
    let (offset, len) = (offset as usize, len as usize);
    if offset.checked_add(len).is_none_or(|end| end > data_len) {
        let label = name.unwrap_or_else(|| format!("{hash:08X}"));
        return Err(err(format!("entry {label} lies outside the data block ({len} bytes at {offset:#x})")));
    }
    Ok(Entry { hash, name, offset, len })
}

fn hashed_index(r: &mut Reader, data_len: usize) -> Result<Vec<Entry>, RelError> {
    let count = r.count(12, "index")?;
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        let (hash, offset, len) = (r.u32("index")?, r.u32("index")?, r.u32("index")?);
        entries.push(checked_entry(hash, None, offset, len, data_len)?);
    }
    Ok(entries)
}

/// A name of the index: a length byte and that many characters.
fn index_name(r: &mut Reader) -> Result<String, RelError> {
    let len = r.bytes(1, "index")?[0] as usize;
    let raw = r.bytes(len, "index")?;
    if !raw.iter().all(|b| b.is_ascii_graphic()) {
        return Err(err("an entry name is not text"));
    }
    Ok(String::from_utf8_lossy(raw).into_owned())
}

fn named_index(r: &mut Reader, data_len: usize) -> Result<Vec<Entry>, RelError> {
    let count = r.count(9, "index")?;
    let names_len = r.u32("index")? as usize;
    let mut seen = 0usize;
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        let name = index_name(r)?;
        seen += 1 + name.len();
        let (offset, len) = (r.u32("index")?, r.u32("index")?);
        entries.push(checked_entry(joaat(&name), Some(name), offset, len, data_len)?);
    }
    if seen != names_len {
        return Err(err("the index names have another size than stated"));
    }
    Ok(entries)
}

/// A table of positions in the file, turned into sorted offsets into the
/// data block; positions outside the block are dropped.
fn ref_table(r: &mut Reader, data_len: usize, what: &str) -> Result<Vec<usize>, RelError> {
    let count = r.count(4, what)?;
    let raw = r.bytes(count * 4, what)?;
    let in_data = |p: usize| p.checked_sub(8).filter(|o| o + 4 <= data_len);
    let positions = raw.as_chunks::<4>().0.iter().map(|o| u32::from_le_bytes(*o) as usize);
    let mut refs: Vec<usize> = positions.filter_map(in_data).collect();
    refs.sort_unstable();
    refs.dedup();
    Ok(refs)
}
