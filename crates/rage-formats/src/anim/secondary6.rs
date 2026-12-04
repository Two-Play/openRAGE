//! GTA VI secondary motion (cloth, hair and other parts that swing along):
//! the files themselves (`.#sm`) and the asset maps (`.#smam`) that say which
//! of them belong to an asset.
//!
//! Both use hash tables of one layout: groups (32 bits), entries (32 bits)
//! and a pointer to a row of groups, each 16 control bytes (`0x80` for a free
//! slot, otherwise the lowest 7 bits of the slot's key) and then 16 slots.
//!
//! # Asset maps
//!
//! The root holds five such tables, 16 bytes each from `0x10`.
//!
//! * The first table has the assets, in slots of 32 bytes: the hash of the
//!   asset (64 bits) and three pointers, the first two of them mostly null.
//!   * The third leads to the files: a count (32 bits) and, right behind it
//!     and so not aligned, the 64-bit name hashes of `.#sm` archive entries.
//!     The count is two counts in one, the lowest three bits and the rest;
//!     the files of the first come first. Those are files of kind 2, the
//!     others of another kind (see below).
//!   * The first leads to a list (count twice, pointer) of tags, 16 bytes
//!     each: a kind (32 bits) and a hash. Tags of kind 2 and 3 are keys of
//!     the fourth and fifth table.
//! * The other tables have slots of 24 bytes: a hash and a list (count
//!   twice, pointer) of the hashes of assets. Only the map of the characters
//!   fills them (all but the third, which is empty in every map).
//!
//! Found by looking at the files, all five of the game. Not known: what the
//! hashes are hashes of (a few assets have the hash of an archive entry),
//! what the kinds of tags and the tables stand for, where the tags of kind 0
//! lead (few are keys of the second table), and the block behind an asset's
//! second pointer.
//!
//! # Files
//!
//! The byte at `0x1A` of the root tells five kinds of files apart (1 to 5;
//! 4 is rare), each with a layout of its own; `0x1C` holds one of three
//! values (0 and two hashes). Only kind 5 is read:
//!
//! * `0x28` a list (count twice, pointer) of elements of 144 bytes;
//! * `0x38` a table with slots of 24 bytes: a hash (32 bits) and a list
//!   (count twice, pointer) of 16-bit numbers of elements. Where the table
//!   is not empty, every element is in exactly one of its lists.
//!
//! Not known: what the kinds are, what an element holds (floats that look
//! like a place, a size and limits) and what the hashes name; and all of
//! the kinds 1 to 4. Kind 3 has a block of packed data in the graphics
//! part, described as in a facial identity ([`crate::anim::fid6`]).

use rage_resource::{Resource, ResourceError};

use crate::clip::bad;

/// Most assets a map may list (the game's largest has 6,569).
const MAX_ASSETS: usize = 1 << 20;
/// Most entries of one list.
const MAX_LIST: usize = 1 << 16;
/// Slots of a group of a hash table, and its control bytes.
const GROUP: u64 = 16;
/// The control byte of a free slot.
const FREE: u8 = 0x80;

/// A tag of an asset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tag {
    pub kind: u32,
    pub hash: u64,
}

/// An asset and its secondary motion files.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Asset {
    pub hash: u64,
    /// Name hashes of `.#sm` archive entries: those of the first count.
    pub first: Vec<u64>,
    /// Those of the second count.
    pub second: Vec<u64>,
    pub tags: Vec<Tag>,
}

/// An entry of one of the other tables: a hash and the assets listed for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// Which table, counted from the second one (0 to 3).
    pub table: usize,
    pub hash: u64,
    /// Hashes of assets.
    pub assets: Vec<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AssetMap {
    /// In the order of the table.
    pub assets: Vec<Asset>,
    pub groups: Vec<Group>,
}

impl AssetMap {
    /// How many files the assets name, counting a file once per asset.
    pub fn file_count(&self) -> usize {
        self.assets.iter().map(|a| a.first.len() + a.second.len()).sum()
    }
}

