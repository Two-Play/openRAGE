//! GTA IV's audio configuration (`effects.dat11`, `curves.dat12`, `sounds.dat15`, `categories.dat15`, `game.dat16`):
//! named entries such as sounds, categories, volume curves and radio stations. Read and written, also as text.
//!
//! The ancestor of GTA V's `.rel` files (see [`super::rel`]), little endian:
//!
//! * `0x00` u32 the number of the extension, `0x04` u32 length of the data block, then the block: a zero, and the
//!   entries, each after a zero byte. Entries of type 0 and 23 of a `.dat16` start at a multiple of four;
//! * names of the wave banks: u32 length of what follows, u32 count, u32 offsets, strings with a zero at their end;
//! * index: u32 count, u32 length of all names with a zero each, then per entry a length byte, the name, u32 offset
//!   in the block and u32 length;
//! * two lists with u32 count: where (from the start of the file) the hash of another entry's name is, and where that
//!   of a wave bank's name (with `/`).
//!
//! An entry is its type (u8), the place of its name among all names (u32), and what belongs to the type. That part
//! is not explained here: the text has its bytes, with the two kinds of names in place of their hashes and the
//! numbers of curves as numbers. Everything else is worked out when writing; all 16 files of the game and its
//! episodes come out byte for byte.

use std::collections::HashMap;
use std::fmt::Write;

use rage_core::bytes::LeRead;
use rage_core::hash::joaat;

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct ConfigError(String);

fn bad(msg: impl Into<String>) -> ConfigError {
    ConfigError(msg.into())
}

/// Before the data block.
const HEADER: usize = 8;
/// Type and place of the name.
const ENTRY_HEAD: usize = 5;
const CURVES: u32 = 12;
const GAME: u32 = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Part {
    Bytes(Vec<u8>),
    /// The hash of another entry's name.
    Entry(u32),
    /// The hash of a wave bank's name.
    Bank(u32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    name: String,
    kind: u8,
    parts: Vec<Part>,
}

/// An audio configuration file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// 11, 12, 15 or 16, as in the extension.
    kind: u32,
    banks: Vec<String>,
    entries: Vec<Entry>,
}

fn bank_hash(name: &str) -> u32 {
    joaat(&name.replace('\\', "/"))
}

/// Whether an entry starts at a multiple of four.
fn aligned(file: u32, kind: u8) -> bool {
    file == GAME && matches!(kind, 0 | 23)
}

/// Reads one after the other.
struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn bytes(&mut self, len: usize) -> Result<&'a [u8], ConfigError> {
        let bytes = self.at.checked_add(len).and_then(|end| self.data.get(self.at..end));
        self.at += len;
        bytes.ok_or_else(|| bad("the file ends too early"))
    }

    fn u32(&mut self) -> Result<u32, ConfigError> {
        self.bytes(4)?.u32_at(0).ok_or_else(|| bad("the file ends too early"))
    }

    fn numbers(&mut self) -> Result<Vec<u32>, ConfigError> {
        let count = self.u32()? as usize;
        let bytes = self.bytes(count.saturating_mul(4))?;
        Ok(bytes.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect())
    }
}

fn text(bytes: &[u8]) -> Result<String, ConfigError> {
    let text = std::str::from_utf8(bytes).ok().filter(|t| t.bytes().all(|b| (0x20..0x7F).contains(&b)));
    text.map(str::to_owned).ok_or_else(|| bad("a name is damaged"))
}

/// Reads a file. One that would not be written again as it is, is refused.
pub fn parse(data: &[u8]) -> Result<Config, ConfigError> {
    let mut r = Reader { data, at: 0 };
    let kind = r.u32()?;
    if !matches!(kind, 11 | 12 | 15 | 16) {
        return Err(bad(format!("{kind} is not a kind of audio configuration")));
    }
    let len = r.u32()? as usize;
    let block = r.bytes(len)?;
    let names = r.u32()? as usize;
    let banks = banks(r.bytes(names)?)?;
    let (count, _) = (r.u32()?, r.u32()?);
    let mut index = Vec::new();
    for _ in 0..count {
        let len = usize::from(r.bytes(1)?[0]);
        index.push((text(r.bytes(len)?)?, r.u32()? as usize, r.u32()? as usize));
    }
    let mut places: Vec<(usize, bool)> = r.numbers()?.into_iter().map(|p| (p as usize, false)).collect();
    places.extend(r.numbers()?.into_iter().map(|p| (p as usize, true)));
    places.sort_unstable();
    let mut places = &places[..];
    let mut entries = Vec::with_capacity(index.len());
    for (name, at, len) in index {
        let bytes = at.checked_add(len).and_then(|end| block.get(at..end)).filter(|b| b.len() >= ENTRY_HEAD);
        let bytes = bytes.ok_or_else(|| bad(format!("{name} lies outside of the file")))?;
        let inside = places.iter().take_while(|(p, _)| *p < HEADER + at + len).count();
        let (here, rest) = places.split_at(inside);
        places = rest;
        let parts = parts(bytes, HEADER + at, here).ok_or_else(|| bad(format!("the names in {name} are damaged")))?;
        entries.push(Entry { name, kind: bytes[0], parts });
    }
    let config = Config { kind, banks, entries };
    if config.write()? != data {
        return Err(bad("the file has something that is not known"));
    }
    Ok(config)
}

