//! GTA VI compute schemes (`.#cps`, `compute_graphs/compute_schemes.rpf`):
//! which tracks of a skeleton or a face go into which values of a compute
//! graph ([`crate::anim::compute_graph6`]).
//!
//! The root is `0x1C0` bytes: zero in its first eight, at `0x10` the hash of
//! the scheme's name (twice), then two halves of `0xD0` bytes, at `0x18` and
//! at `0xE8`. A list is a 32-bit count (twice) and a pointer. A half has:
//!
//! * at 0 the facial tracks: pairs of hashes (the track's name, its kind:
//!   `facialTranslation` or `facialRotation`), the numbers of their values
//!   (16 bits each) and how many values each track has (a byte, 1 to 3);
//!   at `0x30` four counts: of the tracks with 0, 1, 2 and 3 values;
//! * at `0x40` the bone tracks: pairs of hashes (the bone, the kind:
//!   `boneTranslation`, `boneRotation`, `boneScale`), the numbers of their
//!   values, where each track's numbers start (16 bits), and a byte each
//!   whose lowest three bits say which of x, y and z the track has;
//! * at `0x80` tracks of another kind (`0x833288FB`): pairs of hashes, the
//!   number of one value each (16 bits) and a byte each (5 in all files).
//!
//! In a half, every value has one number: they count up from 0 (in the two
//! files with the lists at `0xB0`, one number of a half is left out).
//!
//! Found by looking at the files (all 98). Not known: what the two halves
//! are to each other (what goes in and what comes out is a guess not made
//! here), the bit `0x80` of the bone tracks' bytes, the kind `0x833288FB`
//! and its bytes, and two lists of one entry at `0xB0` of two files.

use rage_resource::{Resource, ResourceError};

const HALVES: [u64; 2] = [0x18, 0xE8];
const FACIAL: u64 = 0;
const FACIAL_COUNTS: u64 = 0x30;
const BONES: u64 = 0x40;
const OTHER: u64 = 0x80;
/// Most tracks or values a list may have: the numbers have 16 bits.
const MAX_ENTRIES: usize = 1 << 16;

const BONE_TRANSLATION: u32 = 0xF791_A95F;
const BONE_ROTATION: u32 = 0x98E1_750C;
const BONE_SCALE: u32 = 0x7AAA_9F60;
const FACIAL_TRANSLATION: u32 = 0x364D_3BDB;
const FACIAL_ROTATION: u32 = 0xAC5B_95D8;

fn bad(msg: impl Into<String>) -> ResourceError {
    ResourceError::Format(msg.into())
}

/// What a track animates, by the hash of its kind's name (`None` when the name is not known).
pub fn kind_name(hash: u32) -> Option<&'static str> {
    Some(match hash {
        BONE_TRANSLATION => "boneTranslation",
        BONE_ROTATION => "boneRotation",
        BONE_SCALE => "boneScale",
        FACIAL_TRANSLATION => "facialTranslation",
        FACIAL_ROTATION => "facialRotation",
        _ => return None,
    })
}

/// A track and the values of the graph it stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    /// The hash of the name of the bone or of the facial control.
    pub name: u32,
    /// The hash of the name of the kind, see [`kind_name`].
    pub kind: u32,
    /// The byte the track has in its list. Bone tracks: the lowest three bits
    /// say which of x, y and z have a value. Facial tracks: how many values.
    pub flags: u8,
    /// The numbers of the track's values in its half.
    pub values: Vec<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Half {
    pub facial: Vec<Track>,
    pub bones: Vec<Track>,
    /// Tracks of the third list, of a kind that is not known.
    pub other: Vec<Track>,
}