/// The groups and the entries of the hash table whose header is at `at`.
fn table_header(res: &Resource, at: u64, max: usize) -> Result<(u64, usize), ResourceError> {
    let (groups, count) = (u64::from(res.u32(at)?), res.u32(at + 4)? as usize);
    if count > max || count as u64 > groups * GROUP {
        return Err(bad(format!("a hash table of {count} entries in {groups} groups")));
    }
    Ok((groups, count))
}

/// Adds the used slots of the group at `base` to `slots`.
fn group_slots(res: &Resource, base: u64, slot: u64, slots: &mut Vec<(u64, u8)>) -> Result<(), ResourceError> {
    for (i, control) in res.bytes(base, GROUP as usize)?.iter().enumerate() {
        match *control {
            FREE => {}
            c if c < FREE => slots.push((base + GROUP + i as u64 * slot, c)),
            c => return Err(bad(format!("a hash table slot marked {c:#x}"))),
        }
    }
    Ok(())
}

/// The addresses of the used slots of the hash table whose header (groups,
/// entries, pointer) is at `at`, with their control bytes. `slot` is the
/// size of a slot, `max` the most entries to accept.
pub(crate) fn table_slots(res: &Resource, at: u64, slot: u64, max: usize) -> Result<Vec<(u64, u8)>, ResourceError> {
    let (groups, count) = table_header(res, at, max)?;
    let mut slots = Vec::with_capacity(count);
    if groups == 0 {
        return Ok(slots);
    }
    let first = res.u64(at + 8)?;
    for group in 0..groups {
        group_slots(res, first + group * GROUP * (1 + slot), slot, &mut slots)?;
        if slots.len() > count {
            break;
        }
    }
    if slots.len() != count {
        return Err(bad(format!("a hash table of {count} entries has another number of used slots")));
    }
    Ok(slots)
}

/// A list (count twice, pointer) at `at`: its count and where it starts.
fn list(res: &Resource, at: u64) -> Result<(usize, u64), ResourceError> {
    let count = res.u32(at)? as usize;
    if count > MAX_LIST || res.u32(at + 4)? as usize != count {
        return Err(bad("an implausible list"));
    }
    Ok((count, if count == 0 { 0 } else { res.u64(at + 8)? }))
}

fn hashes(res: &Resource, at: u64, count: usize) -> Result<Vec<u64>, ResourceError> {
    Ok(res.bytes(at, count * 8)?.as_chunks::<8>().0.iter().map(|b| u64::from_le_bytes(*b)).collect())
}

/// The files of the asset `hash`, those of the first and of the second
/// count; none where `at` is null.
fn asset_files(res: &Resource, at: u64, hash: u64) -> Result<(Vec<u64>, Vec<u64>), ResourceError> {
    if at == 0 {
        return Ok((Vec::new(), Vec::new()));
    }
    let counts = res.u32(at)?;
    let (first, second) = ((counts & 7) as usize, (counts >> 3) as usize);
    if second > MAX_LIST {
        return Err(bad(format!("asset {hash:016x} with {second} files")));
    }
    Ok((hashes(res, at + 4, first)?, hashes(res, at + 4 + first as u64 * 8, second)?))
}

/// The tags of an asset; none where `at` is null.
fn asset_tags(res: &Resource, at: u64) -> Result<Vec<Tag>, ResourceError> {
    let mut tags = Vec::new();
    if at != 0 {
        let (count, at) = list(res, at)?;
        for i in 0..count as u64 {
            tags.push(Tag { kind: res.u32(at + i * 16)?, hash: res.u64(at + i * 16 + 8)? });
        }
    }
    Ok(tags)
}

fn read_asset(res: &Resource, slot: u64, control: u8) -> Result<Asset, ResourceError> {
    let hash = res.u64(slot)?;
    if (hash & 0x7F) as u8 != control {
        return Err(bad(format!("asset {hash:016x} in a slot of another hash")));
    }
    let (tags_at, files_at) = (res.u64(slot + 8)?, res.u64(slot + 0x18)?);
    let (first, second) = asset_files(res, files_at, hash)?;
    Ok(Asset { hash, first, second, tags: asset_tags(res, tags_at)? })
}