fn banks(data: &[u8]) -> Result<Vec<String>, ConfigError> {
    let mut r = Reader { data, at: 0 };
    let count = r.numbers()?.len();
    let strings = &data[r.at..];
    let banks = strings.split(|b| *b == 0).take(count).map(text).collect::<Result<Vec<_>, _>>()?;
    if banks.len() == count { Ok(banks) } else { Err(bad("the names of the wave banks are damaged")) }
}

/// Splits an entry that starts at `at` of the file where names are.
fn parts(bytes: &[u8], at: usize, places: &[(usize, bool)]) -> Option<Vec<Part>> {
    let mut parts = Vec::new();
    let mut from = ENTRY_HEAD;
    for (place, is_bank) in places {
        let place = place.checked_sub(at)?;
        let before = bytes.get(from..place)?;
        if !before.is_empty() {
            parts.push(Part::Bytes(before.to_vec()));
        }
        let hash = bytes.u32_at(place)?;
        parts.push(if *is_bank { Part::Bank(hash) } else { Part::Entry(hash) });
        from = place + 4;
    }
    if from < bytes.len() {
        parts.push(Part::Bytes(bytes[from..].to_vec()));
    }
    Some(parts)
}

fn put_numbers(out: &mut Vec<u8>, numbers: &[u32]) {
    out.extend((numbers.len() as u32).to_le_bytes());
    out.extend(numbers.iter().flat_map(|n| n.to_le_bytes()));
}

impl Config {
    /// Number of entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The configuration as a file.
    pub fn write(&self) -> Result<Vec<u8>, ConfigError> {
        let mut block = Vec::new();
        let (mut index, mut names) = (Vec::new(), 0u32);
        let (mut entry_places, mut bank_places) = (Vec::new(), Vec::new());
        for entry in &self.entries {
            block.push(0);
            if aligned(self.kind, entry.kind) {
                block.resize(block.len().next_multiple_of(4), 0);
            }
            let start = block.len();
            block.push(entry.kind);
            block.extend(names.to_le_bytes());
            for part in &entry.parts {
                let here = (HEADER + block.len()) as u32;
                match part {
                    Part::Bytes(bytes) => block.extend(bytes),
                    Part::Entry(hash) => {
                        entry_places.push(here);
                        block.extend(hash.to_le_bytes());
                    }
                    Part::Bank(hash) => {
                        bank_places.push(here);
                        block.extend(hash.to_le_bytes());
                    }
                }
            }
            let len = u8::try_from(entry.name.len()).map_err(|_| bad(format!("{} is too long", entry.name)))?;
            index.push(len);
            index.extend(entry.name.as_bytes());
            index.extend((start as u32).to_le_bytes());
            index.extend(((block.len() - start) as u32).to_le_bytes());
            names += u32::from(len) + 1;
        }
        let mut banks = Vec::new();
        let mut offsets = Vec::new();
        for bank in &self.banks {
            offsets.push(banks.len() as u32);
            banks.extend(bank.as_bytes());
            banks.push(0);
        }
        let mut out = Vec::with_capacity(block.len() + index.len());
        out.extend(self.kind.to_le_bytes());
        out.extend((block.len() as u32).to_le_bytes());
        out.extend(block);
        out.extend(((4 + 4 * offsets.len() + banks.len()) as u32).to_le_bytes());
        put_numbers(&mut out, &offsets);
        out.extend(banks);
        out.extend((self.entries.len() as u32).to_le_bytes());
        out.extend(names.to_le_bytes());
        out.extend(index);
        put_numbers(&mut out, &entry_places);
        put_numbers(&mut out, &bank_places);
        Ok(out)
    }

