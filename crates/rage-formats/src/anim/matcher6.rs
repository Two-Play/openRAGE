//! GTA VI motion matcher dictionaries (`.#mmd`): the tables a character's
//! pose is looked up in (`pack:/male.motionmatcher`, …).
//!
//! The header of a clip dictionary ([`crate::clip6`]): name `0x38`, hash
//! buckets `0x48` (count `0x50`), the number of objects at `0x58` and the
//! hash of the name at `0x68`. The objects are matchers, by the hash of
//! their name:
//!
//! * text, 16 bytes: a pointer with the length at 8 and the length with its
//!   NUL at 10, or up to 14 bytes in place with `0x80` + length in the last;
//! * matcher: the dictionary at `0x18`, its table at `0x20`, its path at
//!   `0x38` (a text), the hash of its name at `0x188` and of the
//!   dictionary's name at `0x18C`;
//! * table: the skeleton at `0x28`, the features at `0x40` (count `0x38`,
//!   pointers), the number of rows at `0x90`;
//! * feature: where it starts in a row at `0x08`, how many numbers it takes
//!   at `0x0C`, a class at `0x0E`, the hash of a name at `0x18` and a kind
//!   at `0x1C`. The features follow each other without a gap;
//! * skeleton: bones at `0x28` (`0x50` bytes each: the hash of the name at
//!   `0x1C`, the name at `0x30`, a pointer), parents at `0x40` (16 bits
//!   each, `0xFFFF` for the root), the number of bones at `0x6C` and twice
//!   that at `0x1C`. A parent comes before its children. It is the part of
//!   the character's skeleton the matcher looks at, not all of it.
//!
//! Found by looking at the files. What holds for every file read: a
//! matcher's hash is that of its name, a bone's that of its name, and a
//! feature of the class 1 names a bone of the skeleton (the 31 of the class
//! 5, of 1873, name none).
//!
//! Not known: what the kinds of features mean (of the class 1: 1 takes 3
//! numbers, 3 takes 6, 9 takes 9, 11 takes 12), what a feature of the class
//! 5 is about, the rows themselves (16-bit floats at `0xF0` of the table,
//! each row filled up to 32 bytes, in 149 of the 180 matchers; the others
//! lay out the end of their table in another way), the lists of the matcher
//! from `0x48` on (one of 24 bytes an entry starts with a time in seconds)
//! and the rest of the bones. So a matcher is described, not run.

use rage_resource::{Resource, ResourceError};

use crate::clip::{bad, map_objects};

/// Most matchers a dictionary, and features and bones a matcher may list.
const MAX_ITEMS: usize = 1 << 12;
const BONE_SIZE: u64 = 0x50;
const NO_PARENT: u16 = 0xFFFF;
/// Longest text in place.
const TEXT_IN_PLACE: usize = 14;

/// A bone of a matcher's skeleton.
#[derive(Debug, Clone, PartialEq)]
pub struct MatcherBone {
    pub name: String,
    /// The hash of the name.
    pub hash: u32,
    /// The index of the parent, `None` for the root.
    pub parent: Option<u16>,
}

