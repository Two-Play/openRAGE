//! Filter dictionaries as text, and changed ones written.

use std::fmt::Write;

use rage_resource::{Resource, ResourceError};

use super::{BY_PATTERN, ENTRY_SIZE, Filter, FilterDictionary, FilterEntry, bad, parse, places};
use crate::anim::hash_text;
use crate::world::grid::{lines, number};

/// Longest text that has a place in its entry.
const PATTERN_IN_PLACE: usize = 14;
/// Most entries a filter's 16-bit count can say.
const MAX_ENTRIES: usize = u16::MAX as usize;

const TEXT_HEADER: &str = "\
# Animation filters of GTA VI: which tracks of an animation count, and how much.
# A line per track: what is animated, the bone (or other name), the weight and, if it is not 0, the mode.
# A name in quotes is a pattern, * standing for any text. Names nobody knows are written as hash_XXXXXXXX.
# Tracks can be changed, added and removed; filters cannot be added or removed.
";

impl FilterDictionary {
    /// The dictionary as text, see [`from_text`].
    pub fn to_text(&self) -> String {
        let mut out = String::from(TEXT_HEADER);
        // Writing to a string does not fail.
        for filter in &self.filters {
            let _ = writeln!(out, "\nfilter {}", filter.name);
            for e in &filter.entries {
                let name = e.pattern.as_ref().map_or_else(|| hash_text::show(e.name), |p| format!("\"{p}\""));
                let _ = write!(out, "  {} {name} {}", hash_text::show(e.kind), e.weight);
                let usual = if e.pattern.is_some() { 1 } else { 0 };
                let _ = if e.mode == usual { writeln!(out) } else { writeln!(out, " mode {}", e.mode) };
            }
        }
        out
    }
}

/// A track of a text.
fn read_entry(words: &[&str]) -> Result<FilterEntry, String> {
    let (kind, name, weight, mode) = match words {
        [kind, name, weight] => (*kind, *name, *weight, None),
        [kind, name, weight, "mode", mode] => (*kind, *name, *weight, Some(*mode)),
        _ => return Err("expected what is animated, a name and a weight".into()),
    };
    let pattern = name.strip_prefix('"').map(|n| n.strip_suffix('"').ok_or("a pattern without its end quote"));
    let pattern = pattern.transpose()?.map(str::to_owned);
    if pattern.as_ref().is_some_and(|p| p.is_empty() || p.len() > PATTERN_IN_PLACE || !p.is_ascii()) {
        return Err(format!("a pattern has 1 to {PATTERN_IN_PLACE} letters"));
    }
    let mode = match mode {
        Some(word) => word.parse().ok().filter(|m| *m <= 2).ok_or("the mode is 0, 1 or 2")?,
        None => u32::from(pattern.is_some()),
    };
    if (mode == 1) != pattern.is_some() {
        return Err("mode 1 is that of a pattern".into());
    }
    let name = if pattern.is_some() { BY_PATTERN } else { hash_text::read(name) };
    Ok(FilterEntry { name, pattern, kind: hash_text::read(kind), weight: number(weight)?, mode })
}

/// The filters a text stands for: those of `old` with other entries.
fn read_text(text: &str, old: &FilterDictionary) -> Result<FilterDictionary, String> {
    let mut filters: Vec<Filter> = Vec::new();
    for (n, words) in lines(text) {
        if let ["filter", name] = words[..] {
            let known = old.filters.get(filters.len()).filter(|f| f.name == name);
            let known = known.ok_or_else(|| {
                format!("line {n}: filter {name} is not the next one of the file; none can be added, removed or moved")
            })?;
            filters.push(Filter { entries: Vec::new(), ..known.clone() });
            continue;
        }
        let filter = filters.last_mut().ok_or_else(|| format!("line {n}: this is not in a filter"))?;
        filter.entries.push(read_entry(&words).map_err(|e| format!("line {n}: {e}"))?);
        if filter.entries.len() > MAX_ENTRIES {
            return Err(format!("filter {} has more than {MAX_ENTRIES} tracks", filter.name));
        }
    }
    match old.filters.get(filters.len()) {
        Some(missing) => Err(format!("filter {} is missing", missing.name)),
        None => Ok(FilterDictionary { filters }),
    }
}

/// The number a filter keeps to tell filters apart: a CRC-32 over the weight, the name, the mode (a byte) and the
/// kind of every entry, a pattern in front of them. Holds for all 308 filters with entries of the game.
fn checksum(entries: &[FilterEntry]) -> u32 {
    let mut crc = flate2::Crc::new();
    for e in entries {
        crc.update(e.pattern.as_deref().unwrap_or_default().as_bytes());
        crc.update(&e.weight.to_le_bytes());
        crc.update(&e.name.to_le_bytes());
        crc.update(&[e.mode as u8]);
        crc.update(&e.kind.to_le_bytes());
    }
    crc.sum()
}

/// An entry as it is stored.
fn stored(e: &FilterEntry) -> [u8; ENTRY_SIZE as usize] {
    let mut out = [0; ENTRY_SIZE as usize];
    out[..4].copy_from_slice(&e.name.to_le_bytes());
    out[4..8].copy_from_slice(&e.weight.to_le_bytes());
    if let Some(pattern) = &e.pattern {
        out[8..8 + pattern.len()].copy_from_slice(pattern.as_bytes());
        out[0x17] = 0x80 | pattern.len() as u8;
    }
    out[0x28..0x2C].copy_from_slice(&e.kind.to_le_bytes());
    out[0x2C..].copy_from_slice(&e.mode.to_le_bytes());
    out
}