    /// The configuration as text ([`from_text`] reads it).
    pub fn to_text(&self) -> String {
        let known: HashMap<u32, &str> = self.entries.iter().map(|e| (joaat(&e.name), e.name.as_str())).collect();
        let banks: HashMap<u32, &str> = self.banks.iter().map(|b| (bank_hash(b), b.as_str())).collect();
        let show = |names: &HashMap<u32, &str>, hash: &u32| {
            names.get(hash).map_or_else(|| format!("0x{hash:08x}"), |n| (*n).to_owned())
        };
        let mut out = String::from(TEXT_HEADER);
        // Writing to a string does not fail.
        let _ = writeln!(out, "\nfile dat{}", self.kind);
        self.banks.iter().for_each(|b| _ = writeln!(out, "wave-bank {b}"));
        for entry in &self.entries {
            let _ = writeln!(out, "\nentry {} {}", entry.kind, entry.name);
            for part in &entry.parts {
                let _ = match part {
                    Part::Bytes(bytes) => {
                        push_bytes(&mut out, bytes, self.kind == CURVES);
                        Ok(())
                    }
                    Part::Entry(hash) => writeln!(out, "  name {}", show(&known, hash)),
                    Part::Bank(hash) => writeln!(out, "  bank {}", show(&banks, hash)),
                };
            }
        }
        out
    }
}

/// Bytes in lines of 16, for curves with every four that are one as a number.
fn push_bytes(out: &mut String, bytes: &[u8], numbers: bool) {
    for line in bytes.chunks(16) {
        out.push(' ');
        for word in line.chunks(4) {
            let number = word.try_into().ok().map(f32::from_le_bytes).filter(|_| numbers);
            match number.filter(|n| *n == 0.0 && n.is_sign_positive() || (1e-5..1e7).contains(&n.abs())) {
                // Always with a point: that tells it from bytes.
                Some(number) => _ = write!(out, " {number:?}"),
                None => {
                    out.push(' ');
                    word.iter().for_each(|b| _ = write!(out, "{b:02x}"));
                }
            }
        }
        out.push('\n');
    }
}

const TEXT_HEADER: &str = "\
# GTA IV's audio configuration (.dat11, .dat12, .dat15, .dat16). Put it back with `openrage text FILE --import`.
# `entry TYPE NAME` starts an entry; its content are bytes (0a0020ff), numbers with a point (0.5, stored in four
# bytes), `name NAME` for another entry and `bank NAME` for a wave bank. A name that is not in this file is a
# number (0x...). Entries can be changed, added and removed; what most bytes mean is not known.
";

/// Reads the text form.
pub fn from_text(text: &str) -> Result<Config, ConfigError> {
    let mut config = Config { kind: 0, banks: Vec::new(), entries: Vec::new() };
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if !line.is_empty() && !line.starts_with('#') {
            config.line(line).map_err(|what| bad(format!("line {}: {what}", i + 1)))?;
        }
    }
    if config.kind == 0 {
        return Err(bad("the text does not say which file it is"));
    }
    let mut names = std::collections::HashSet::new();
    match config.entries.iter().find(|e| !names.insert(joaat(&e.name))) {
        Some(twice) => Err(bad(format!("there are two entries {}", twice.name))),
        None => Ok(config),
    }
}

impl Config {
    fn line(&mut self, line: &str) -> Result<(), String> {
        let (word, rest) = line.split_once(' ').map_or((line, ""), |(w, r)| (w, r.trim()));
        let entry = self.entries.last_mut().ok_or("this is not in an entry");
        match word {
            "file" => {
                let kind = rest.strip_prefix("dat").and_then(|k| k.parse().ok());
                self.kind = kind.filter(|k| matches!(k, 11 | 12 | 15 | 16)).ok_or("not a kind of file")?;
            }
            "wave-bank" => self.banks.push(name(rest)?),
            "entry" => {
                let (kind, title) = rest.split_once(' ').ok_or("an entry needs a type and a name")?;
                let kind = kind.parse().map_err(|_| format!("{kind:?} is not a type"))?;
                self.entries.push(Entry { name: name(title.trim())?, kind, parts: Vec::new() });
            }
            "name" => entry?.parts.push(Part::Entry(hash(rest, joaat)?)),
            "bank" => {
                let bank = hash(rest, bank_hash)?;
                if !self.banks.iter().any(|b| bank_hash(b) == bank) {
                    return Err(format!("{rest} is not among the wave banks at the start"));
                }
                entry?.parts.push(Part::Bank(bank));
            }
            _ => {
                let bytes = line.split_whitespace().map(value).collect::<Result<Vec<_>, _>>()?.concat();
                let parts = &mut entry?.parts;
                match parts.last_mut() {
                    Some(Part::Bytes(last)) => last.extend(bytes),
                    _ => parts.push(Part::Bytes(bytes)),
                }
            }
        }
        Ok(())
    }
}

