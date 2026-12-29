//! GTA VI filter dictionaries (`.#fd`): which tracks of an animation count,
//! and how much (`pack:/onlyroot_filter.iff`, `pack:/bonemask_arms.iff`, …).
//!
//! A dictionary by hash, sorted: 1 at `0x18`, the hashes at `0x20` and the
//! filters at `0x30` (pointers), each with its count twice in 16 bits behind
//! it (`0x28`, `0x38`). It has no name of its own.
//!
//! * filter, `0x40` bytes: 1 at `0x08`, a checksum of the entries at `0x0C`
//!   (see [`from_text`]), 14 at `0x10`, its path at `0x18` (a
//!   text, see [`crate::anim::matcher6`]), its entries at `0x28` (count
//!   `0x30`, twice). Its hash in the dictionary is that of its path without
//!   the mount and `.iff`;
//! * entry, `0x30` bytes: the hash of a name at `0x00` (of a bone for a bone
//!   track), a weight at `0x04`, a text at `0x08`, the hash of what is
//!   animated at `0x28` (`boneRotation`, …, the names of
//!   [`crate::clip6::kind_name`]) and a mode at `0x2C`. Mode 1 has
//!   `0xFFFF_FFFF` for the hash and a pattern for the text (`SKEL_*`);
//!   the others have no text.
//!
//! Found by looking at the files. Not known: what mode 2 means (0 is the
//! usual one), what an entry of the name 0 stands for, and why some weights are above 1
//! (4, 6 and 1000 are seen; most are 0 or 1).

use rage_resource::{Resource, ResourceError};

use crate::anim::matcher6::text as read_name;
use crate::clip::bad;

mod text;
pub use text::from_text;

const FILTER_KIND: u32 = 14;
const ENTRY_SIZE: u64 = 0x30;
/// The hash of an entry that names its tracks by a pattern.
pub const BY_PATTERN: u32 = 0xFFFF_FFFF;