/// Writes `entries` into the filter at `at`, behind everything else if there are more than before.
fn write_entries(res: &mut Resource, at: u64, old: usize, entries: &[FilterEntry]) -> Result<(), ResourceError> {
    let sum = checksum(entries);
    let bytes: Vec<u8> = entries.iter().flat_map(stored).collect();
    let mut list = res.u64(at + 0x28)?;
    if entries.len() > old {
        let end = res.system.len().next_multiple_of(16);
        res.system.resize(end, 0);
        res.system.extend(&bytes);
        list = Resource::ROOT + end as u64;
    } else if !bytes.is_empty() {
        put(res, list, &bytes)?;
    }
    if entries.is_empty() {
        list = 0;
    }
    let count = entries.len() as u16;
    put(res, at + 0x0C, &sum.to_le_bytes())?;
    put(res, at + 0x28, &list.to_le_bytes())?;
    put(res, at + 0x30, &[count.to_le_bytes(), count.to_le_bytes()].concat())
}

fn put(res: &mut Resource, at: u64, bytes: &[u8]) -> Result<(), ResourceError> {
    let start = at.checked_sub(Resource::ROOT).and_then(|s| usize::try_from(s).ok());
    let place = start.and_then(|s| res.system.get_mut(s..s.checked_add(bytes.len())?));
    place.ok_or_else(|| bad("a list outside the file"))?.copy_from_slice(bytes);
    Ok(())
}

/// The dictionary with what `text` (from [`FilterDictionary::to_text`], changed) says; `None` if that is what it
/// says already.
pub fn from_text(text: &str, res: &Resource) -> Result<Option<Resource>, ResourceError> {
    let old = parse(res)?;
    let new = read_text(text, &old).map_err(bad)?;
    if new == old {
        return Ok(None);
    }
    let mut out = res.clone();
    for (before, after) in old.filters.iter().zip(&new.filters).filter(|(a, b)| a != b) {
        let place = places(res)?.into_iter().find(|(_, hash)| *hash == before.hash);
        let (at, _) = place.ok_or_else(|| bad("a filter without a place"))?;
        write_entries(&mut out, at, before.entries.len(), &after.entries)?;
    }
    // (A second look at what the game will get.)
    if parse(&out)? != new {
        return Err(bad("the written filters do not read back the same"));
    }
    Ok(Some(out))
}

#[cfg(test)]
mod tests {
    use super::super::tests::dictionary;
    use super::*;

    fn sample() -> Resource {
        dictionary(&[("pack:/onlyroot_filter.iff", 2), ("pack:/corebones.iff", 1), ("pack:/null.iff", 0)])
    }

    fn text(res: &Resource) -> String {
        parse(res).unwrap().to_text()
    }

    #[test]
    fn a_dictionary_reads_as_text_and_the_text_changes_nothing() {
        let text = text(&sample());
        let track = "  hash_00000006 hash_00000005 0.5\n";
        let body = format!("\nfilter corebones\n{track}\nfilter null\n\nfilter onlyroot_filter\n{track}{track}");
        assert_eq!(text.strip_prefix(TEXT_HEADER).unwrap(), body);
        assert!(from_text(&text, &sample()).unwrap().is_none());
    }

    #[test]
    fn tracks_can_be_changed_added_and_removed() {
        let before = text(&sample());
        let wanted = before
            .replace("filter corebones\n", "filter corebones\n  hash_00000006 \"SKEL_*\" 1\n")
            .replace("filter null\n", "filter null\n  hash_00000006 - 4 mode 2\n")
            .replace("onlyroot_filter\n  hash_00000006 hash_00000005 0.5\n", "onlyroot_filter\n");
        let after = from_text(&wanted, &sample()).unwrap().unwrap();
        assert_eq!(text(&after), wanted);
        assert_eq!(after.system.len() % 16, 0);
        // The filter that got smaller keeps its place.
        let at = places(&after).unwrap()[0].0;
        assert_eq!(after.u64(at + 0x28).unwrap(), sample().u64(at + 0x28).unwrap());
        assert_eq!(after.u32(at + 0x0C).unwrap(), checksum(&parse(&after).unwrap().filters[2].entries));
        let back = from_text(&before, &after).unwrap().unwrap();
        assert_eq!(text(&back), before);
    }

    #[test]
    fn a_filter_without_tracks_has_no_list() {
        let wanted = text(&sample()).replace("corebones\n  hash_00000006 hash_00000005 0.5\n", "corebones\n");
        let after = from_text(&wanted, &sample()).unwrap().unwrap();
        let at = places(&after).unwrap()[1].0;
        assert_eq!((after.u32(at + 0x0C).unwrap(), after.u64(at + 0x28).unwrap()), (0, 0));
    }

    #[test]
    fn what_a_dictionary_cannot_hold_is_refused() {
        let refused = |from: &str, to: &str| {
            from_text(&text(&sample()).replacen(from, to, 1), &sample()).err().unwrap().to_string()
        };
        assert!(refused("filter null\n", "").contains("none can be added, removed or moved"));
        assert!(refused("filter corebones\n", "").contains("not in a filter"));
        assert!(refused(" 0.5", "").contains("expected what is animated, a name and a weight"));
        assert!(refused("0.5", "half").contains("\"half\" is not a number"));
        assert!(refused("0.5", "0.5 mode 1").contains("mode 1 is that of a pattern"));
        assert!(refused("0.5", "0.5 mode 3").contains("the mode is 0, 1 or 2"));
        assert!(refused("hash_00000005", "\"A").contains("end quote"));
        assert!(refused("hash_00000005", "\"SKEL_Very_Long_*\"").contains("1 to 14 letters"));
        let cut = text(&sample());
        let cut = &cut[..cut.find("filter onlyroot").unwrap()];
        assert!(from_text(cut, &sample()).err().unwrap().to_string().contains("onlyroot_filter is missing"));
    }
}