/// A group of numbers in every row of a matcher's table.
#[derive(Debug, Clone, PartialEq)]
pub struct MatcherFeature {
    /// 1 when it is about a bone, 5 when not.
    pub class: u16,
    /// The hash of the name of the bone it is about (of the class 1).
    pub bone: u32,
    /// The bone in [`Matcher::bones`], when the skeleton has it.
    pub bone_index: Option<usize>,
    /// Where it starts in a row.
    pub offset: u32,
    /// How many numbers it takes.
    pub width: u16,
    /// Not known: 1, 3, 9 and 11 are seen for bones.
    pub kind: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Matcher {
    /// The path without the mount and `.motionmatcher`.
    pub name: String,
    /// The hash of the name, as the dictionary's map has it.
    pub hash: u32,
    /// Rows of the table.
    pub rows: usize,
    /// Numbers in a row: the widths of all features.
    pub row_width: usize,
    pub features: Vec<MatcherFeature>,
    pub bones: Vec<MatcherBone>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct MatcherDictionary {
    pub name: String,
    /// Sorted by name.
    pub matchers: Vec<Matcher>,
}

/// A text of 16 bytes: by pointer, or in place.
pub(crate) fn text(res: &Resource, at: u64) -> Result<String, ResourceError> {
    let raw = res.bytes(at, 16)?;
    if raw[15] & 0x80 == 0 {
        return res.string(res.u64(at)?);
    }
    let len = usize::from(raw[15] & 0x7F);
    if len > TEXT_IN_PLACE {
        return Err(bad("a text longer than its place"));
    }
    Ok(String::from_utf8_lossy(&raw[..len]).into_owned())
}

fn count(res: &Resource, at: u64, what: &str) -> Result<usize, ResourceError> {
    let count = res.u32(at)? as usize;
    if count > MAX_ITEMS { Err(bad(format!("too many {what}"))) } else { Ok(count) }
}

/// The number of bones of a skeleton, checked against twice that.
fn bone_count(res: &Resource, skeleton: u64) -> Result<usize, ResourceError> {
    let count = usize::from(res.u16(skeleton + 0x6C)?);
    if count > MAX_ITEMS || res.u32(skeleton + 0x1C)? as usize != count * 2 {
        return Err(bad("an implausible skeleton"));
    }
    Ok(count)
}

/// The bone `i` at `bone`, with its parent from the list at `parents`.
fn read_bone(res: &Resource, bone: u64, parents: u64, i: u64) -> Result<MatcherBone, ResourceError> {
    let name = res.string(res.u64(bone + 0x30)?)?;
    let parent = res.u16(parents + i * 2)?;
    if parent != NO_PARENT && u64::from(parent) >= i {
        return Err(bad(format!("{name}: a bone before its parent")));
    }
    Ok(MatcherBone { name, hash: res.u32(bone + 0x1C)?, parent: (parent != NO_PARENT).then_some(parent) })
}

fn read_bones(res: &Resource, skeleton: u64) -> Result<Vec<MatcherBone>, ResourceError> {
    let count = bone_count(res, skeleton)?;
    let (bones, parents) = (res.u64(skeleton + 0x28)?, res.u64(skeleton + 0x40)?);
    let mut out = Vec::with_capacity(count);
    for i in 0..count as u64 {
        out.push(read_bone(res, bones + i * BONE_SIZE, parents, i)?);
    }
    Ok(out)
}

/// The feature at `at`, which has to start at `expected` in a row.
fn read_feature(
    res: &Resource,
    at: u64,
    expected: u32,
    bones: &[MatcherBone],
) -> Result<MatcherFeature, ResourceError> {
    let (offset, width) = (res.u32(at + 0x08)?, res.u16(at + 0x0C)?);
    if offset != expected {
        return Err(bad("features that do not follow each other"));
    }
    let bone = res.u32(at + 0x18)?;
    let bone_index = bones.iter().position(|b| b.hash == bone);
    let (class, kind) = (res.u16(at + 0x0E)?, res.u32(at + 0x1C)?);
    Ok(MatcherFeature { class, bone, bone_index, offset, width, kind })
}

fn read_features(res: &Resource, table: u64, bones: &[MatcherBone]) -> Result<Vec<MatcherFeature>, ResourceError> {
    let count = count(res, table + 0x38, "features")?;
    let list = res.u64(table + 0x40)?;
    let mut out = Vec::with_capacity(count);
    let mut next = 0u32;
    for i in 0..count as u64 {
        let feature = read_feature(res, res.u64(list + i * 8)?, next, bones)?;
        next = feature.offset + u32::from(feature.width);
        out.push(feature);
    }
    Ok(out)
}

fn read_matcher(res: &Resource, at: u64) -> Result<Matcher, ResourceError> {
    let path = text(res, at + 0x38)?;
    let name = path.rsplit_once('/').map_or(path.as_str(), |(_, name)| name);
    let Some(name) = name.strip_suffix(".motionmatcher").filter(|n| !n.is_empty()) else {
        return Err(bad(format!("a matcher without a name ({path:?})")));
    };
    let table = res.u64(at + 0x20)?;
    let bones = read_bones(res, res.u64(table + 0x28)?)?;
    let features = read_features(res, table, &bones)?;
    let row_width = features.iter().map(|f| usize::from(f.width)).sum();
    let rows = res.u32(table + 0x90)? as usize;
    Ok(Matcher { name: name.to_owned(), hash: res.u32(at + 0x188)?, rows, row_width, features, bones })
}

/// Parses a motion matcher dictionary.
pub fn parse(res: &Resource) -> Result<MatcherDictionary, ResourceError> {
    let root = Resource::ROOT;
    let name = text(res, root + 0x38)?;
    if res.u64(root)? != 0 || name.is_empty() {
        return Err(bad("not a GTA VI motion matcher dictionary"));
    }
    let objects = map_objects(res, res.u64(root + 0x48)?, u64::from(res.u16(root + 0x50)?))?;
    if objects.len() > MAX_ITEMS {
        return Err(bad("too many matchers"));
    }
    let mut matchers = objects.into_iter().map(|at| read_matcher(res, at)).collect::<Result<Vec<_>, _>>()?;
    matchers.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(MatcherDictionary { name, matchers })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: u64 = 0x5000_0000;
    const MATCHER: usize = 0x400;
    const TABLE: usize = 0x600;
    const SKELETON: usize = 0x700;
    const BONES: usize = 0x800;
    const PARENTS: usize = 0x780;
    const FEATURES: usize = 0xA00;

    fn ptr(d: &mut [u8], at: usize, to: usize) {
        d[at..at + 8].copy_from_slice(&(BASE + to as u64).to_le_bytes());
    }

    fn put(d: &mut [u8], at: usize, bytes: &[u8]) {
        d[at..at + bytes.len()].copy_from_slice(bytes);
    }

    /// A dictionary named in place, with one matcher of the bones (name,
    /// hash, parent) and features (bone hash, width, kind) given. A feature
    /// of the kind 0 is of the class 5.
    fn dictionary(path: &str, bones: &[(&str, u32, u16)], features: &[(u32, u16, u32)]) -> Resource {
        let mut d = vec![0u8; 0x1000];
        put(&mut d, 0x38, b"loco@male");
        d[0x47] = 0x80 | 9;
        ptr(&mut d, 0x48, 0x140);
        d[0x50] = 1;
        ptr(&mut d, 0x140, 0x200);
        ptr(&mut d, 0x208, MATCHER);

        ptr(&mut d, MATCHER + 0x20, TABLE);
        ptr(&mut d, MATCHER + 0x38, 0x300);
        put(&mut d, 0x300, path.as_bytes());
        put(&mut d, MATCHER + 0x188, &0xABCD_u32.to_le_bytes());

        ptr(&mut d, TABLE + 0x28, SKELETON);
        d[TABLE + 0x38] = features.len() as u8;
        ptr(&mut d, TABLE + 0x40, FEATURES);
        d[TABLE + 0x90] = 24;
        let mut offset = 0u32;
        for (i, (bone, width, kind)) in features.iter().enumerate() {
            let at = FEATURES + 0x80 + i * 0x30;
            ptr(&mut d, FEATURES + i * 8, at);
            put(&mut d, at + 0x08, &offset.to_le_bytes());
            put(&mut d, at + 0x0C, &width.to_le_bytes());
            d[at + 0x0E] = if *kind == 0 { 5 } else { 1 };
            put(&mut d, at + 0x18, &bone.to_le_bytes());
            put(&mut d, at + 0x1C, &kind.to_le_bytes());
            offset += u32::from(*width);
        }

        d[SKELETON + 0x1C] = bones.len() as u8 * 2;
        d[SKELETON + 0x6C] = bones.len() as u8;
        ptr(&mut d, SKELETON + 0x28, BONES);
        ptr(&mut d, SKELETON + 0x40, PARENTS);
        for (i, (name, hash, parent)) in bones.iter().enumerate() {
            let (at, text) = (BONES + i * 0x50, 0xE00 + i * 0x20);
            put(&mut d, at + 0x1C, &hash.to_le_bytes());
            ptr(&mut d, at + 0x30, text);
            put(&mut d, text, name.as_bytes());
            put(&mut d, PARENTS + i * 2, &parent.to_le_bytes());
        }
        Resource { version: 0, system: d, graphics: Vec::new() }
    }

    fn sample() -> Resource {
        dictionary(
            "pack:/male_prone.motionmatcher",
            &[("SKEL_ROOT", 1, NO_PARENT), ("SKEL_Pelvis", 2, 0), ("SKEL_Spine0", 3, 1)],
            &[(2, 6, 3), (3, 12, 11), (9, 3, 0)],
        )
    }

    #[test]
    fn a_matcher_lists_its_bones_and_features() {
        let dict = parse(&sample()).unwrap();
        assert_eq!(dict.name, "loco@male");
        let [matcher] = &dict.matchers[..] else { panic!("one matcher") };
        assert_eq!((matcher.name.as_str(), matcher.hash), ("male_prone", 0xABCD));
        assert_eq!((matcher.rows, matcher.row_width), (24, 21));
        let bone = |name: &str, hash, parent| MatcherBone { name: name.into(), hash, parent };
        assert_eq!(
            matcher.bones,
            [bone("SKEL_ROOT", 1, None), bone("SKEL_Pelvis", 2, Some(0)), bone("SKEL_Spine0", 3, Some(1))]
        );
        assert_eq!(
            matcher.features,
            [
                MatcherFeature { class: 1, bone: 2, bone_index: Some(1), offset: 0, width: 6, kind: 3 },
                MatcherFeature { class: 1, bone: 3, bone_index: Some(2), offset: 6, width: 12, kind: 11 },
                MatcherFeature { class: 5, bone: 9, bone_index: None, offset: 18, width: 3, kind: 0 },
            ]
        );
    }

    #[test]
    fn a_text_is_read_by_pointer_or_in_place() {
        let mut res = sample();
        assert_eq!(text(&res, BASE + 0x38).unwrap(), "loco@male");
        assert_eq!(text(&res, BASE + MATCHER as u64 + 0x38).unwrap(), "pack:/male_prone.motionmatcher");
        res.system[0x47] = 0x80 | 15;
        assert_eq!(text(&res, BASE + 0x38).unwrap_err().to_string(), bad("a text longer than its place").to_string());
    }

    #[test]
    fn what_is_no_matcher_dictionary_is_refused() {
        let message = |res: Resource| parse(&res).unwrap_err().to_string();
        let format = |text: &str| bad(text).to_string();
        assert_eq!(
            message(dictionary("pack:/idle.motion", &[], &[])),
            format("a matcher without a name (\"pack:/idle.motion\")")
        );
        let mut unnamed = sample();
        unnamed.system[0x47] = 0x80;
        assert_eq!(message(unnamed), format("not a GTA VI motion matcher dictionary"));

        let mut gap = sample();
        gap.system[FEATURES + 0x80 + 0x30 + 0x08] = 7;
        assert_eq!(message(gap), format("features that do not follow each other"));

        let mut loop_ = sample();
        loop_.system[PARENTS + 2] = 1;
        assert_eq!(message(loop_), format("SKEL_Pelvis: a bone before its parent"));

        let mut bones = sample();
        bones.system[SKELETON + 0x1C] = 5;
        assert_eq!(message(bones), format("an implausible skeleton"));

        let mut many = sample();
        many.system[TABLE + 0x3A] = 1;
        assert_eq!(message(many), format("too many features"));

        let mut cut = sample();
        cut.system.truncate(BONES + 0x60);
        assert!(parse(&cut).is_err());
    }
}