/// A track, or the tracks of a pattern, and their weight.
#[derive(Debug, Clone, PartialEq)]
pub struct FilterEntry {
    /// The hash of the track's name: of a bone's for a bone track.
    /// [`BY_PATTERN`] when `pattern` names the tracks.
    pub name: u32,
    /// Names with `*` for any text, of mode 1.
    pub pattern: Option<String>,
    /// The hash of what is animated (`boneRotation`, …).
    pub kind: u32,
    pub weight: f32,
    /// 0, 1 (by pattern) or 2.
    pub mode: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Filter {
    /// The path without the mount and `.iff`.
    pub name: String,
    /// The hash of the name, as the dictionary has it.
    pub hash: u32,
    pub entries: Vec<FilterEntry>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct FilterDictionary {
    /// Sorted by name.
    pub filters: Vec<Filter>,
}

fn read_entry(res: &Resource, at: u64) -> Result<FilterEntry, ResourceError> {
    let weight = f32::from_bits(res.u32(at + 0x04)?);
    if !weight.is_finite() {
        return Err(bad("a weight that is no number"));
    }
    let has_text = res.bytes(at + 0x08, 16)?.iter().any(|b| *b != 0);
    let pattern = if has_text { Some(read_name(res, at + 0x08)?) } else { None };
    Ok(FilterEntry { name: res.u32(at)?, pattern, kind: res.u32(at + 0x28)?, weight, mode: res.u32(at + 0x2C)? })
}

fn read_filter(res: &Resource, at: u64, hash: u32) -> Result<Filter, ResourceError> {
    if res.u32(at + 0x10)? != FILTER_KIND {
        return Err(bad("not a filter"));
    }
    let path = read_name(res, at + 0x18)?;
    let name = path.rsplit_once('/').map_or(path.as_str(), |(_, name)| name);
    let Some(name) = name.strip_suffix(".iff").filter(|n| !n.is_empty()) else {
        return Err(bad(format!("a filter without a name ({path:?})")));
    };
    let (list, count) = (res.u64(at + 0x28)?, u64::from(res.u16(at + 0x30)?));
    let entries = (0..count).map(|i| read_entry(res, list + i * ENTRY_SIZE)).collect::<Result<Vec<_>, _>>()?;
    Ok(Filter { name: name.to_owned(), hash, entries })
}

/// The number of filters of a dictionary.
fn filter_count(res: &Resource) -> Result<u16, ResourceError> {
    let root = Resource::ROOT;
    let count = res.u16(root + 0x28)?;
    if res.u64(root)? != 0 || res.u16(root + 0x38)? != count {
        return Err(bad("not a GTA VI filter dictionary"));
    }
    Ok(count)
}

/// Where the filters are, and their hashes.
fn places(res: &Resource) -> Result<Vec<(u64, u32)>, ResourceError> {
    let root = Resource::ROOT;
    let count = filter_count(res)?;
    let (hashes, pointers) = (res.u64(root + 0x20)?, res.u64(root + 0x30)?);
    (0..u64::from(count)).map(|i| Ok((res.u64(pointers + i * 8)?, res.u32(hashes + i * 4)?))).collect()
}

/// Parses a filter dictionary.
pub fn parse(res: &Resource) -> Result<FilterDictionary, ResourceError> {
    let filters = places(res)?.into_iter().map(|(at, hash)| read_filter(res, at, hash));
    let mut filters = filters.collect::<Result<Vec<_>, _>>()?;
    filters.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(FilterDictionary { filters })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: u64 = 0x5000_0000;
    const ENTRIES: usize = 0x800;

    fn ptr(d: &mut [u8], at: usize, to: usize) {
        d[at..at + 8].copy_from_slice(&(BASE + to as u64).to_le_bytes());
    }

    fn put(d: &mut [u8], at: usize, bytes: &[u8]) {
        d[at..at + bytes.len()].copy_from_slice(bytes);
    }

    /// A dictionary of filters (path, number of entries). The entries of all
    /// follow each other from [`ENTRIES`]: of the name 5, the kind 6, half
    /// the weight.
    pub(super) fn dictionary(filters: &[(&str, u16)]) -> Resource {
        let mut d = vec![0u8; 0x1000];
        d[0x18] = 1;
        ptr(&mut d, 0x20, 0x100);
        ptr(&mut d, 0x30, 0x140);
        (d[0x28], d[0x2A], d[0x38], d[0x3A]) = (filters.len() as u8, filters.len() as u8, filters.len() as u8, 9);
        let mut entry = ENTRIES;
        for (i, (path, entries)) in filters.iter().enumerate() {
            let (at, name) = (0x200 + i * 0x40, 0x400 + i * 0x40);
            put(&mut d, 0x100 + i * 4, &(0x70 + i as u32).to_le_bytes());
            ptr(&mut d, 0x140 + i * 8, at);
            d[at + 0x08] = 1;
            d[at + 0x10] = 14;
            ptr(&mut d, at + 0x18, name);
            put(&mut d, name, path.as_bytes());
            if *entries != 0 {
                ptr(&mut d, at + 0x28, entry);
            }
            put(&mut d, at + 0x30, &entries.to_le_bytes());
            for _ in 0..*entries {
                d[entry] = 5;
                put(&mut d, entry + 0x04, &0.5f32.to_le_bytes());
                d[entry + 0x28] = 6;
                entry += 0x30;
            }
        }
        Resource { version: 0, system: d, graphics: Vec::new() }
    }

    #[test]
    fn filters_are_listed_by_name_with_their_entries() {
        let mut res =
            dictionary(&[("pack:/onlyroot_filter.iff", 2), ("pack:/corebones.iff", 1), ("pack:/null.iff", 0)]);
        // The entry of `corebones`: every bone of a name that starts with `SKEL_`.
        let by_pattern = ENTRIES + 2 * 0x30;
        put(&mut res.system, by_pattern, &BY_PATTERN.to_le_bytes());
        put(&mut res.system, by_pattern + 0x08, b"SKEL_*");
        res.system[by_pattern + 0x17] = 0x80 | 6;
        res.system[by_pattern + 0x2C] = 1;

        let dict = parse(&res).unwrap();
        let entry = FilterEntry { name: 5, pattern: None, kind: 6, weight: 0.5, mode: 0 };
        assert_eq!(
            dict.filters,
            [
                Filter {
                    name: "corebones".into(),
                    hash: 0x71,
                    entries: vec![FilterEntry {
                        name: BY_PATTERN,
                        pattern: Some("SKEL_*".into()),
                        kind: 6,
                        weight: 0.5,
                        mode: 1
                    }]
                },
                Filter { name: "null".into(), hash: 0x72, entries: Vec::new() },
                Filter { name: "onlyroot_filter".into(), hash: 0x70, entries: vec![entry.clone(), entry] },
            ]
        );
        assert_eq!(parse(&dictionary(&[])).unwrap().filters, []);
    }

    #[test]
    fn what_is_no_filter_dictionary_is_refused() {
        let message = |res: Resource| parse(&res).unwrap_err().to_string();
        let format = |text: &str| bad(text).to_string();
        let sample = || dictionary(&[("pack:/onlyroot_filter.iff", 2)]);

        assert_eq!(
            message(dictionary(&[("pack:/idle.clip", 0)])),
            format("a filter without a name (\"pack:/idle.clip\")")
        );
        let mut counts = sample();
        counts.system[0x38] = 2;
        assert_eq!(message(counts), format("not a GTA VI filter dictionary"));

        let mut kind = sample();
        kind.system[0x210] = 2;
        assert_eq!(message(kind), format("not a filter"));

        let mut weight = sample();
        put(&mut weight.system, ENTRIES + 0x34, &f32::NAN.to_le_bytes());
        assert_eq!(message(weight), format("a weight that is no number"));

        let mut cut = sample();
        cut.system.truncate(ENTRIES + 0x40);
        assert!(parse(&cut).is_err());
    }
}