fn name(name: &str) -> Result<String, String> {
    let fits = !name.is_empty() && name.len() < 256 && name.bytes().all(|b| (0x20..0x7F).contains(&b));
    if fits { Ok(name.to_owned()) } else { Err(format!("{name:?} cannot be a name")) }
}

fn hash(text: &str, of: fn(&str) -> u32) -> Result<u32, String> {
    match text.strip_prefix("0x") {
        Some(digits) => u32::from_str_radix(digits, 16).map_err(|_| format!("{text} is not a hash")),
        None => name(text).map(|n| of(&n)),
    }
}

/// The bytes a word stands for: pairs of digits, or a number with a point.
fn value(word: &str) -> Result<Vec<u8>, String> {
    let wrong = || format!("{word:?} is neither bytes nor a number with a point");
    if word.contains('.') {
        let number = word.parse::<f32>().ok().filter(|n| n.is_finite());
        return number.map(|n| n.to_le_bytes().to_vec()).ok_or_else(wrong);
    }
    let digits = word.bytes().all(|b| b.is_ascii_hexdigit()) && word.len().is_multiple_of(2);
    let bytes = || (0..word.len()).step_by(2).map(|i| u8::from_str_radix(&word[i..i + 2], 16).ok()).collect();
    digits.then(bytes).flatten().ok_or_else(wrong)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Config {
        let entry = |name: &str, kind, parts| Entry { name: name.into(), kind, parts };
        Config {
            kind: GAME,
            banks: vec!["RESIDENT\\DOORS".into()],
            entries: vec![
                entry("A DOOR", 12, vec![Part::Bytes(vec![1, 2]), Part::Bank(bank_hash("RESIDENT\\DOORS"))]),
                entry("ZONE", 23, vec![Part::Entry(joaat("A DOOR")), Part::Entry(7), Part::Bytes(vec![9; 17])]),
            ],
        }
    }

    #[test]
    fn a_file_reads_back_as_written() {
        let file = sample().write().unwrap();
        assert_eq!(parse(&file).unwrap(), sample());
        // The second entry starts at a multiple of four of the block, and knows where its name is.
        assert_eq!((file[HEADER + 13..HEADER + 16].to_vec(), file[HEADER + 16]), (vec![0; 3], 23));
        assert_eq!(file.u32_at(HEADER + 17), Some(7));
    }

    #[test]
    fn a_text_reads_back_as_written() {
        let text = sample().to_text();
        let expected = "\nfile dat16\nwave-bank RESIDENT\\DOORS\n\nentry 12 A DOOR\n  0102\n  bank RESIDENT\\DOORS\n\n\
                        entry 23 ZONE\n  name A DOOR\n  name 0x00000007\n  09090909 09090909 09090909 09090909\n  09\n";
        assert_eq!(text.strip_prefix(TEXT_HEADER).unwrap(), expected);
        assert_eq!(from_text(&text).unwrap(), sample());
    }

    #[test]
    fn curves_have_numbers() {
        let mut bytes = Vec::new();
        for number in [0.35f32, 2.0, -0.0, f32::NAN] {
            bytes.extend(number.to_le_bytes());
        }
        let entry = Entry { name: "FADE".into(), kind: 4, parts: vec![Part::Bytes(bytes)] };
        let curve = Config { kind: CURVES, banks: vec![], entries: vec![entry] };
        let text = curve.to_text();
        assert!(text.contains("entry 4 FADE\n  0.35 2.0 00000080 0000c07f\n"), "{text}");
        assert_eq!(from_text(&text).unwrap(), curve);
        let changed = from_text(&text.replace("0.35", "0.5")).unwrap().write().unwrap();
        assert_eq!(parse(&changed).unwrap().to_text(), text.replace("0.35", "0.5"));
    }

    #[test]
    fn what_does_not_fit_is_refused() {
        let file = sample().write().unwrap();
        assert!(parse(&file[..file.len() - 1]).is_err());
        assert!(parse(&[&file[..], &[0]].concat()).is_err());
        let mut broken = file.clone();
        broken[HEADER] = 1; // The zero before the first entry.
        assert!(parse(&broken).unwrap_err().to_string().contains("not known"));
        assert!(parse(&[9; 40]).is_err());
        let refused = |from: &str, to: &str| from_text(&sample().to_text().replace(from, to)).unwrap_err().to_string();
        assert!(refused("file dat16", "").contains("which file"));
        assert!(refused("dat16", "dat13").contains("line 6: not a kind"));
        assert!(refused("ZONE", "a door").contains("two entries a door"));
        assert!(refused("0102", "010").contains("\"010\" is neither"));
        assert!(refused("  bank RESIDENT", "  bank OTHER").contains("not among the wave banks"));
        assert!(refused("entry 12 A DOOR\n", "").contains("not in an entry"));
    }
}