/// The entries of the four tables behind the one of the assets.
fn read_groups(res: &Resource, root: u64) -> Result<Vec<Group>, ResourceError> {
    let mut groups = Vec::new();
    for table in 0..4 {
        for (slot, _) in table_slots(res, root + 0x20 + table as u64 * 0x10, 24, MAX_ASSETS)? {
            let (count, at) = list(res, slot + 8)?;
            groups.push(Group { table, hash: res.u64(slot)?, assets: hashes(res, at, count)? });
        }
    }
    Ok(groups)
}

/// Parses a secondary motion asset map (`.#smam`).
pub fn parse_map(res: &Resource) -> Result<AssetMap, ResourceError> {
    let root = Resource::ROOT;
    if res.u64(root)? != 0 || res.u32(root + 0x10)? == 0 {
        return Err(bad("not a GTA VI secondary motion asset map"));
    }
    let assets = table_slots(res, root + 0x10, 32, MAX_ASSETS)?
        .into_iter()
        .map(|(slot, control)| read_asset(res, slot, control))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(AssetMap { assets, groups: read_groups(res, root)? })
}

/// The elements of a file that share a hash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElementSet {
    pub hash: u32,
    /// Numbers of elements, counted from 0.
    pub elements: Vec<u16>,
}

/// A secondary motion file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecondaryMotion {
    /// The byte at `0x1A`: 1 to 5.
    pub kind: u8,
    /// The value at `0x1C`.
    pub tag: u32,
    /// How many elements a file of kind 5 has; 0 for the other kinds.
    pub elements: usize,
    /// The sets of a file of kind 5, sorted by hash.
    pub sets: Vec<ElementSet>,
}

/// The kind of file whose elements are read.
const KIND_ELEMENTS: u8 = 5;
/// Size of an element.
const ELEMENT: usize = 0x90;

/// The kind and the tag of a secondary motion file.
fn motion_header(res: &Resource) -> Result<(u8, u32), ResourceError> {
    let root = Resource::ROOT;
    let (kind, tag) = (res.u8(root + 0x1A)?, res.u32(root + 0x1C)?);
    if res.u64(root)? != 0 || !(1..=5).contains(&kind) {
        return Err(bad("not a GTA VI secondary motion file"));
    }
    Ok((kind, tag))
}

/// How many elements the list at `at` has, all of them in the file.
fn element_count(res: &Resource, at: u64) -> Result<usize, ResourceError> {
    let (count, at) = list(res, at)?;
    if count != 0 {
        res.bytes(at, count * ELEMENT)?;
    }
    Ok(count)
}

/// The set in a slot of the table of a file of `count` elements.
fn read_set(res: &Resource, slot: u64, control: u8, count: usize) -> Result<ElementSet, ResourceError> {
    let hash = res.u32(slot)?;
    let (members, at) = list(res, slot + 8)?;
    let elements: Vec<u16> =
        res.bytes(at, members * 2)?.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
    if (hash & 0x7F) as u8 != control || elements.iter().any(|e| usize::from(*e) >= count) {
        return Err(bad(format!("set {hash:08x} of elements the file does not have")));
    }
    Ok(ElementSet { hash, elements })
}