impl Half {
    /// How many values the tracks of this half have.
    pub fn values(&self) -> usize {
        [&self.facial, &self.bones, &self.other].into_iter().flatten().map(|t| t.values.len()).sum()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ComputeScheme {
    /// The hash of the scheme's name (the file's name without `.#cps`).
    pub name_hash: u32,
    pub halves: [Half; 2],
}

/// A list: where it starts and how many entries it has.
fn list(res: &Resource, at: u64) -> Result<(u64, usize), ResourceError> {
    let (count, capacity) = (res.u32(at)? as usize, res.u32(at + 4)? as usize);
    if count != capacity || count > MAX_ENTRIES {
        return Err(bad("a compute scheme with an impossible list"));
    }
    Ok((if count == 0 { 0 } else { res.u64(at + 8)? }, count))
}

fn numbers(res: &Resource, at: u64, count: usize) -> Result<Vec<u16>, ResourceError> {
    if count == 0 {
        return Ok(Vec::new());
    }
    Ok(res.bytes(at, count * 2)?.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect())
}

/// The pairs of hashes and the bytes of `count` tracks.
fn tracks(res: &Resource, pairs: u64, bytes: u64, count: usize) -> Result<Vec<Track>, ResourceError> {
    if count == 0 {
        return Ok(Vec::new());
    }
    let (pairs, bytes) = (res.bytes(pairs, count * 8)?, res.bytes(bytes, count)?);
    let hash = |c: &[u8; 8], at: usize| u32::from_le_bytes([c[at], c[at + 1], c[at + 2], c[at + 3]]);
    let track =
        |(c, flags): (&[u8; 8], &u8)| Track { name: hash(c, 0), kind: hash(c, 4), flags: *flags, values: vec![] };
    Ok(pairs.as_chunks::<8>().0.iter().zip(bytes).map(track).collect())
}

/// Gives each track its next `size(track)` numbers of `values`, which must all be used.
fn share(tracks: &mut [Track], values: &[u16], size: impl Fn(&Track) -> usize) -> Result<(), ResourceError> {
    let mut at = 0;
    for track in tracks {
        let end = at + size(track);
        track.values = values.get(at..end).ok_or_else(|| bad("a track with more values than its list"))?.to_vec();
        at = end;
    }
    if at != values.len() {
        return Err(bad("a list of values that its tracks do not use up"));
    }
    Ok(())
}

/// The `N` lists that follow each other from `at`.
fn lists<const N: usize>(res: &Resource, at: u64) -> Result<[(u64, usize); N], ResourceError> {
    let mut lists = [(0, 0); N];
    for (i, entry) in lists.iter_mut().enumerate() {
        *entry = list(res, at + i as u64 * 16)?;
    }
    Ok(lists)
}

/// Checks the four counts of the facial tracks at `at`: of those with 0, 1, 2 and 3 values.
fn check_facial_counts(res: &Resource, at: u64, tracks: &[Track]) -> Result<(), ResourceError> {
    let mut by_size = [0u32; 4];
    for track in tracks {
        *by_size.get_mut(usize::from(track.flags)).ok_or_else(|| bad("a facial track of an impossible size"))? += 1;
    }
    for (i, n) in by_size.into_iter().enumerate() {
        if res.u32(at + FACIAL_COUNTS + i as u64 * 4)? != n {
            return Err(bad("facial tracks that are not counted right"));
        }
    }
    Ok(())
}

fn facial(res: &Resource, at: u64) -> Result<Vec<Track>, ResourceError> {
    let [(pairs, count), (values, value_count), (sizes, size_count)] = lists(res, at)?;
    if size_count != count {
        return Err(bad("facial tracks without their sizes"));
    }
    let mut tracks = tracks(res, pairs, sizes, count)?;
    share(&mut tracks, &numbers(res, values, value_count)?, |t| usize::from(t.flags))?;
    check_facial_counts(res, at, &tracks)?;
    Ok(tracks)
}

/// Checks that each bone track's numbers start where the list at `starts` says.
fn check_bone_starts(res: &Resource, starts: u64, tracks: &[Track]) -> Result<(), ResourceError> {
    let mut start = 0;
    for (track, stored) in tracks.iter().zip(numbers(res, starts, tracks.len())?) {
        if usize::from(stored) != start {
            return Err(bad("a bone track that starts elsewhere than its list says"));
        }
        start += track.values.len();
    }
    Ok(())
}

fn bones(res: &Resource, at: u64) -> Result<Vec<Track>, ResourceError> {
    let [(pairs, count), (values, value_count), (starts, start_count), (flags, flag_count)] = lists(res, at)?;
    if start_count != count || flag_count != count {
        return Err(bad("bone tracks without their values"));
    }
    let mut tracks = tracks(res, pairs, flags, count)?;
    share(&mut tracks, &numbers(res, values, value_count)?, |t| (t.flags & 7).count_ones() as usize)?;
    check_bone_starts(res, starts, &tracks)?;
    Ok(tracks)
}

fn other(res: &Resource, at: u64) -> Result<Vec<Track>, ResourceError> {
    let ((pairs, count), (values, value_count), (bytes, byte_count)) =
        (list(res, at)?, list(res, at + 16)?, list(res, at + 32)?);
    if value_count != count || byte_count != count {
        return Err(bad("tracks without their values"));
    }
    let mut tracks = tracks(res, pairs, bytes, count)?;
    share(&mut tracks, &numbers(res, values, count)?, |_| 1)?;
    Ok(tracks)
}

fn half(res: &Resource, at: u64) -> Result<Half, ResourceError> {
    Ok(Half { facial: facial(res, at + FACIAL)?, bones: bones(res, at + BONES)?, other: other(res, at + OTHER)? })
}

/// Reads a compute scheme.
pub fn parse(res: &Resource) -> Result<ComputeScheme, ResourceError> {
    let root = Resource::ROOT;
    let name_hash = res.u32(root + 0x10)?;
    if res.u64(root)? != 0 || res.u32(root + 0x14)? != name_hash || res.system.len() < 0x1C0 {
        return Err(bad("not a GTA VI compute scheme"));
    }
    Ok(ComputeScheme { name_hash, halves: [half(res, root + HALVES[0])?, half(res, root + HALVES[1])?] })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: u64 = 0x5000_0000;

    fn put(d: &mut [u8], at: usize, bytes: &[u8]) {
        d[at..at + bytes.len()].copy_from_slice(bytes);
    }

    fn put_list(d: &mut [u8], at: usize, count: u32, to: usize) {
        put(d, at, &count.to_le_bytes());
        put(d, at + 4, &count.to_le_bytes());
        put(d, at + 8, &(BASE + to as u64).to_le_bytes());
    }

    fn put_pairs(d: &mut [u8], at: usize, pairs: &[(u32, u32)]) {
        for (i, (name, kind)) in pairs.iter().enumerate() {
            put(d, at + i * 8, &name.to_le_bytes());
            put(d, at + i * 8 + 4, &kind.to_le_bytes());
        }
    }

    fn put_numbers(d: &mut [u8], at: usize, numbers: &[u16]) {
        for (i, n) in numbers.iter().enumerate() {
            put(d, at + i * 2, &n.to_le_bytes());
        }
    }

    /// Two facial tracks in the first half; two bone tracks and one of the third kind in the second.
    fn scheme() -> Resource {
        let mut d = vec![0u8; 0x400];
        put(&mut d, 0x10, &[7, 0, 0, 0, 7, 0, 0, 0]);
        put_list(&mut d, 0x18, 2, 0x200);
        put_list(&mut d, 0x28, 3, 0x220);
        put_list(&mut d, 0x38, 2, 0x230);
        put(&mut d, 0x18 + 0x30 + 4, &1u32.to_le_bytes());
        put(&mut d, 0x18 + 0x30 + 8, &1u32.to_le_bytes());
        put_pairs(&mut d, 0x200, &[(0xA, FACIAL_TRANSLATION), (0xB, FACIAL_TRANSLATION)]);
        put_numbers(&mut d, 0x220, &[0, 1, 2]);
        put(&mut d, 0x230, &[1, 2]);

        let bones = 0xE8 + 0x40;
        put_list(&mut d, bones, 2, 0x240);
        put_list(&mut d, bones + 16, 4, 0x260);
        put_list(&mut d, bones + 32, 2, 0x270);
        put_list(&mut d, bones + 48, 2, 0x280);
        put_pairs(&mut d, 0x240, &[(0xC, BONE_TRANSLATION), (0xC, BONE_ROTATION)]);
        put_numbers(&mut d, 0x260, &[1, 2, 3, 4]);
        put_numbers(&mut d, 0x270, &[0, 3]);
        put(&mut d, 0x280, &[0x87, 0x82]);

        let other = 0xE8 + 0x80;
        put_list(&mut d, other, 1, 0x290);
        put_list(&mut d, other + 16, 1, 0x2A0);
        put_list(&mut d, other + 32, 1, 0x2B0);
        put_pairs(&mut d, 0x290, &[(0xD, 0x8332_88FB)]);
        put_numbers(&mut d, 0x2A0, &[0]);
        d[0x2B0] = 5;
        Resource { version: 0, system: d, graphics: Vec::new() }
    }

    fn track(name: u32, kind: u32, flags: u8, values: &[u16]) -> Track {
        Track { name, kind, flags, values: values.to_vec() }
    }

    #[test]
    fn tracks_are_listed_with_the_numbers_of_their_values() {
        let scheme = parse(&scheme()).unwrap();
        assert_eq!(scheme.name_hash, 7);
        let [first, second] = &scheme.halves;
        assert_eq!(first.facial, [track(0xA, FACIAL_TRANSLATION, 1, &[0]), track(0xB, FACIAL_TRANSLATION, 2, &[1, 2])]);
        assert_eq!((first.bones.len(), first.other.len(), first.values()), (0, 0, 3));
        assert_eq!(
            second.bones,
            [track(0xC, BONE_TRANSLATION, 0x87, &[1, 2, 3]), track(0xC, BONE_ROTATION, 0x82, &[4])]
        );
        assert_eq!(second.other, [track(0xD, 0x8332_88FB, 5, &[0])]);
        assert_eq!((second.facial.len(), second.values()), (0, 5));
    }

    #[test]
    fn kinds_have_names() {
        assert_eq!(kind_name(rage_core::hash::joaat("facialTranslation")), Some("facialTranslation"));
        assert_eq!(kind_name(rage_core::hash::joaat("facialRotation")), Some("facialRotation"));
        assert_eq!(kind_name(rage_core::hash::joaat("boneScale")), Some("boneScale"));
        assert_eq!(kind_name(0x8332_88FB), None);
    }

    #[test]
    fn damaged_schemes_are_refused() {
        let message = |res: &Resource| parse(res).unwrap_err().to_string();
        let change = |at: usize, to: u8| {
            let mut res = scheme();
            res.system[at] = to;
            res
        };
        assert_eq!(message(&change(0x14, 8)), "not a GTA VI compute scheme");
        assert_eq!(message(&change(0x1C, 3)), "a compute scheme with an impossible list");
        assert_eq!(message(&change(0x231, 3)), "a track with more values than its list");
        assert_eq!(message(&change(0x231, 1)), "a list of values that its tracks do not use up");
        assert_eq!(message(&change(0x18 + 0x30 + 4, 2)), "facial tracks that are not counted right");
        assert_eq!(message(&change(0x230, 9)), "a track with more values than its list");
        assert_eq!(message(&change(0x272, 2)), "a bone track that starts elsewhere than its list says");
        assert_eq!(message(&change(0x281, 0x83)), "a track with more values than its list");
        let mut sizes = scheme();
        put_list(&mut sizes.system, 0x38, 1, 0x230);
        assert_eq!(message(&sizes), "facial tracks without their sizes");
        let mut flags = scheme();
        put_list(&mut flags.system, 0xE8 + 0x40 + 48, 1, 0x280);
        assert_eq!(message(&flags), "bone tracks without their values");
        let mut values = scheme();
        put_list(&mut values.system, 0xE8 + 0x80 + 16, 2, 0x2A0);
        assert_eq!(message(&values), "tracks without their values");
        let mut outside = scheme();
        put_list(&mut outside.system, 0x18, 2, 0x3FC);
        assert!(parse(&outside).is_err());
        let mut short = scheme();
        short.system.truncate(0x1B0);
        assert!(parse(&short).is_err());
    }
}