/// Parses a secondary motion file (`.#sm`).
pub fn parse_motion(res: &Resource) -> Result<SecondaryMotion, ResourceError> {
    let root = Resource::ROOT;
    let (kind, tag) = motion_header(res)?;
    let mut motion = SecondaryMotion { kind, tag, elements: 0, sets: Vec::new() };
    if kind != KIND_ELEMENTS {
        return Ok(motion);
    }
    motion.elements = element_count(res, root + 0x28)?;
    for (slot, control) in table_slots(res, root + 0x38, 24, MAX_LIST)? {
        motion.sets.push(read_set(res, slot, control, motion.elements)?);
    }
    motion.sets.sort_by_key(|s| s.hash);
    Ok(motion)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: u64 = 0x5000_0000;

    fn put(d: &mut [u8], at: usize, bytes: &[u8]) {
        d[at..at + bytes.len()].copy_from_slice(bytes);
    }

    fn ptr(d: &mut [u8], at: usize, to: usize) {
        put(d, at, &(BASE + to as u64).to_le_bytes());
    }

    /// A map of two assets in one group: the first with three files (one of
    /// the first count) and a tag, the second with one file. The fourth
    /// table lists the first asset for the tag's hash.
    fn map() -> Resource {
        let mut d = vec![0u8; 0x800];
        put(&mut d, 0x10, &[1, 0, 0, 0, 2, 0, 0, 0]);
        ptr(&mut d, 0x18, 0x60);
        d[0x60..0x70].fill(FREE);
        (d[0x60], d[0x62]) = (0x11, 0x22);
        // The assets, in slots 0 and 2.
        put(&mut d, 0x70, &0xAA11u64.to_le_bytes());
        ptr(&mut d, 0x78, 0x400);
        ptr(&mut d, 0x88, 0x300);
        put(&mut d, 0xB0, &0xBB22u64.to_le_bytes());
        ptr(&mut d, 0xC8, 0x340);
        // Their files.
        put(&mut d, 0x300, &(1u32 | 2 << 3).to_le_bytes());
        for (i, hash) in [7u64, 8, 9].iter().enumerate() {
            put(&mut d, 0x304 + i * 8, &hash.to_le_bytes());
        }
        put(&mut d, 0x340, &(1u32 << 3).to_le_bytes());
        put(&mut d, 0x344, &5u64.to_le_bytes());
        // The tag of the first asset.
        put(&mut d, 0x400, &[1, 0, 0, 0, 1, 0, 0, 0]);
        ptr(&mut d, 0x408, 0x420);
        d[0x420] = 2;
        put(&mut d, 0x428, &0xCC33u64.to_le_bytes());
        // The fourth table.
        put(&mut d, 0x40, &[1, 0, 0, 0, 1, 0, 0, 0]);
        ptr(&mut d, 0x48, 0x500);
        d[0x500..0x510].fill(FREE);
        d[0x501] = 0x33;
        put(&mut d, 0x510 + 24, &0xCC33u64.to_le_bytes());
        put(&mut d, 0x510 + 32, &[1, 0, 0, 0, 1, 0, 0, 0]);
        ptr(&mut d, 0x510 + 40, 0x700);
        put(&mut d, 0x700, &0xAA11u64.to_le_bytes());
        Resource { version: 0, system: d, graphics: Vec::new() }
    }

    #[test]
    fn assets_come_with_their_files_tags_and_groups() {
        let map = parse_map(&map()).unwrap();
        assert_eq!(
            map.assets,
            [
                Asset { hash: 0xAA11, first: vec![7], second: vec![8, 9], tags: vec![Tag { kind: 2, hash: 0xCC33 }] },
                Asset { hash: 0xBB22, second: vec![5], ..Asset::default() },
            ]
        );
        assert_eq!(map.groups, [Group { table: 2, hash: 0xCC33, assets: vec![0xAA11] }]);
        assert_eq!(map.file_count(), 4);
    }

    #[test]
    fn damaged_maps_are_refused() {
        let message = |change: &dyn Fn(&mut Vec<u8>)| {
            let mut res = map();
            change(&mut res.system);
            parse_map(&res).unwrap_err().to_string()
        };
        let format = |text: &str| bad(text).to_string();
        assert_eq!(message(&|d| d[0x10] = 0), format("not a GTA VI secondary motion asset map"));
        assert_eq!(message(&|d| d[0x14] = 3), format("a hash table of 3 entries has another number of used slots"));
        assert_eq!(message(&|d| d[0x14] = 17), format("a hash table of 17 entries in 1 groups"));
        assert_eq!(message(&|d| d[0x61] = 0xFE), format("a hash table slot marked 0xfe"));
        assert_eq!(message(&|d| d[0x60] = 0x12), format("asset 000000000000aa11 in a slot of another hash"));
        assert_eq!(message(&|d| d[0x404] = 2), format("an implausible list"));
        assert_eq!(message(&|d| d[0x302] = 0xFF), format("asset 000000000000aa11 with 2088962 files"));
        // A pointer out of the file is an error of the resource itself.
        assert!(message(&|d| d[0x4B] = 0x70).contains("outside the resource"));
    }

    /// A file of kind 5 with three elements in two sets.
    fn motion() -> Resource {
        let mut d = vec![0u8; 0x400];
        (d[0x19], d[0x1A]) = (0xFF, 5);
        put(&mut d, 0x1C, &0x7D8F_3DB3u32.to_le_bytes());
        put(&mut d, 0x28, &[3, 0, 0, 0, 3, 0, 0, 0]);
        ptr(&mut d, 0x30, 0x50);
        put(&mut d, 0x38, &[1, 0, 0, 0, 2, 0, 0, 0]);
        ptr(&mut d, 0x40, 0x200);
        d[0x200..0x210].fill(FREE);
        for (slot, hash, members) in [(4usize, 0x0000_0125u32, &[0u16, 2][..]), (9, 0x0000_0011, &[1])] {
            let (at, to) = (0x210 + slot * 24, 0x3C0 + slot * 4);
            d[0x200 + slot] = (hash & 0x7F) as u8;
            put(&mut d, at, &hash.to_le_bytes());
            put(&mut d, at + 8, &[members.len() as u8, 0, 0, 0, members.len() as u8, 0, 0, 0]);
            ptr(&mut d, at + 16, to);
            for (i, member) in members.iter().enumerate() {
                put(&mut d, to + i * 2, &member.to_le_bytes());
            }
        }
        Resource { version: 0, system: d, graphics: Vec::new() }
    }

    #[test]
    fn a_file_of_kind_5_gives_its_elements_and_sets() {
        let file = parse_motion(&motion()).unwrap();
        assert_eq!((file.kind, file.tag, file.elements), (5, 0x7D8F_3DB3, 3));
        assert_eq!(
            file.sets,
            [ElementSet { hash: 0x11, elements: vec![1] }, ElementSet { hash: 0x125, elements: vec![0, 2] }]
        );
    }

    #[test]
    fn the_other_kinds_give_their_kind_only() {
        let mut res = motion();
        res.system[0x1A] = 3;
        // What kind 5 has at these places is something else here.
        res.system[0x28..0x48].fill(0xEE);
        let file = parse_motion(&res).unwrap();
        assert_eq!((file.kind, file.tag, file.elements, file.sets.len()), (3, 0x7D8F_3DB3, 0, 0));
    }

    #[test]
    fn damaged_files_are_refused() {
        let message = |change: &dyn Fn(&mut Vec<u8>)| {
            let mut res = motion();
            change(&mut res.system);
            parse_motion(&res).unwrap_err().to_string()
        };
        let format = |text: &str| bad(text).to_string();
        assert_eq!(message(&|d| d[0x1A] = 6), format("not a GTA VI secondary motion file"));
        assert_eq!(message(&|d| d[0] = 1), format("not a GTA VI secondary motion file"));
        assert_eq!(message(&|d| d[0x3D0] = 3), format("set 00000125 of elements the file does not have"));
        assert_eq!(message(&|d| d[0x204] = 0x26), format("set 00000125 of elements the file does not have"));
        assert_eq!(message(&|d| d[0x2C] = 4), format("an implausible list"));
        assert!(message(&|d| d[0x28..0x30].fill(0x10)).contains("implausible list"));
        assert!(message(&|d| (d[0x28], d[0x2C]) = (9, 9)).contains("outside the resource"));
    }
}
