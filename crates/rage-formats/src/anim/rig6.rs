//! GTA VI rig dictionaries (`.#rd`): the small programs that move helper
//! bones, bind garments and drive the parts of vehicles, weapons and doors
//! (`anim/rig/canonical/legacy/NeckDeformationMale`, …).
//!
//! The header of a clip dictionary ([`crate::clip6`]): name `0x38` (a text,
//! see [`crate::anim::matcher6`]), hash buckets `0x48` (count `0x50`), the
//! number of objects at `0x58` and the hash of the name at `0x68`. An object
//! is `0x30` bytes with 1 at `0x10` and a pointer to its rig at `0x20`.
//!
//! A rig is a block of its own, without pointers:
//!
//! * `RIG`, 2 and its size in bytes at 4, then nothing up to `0x100`;
//! * at `0x100` `RIG0`, the bytes `00 0C 01 4C`, the size again at 8, the
//!   number of sections at `0x10` and where each starts, from `RIG0`, in 32
//!   bits each. The first starts where this list ends;
//! * section: a tag, then its size with these eight bytes. A section ends
//!   where the next one starts, the last where the rig ends;
//! * the section `0x6257C371`: a hash at 8, the rig's name from 12 (ended by
//!   a NUL), then the hash of that name, which is the one of the
//!   dictionary's map;
//! * the sections `0x2316833F` and `0x7224F987`, or in other rigs
//!   `0xB688B77E` and `0x2D5FB8D6`: a count at 8, then 8 bytes each: two
//!   bytes, 16 bits and the hash of a name (of a bone, where the name is
//!   known: `SKEL_ROOT`, `SKEL_Spine0`, …).
//!
//! Found by looking at the files. Not known: what a rig computes (the
//! sections `0xE636C3E9` or `0x99613BEB`, which come first, `0xB00F0959`,
//! `0x10E0742F`, `0x74D00508` and the ones a few rigs have after their
//! name), which of the two lists is read and which is written, what the two
//! bytes and the 16 bits of their entries say, the hash before the name (the
//! same for rigs of one sort) and the two numbers after it. So a rig is
//! listed, not run.

use rage_resource::{Resource, ResourceError};

use crate::anim::matcher6::text;
use crate::clip::{bad, map_objects};

/// Most rigs a dictionary, and sections a rig may have.
const MAX_RIGS: usize = 1 << 16;
const MAX_SECTIONS: usize = 64;
/// Where `RIG0` starts in a rig.
const BODY: usize = 0x100;
const BODY_MAGIC: [u8; 8] = *b"RIG0\x00\x0C\x01\x4C";
const NAME_SECTION: u32 = 0x6257_C371;
/// The sections of the first and of the second list of names.
const FIRST_LIST: [u32; 2] = [0x2316_833F, 0xB688_B77E];
const SECOND_LIST: [u32; 2] = [0x7224_F987, 0x2D5F_B8D6];

/// An entry of one of a rig's two lists of names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RigChannel {
    /// The hash of a name: of a bone, for the ones that are known.
    pub name: u32,
    /// Not known.
    pub tag: [u8; 2],
    /// Not known.
    pub value: u16,
}

/// A part of a rig.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RigSection {
    pub tag: u32,
    /// Bytes, with the tag and the size.
    pub size: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rig {
    /// The whole path, as it is hashed.
    pub name: String,
    /// The hash of the name, as the dictionary's map has it.
    pub hash: u32,
    /// A hash rigs of one sort share (peds, vehicles, weapons, doors, …).
    pub group: u32,
    /// Bytes of the rig.
    pub size: usize,
    pub sections: Vec<RigSection>,
    /// The two lists of names.
    pub first: Vec<RigChannel>,
    pub second: Vec<RigChannel>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RigDictionary {
    pub name: String,
    /// Sorted by name.
    pub rigs: Vec<Rig>,
}

fn u32_at(data: &[u8], at: usize) -> Result<u32, ResourceError> {
    let bytes = at.checked_add(4).and_then(|end| data.get(at..end)).ok_or_else(|| bad("a rig that ends early"))?;
    Ok(u32::from_le_bytes(bytes.try_into().unwrap()))
}

/// Where the sections of a rig's body start, as its list says.
fn section_starts(body: &[u8]) -> Result<Vec<usize>, ResourceError> {
    let count = u32_at(body, 0x10)? as usize;
    if count == 0 || count > MAX_SECTIONS {
        return Err(bad("an implausible number of sections"));
    }
    (0..count).map(|i| Ok(u32_at(body, 0x14 + i * 4)? as usize)).collect()
}

/// Where the sections of a rig's body start and end.
fn section_ranges(body: &[u8]) -> Result<Vec<(usize, usize)>, ResourceError> {
    let starts = section_starts(body)?;
    let mut ranges = Vec::with_capacity(starts.len());
    let mut expected = 0x14 + starts.len() * 4;
    for (i, &start) in starts.iter().enumerate() {
        let end = starts.get(i + 1).copied().unwrap_or(body.len());
        if start != expected || end < start + 8 || end > body.len() || u32_at(body, start + 4)? as usize != end - start
        {
            return Err(bad("sections that do not follow each other"));
        }
        ranges.push((start, end));
        expected = end;
    }
    Ok(ranges)
}

fn read_channels(section: &[u8]) -> Result<Vec<RigChannel>, ResourceError> {
    let count = u32_at(section, 8)? as usize;
    if count.checked_mul(8).and_then(|bytes| bytes.checked_add(12)) != Some(section.len()) {
        return Err(bad("a list of names of another size"));
    }
    let entries = section[12..].as_chunks::<8>().0.iter();
    Ok(entries
        .map(|e| RigChannel {
            name: u32::from_le_bytes([e[4], e[5], e[6], e[7]]),
            tag: [e[0], e[1]],
            value: u16::from_le_bytes([e[2], e[3]]),
        })
        .collect())
}

/// The hash before the name, the name and its hash.
fn read_name(section: &[u8]) -> Result<(u32, String, u32), ResourceError> {
    let text = section.get(12..).unwrap_or_default();
    let Some(len) = text.iter().position(|b| *b == 0).filter(|len| *len != 0) else {
        return Err(bad("a rig without a name"));
    };
    let name = String::from_utf8_lossy(&text[..len]).into_owned();
    Ok((u32_at(section, 8)?, name, u32_at(section, 12 + len + 1)?))
}

/// Where the rig of an object is and its size in bytes.
fn rig_block(res: &Resource, object: u64) -> Result<(u64, usize), ResourceError> {
    let at = res.u64(object + 0x20)?;
    let size = res.u32(at + 4)? as usize;
    if res.bytes(at, 4)? != b"RIG\x02" || size < BODY + 0x18 {
        return Err(bad("not a rig"));
    }
    Ok((at, size))
}

/// The size of the rig of an object and its body: what starts with `RIG0`.
fn rig_body(res: &Resource, object: u64) -> Result<(usize, &[u8]), ResourceError> {
    let (at, size) = rig_block(res, object)?;
    let body = &res.bytes(at, size)?[BODY..];
    if body[..8] != BODY_MAGIC || u32_at(body, 8)? as usize != size {
        return Err(bad("a rig of another kind"));
    }
    Ok((size, body))
}

/// What the sections of a rig say: its name and its two lists of names.
#[derive(Default)]
struct RigParts {
    /// The hash before the name, the name and its hash.
    name: Option<(u32, String, u32)>,
    first: Vec<RigChannel>,
    second: Vec<RigChannel>,
}

impl RigParts {
    /// Reads a section, when it is one of the three that are known.
    fn read(&mut self, tag: u32, section: &[u8]) -> Result<(), ResourceError> {
        if tag == NAME_SECTION {
            self.name = Some(read_name(section)?);
        } else if FIRST_LIST.contains(&tag) {
            self.first = read_channels(section)?;
        } else if SECOND_LIST.contains(&tag) {
            self.second = read_channels(section)?;
        }
        Ok(())
    }
}

fn read_rig(res: &Resource, object: u64) -> Result<Rig, ResourceError> {
    let (size, body) = rig_body(res, object)?;
    let mut parts = RigParts::default();
    let mut sections = Vec::new();
    for (start, end) in section_ranges(body)? {
        let (tag, section) = (u32_at(body, start)?, &body[start..end]);
        sections.push(RigSection { tag, size: end - start });
        parts.read(tag, section)?;
    }
    let (group, name, hash) = parts.name.ok_or_else(|| bad("a rig without a name"))?;
    Ok(Rig { name, hash, group, size, sections, first: parts.first, second: parts.second })
}

/// Parses a rig dictionary.
pub fn parse(res: &Resource) -> Result<RigDictionary, ResourceError> {
    let root = Resource::ROOT;
    let name = text(res, root + 0x38)?;
    if res.u64(root)? != 0 || name.is_empty() {
        return Err(bad("not a GTA VI rig dictionary"));
    }
    let objects = map_objects(res, res.u64(root + 0x48)?, u64::from(res.u16(root + 0x50)?))?;
    if objects.len() > MAX_RIGS {
        return Err(bad("too many rigs"));
    }
    let mut rigs = objects.into_iter().map(|at| read_rig(res, at)).collect::<Result<Vec<_>, _>>()?;
    rigs.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(RigDictionary { name, rigs })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: u64 = 0x5000_0000;
    /// Where the rigs of [`dictionary`] are, `0x400` apart.
    const RIGS: usize = 0x800;

    fn ptr(d: &mut [u8], at: usize, to: usize) {
        d[at..at + 8].copy_from_slice(&(BASE + to as u64).to_le_bytes());
    }

    fn section(tag: u32, content: &[u8]) -> Vec<u8> {
        let mut out = tag.to_le_bytes().to_vec();
        out.extend((content.len() as u32 + 8).to_le_bytes());
        out.extend(content);
        out
    }

    fn channels(entries: &[(u8, u8, u16, u32)]) -> Vec<u8> {
        let mut out = (entries.len() as u32).to_le_bytes().to_vec();
        for (a, b, value, name) in entries {
            out.extend([*a, *b]);
            out.extend(value.to_le_bytes());
            out.extend(name.to_le_bytes());
        }
        out
    }

    fn name_section(name: &str, hash: u32) -> Vec<u8> {
        let mut content = 0x34D9_0761_u32.to_le_bytes().to_vec();
        content.extend(name.as_bytes());
        content.push(0);
        content.extend(hash.to_le_bytes());
        content.extend([0; 8]);
        section(NAME_SECTION, &content)
    }

    /// A rig of the sections given.
    fn rig(sections: &[Vec<u8>]) -> Vec<u8> {
        let mut body = BODY_MAGIC.to_vec();
        body.extend([0; 8]);
        body.extend((sections.len() as u32).to_le_bytes());
        let mut start = 0x14 + sections.len() * 4;
        for section in sections {
            body.extend((start as u32).to_le_bytes());
            start += section.len();
        }
        body.extend(sections.concat());
        let size = (BODY + body.len()) as u32;
        body[8..12].copy_from_slice(&size.to_le_bytes());
        let mut out = b"RIG\x02".to_vec();
        out.extend(size.to_le_bytes());
        out.resize(BODY, 0);
        out.extend(body);
        out
    }

    /// A dictionary of the rigs given, each in a bucket of its own.
    fn dictionary(rigs: &[Vec<u8>]) -> Resource {
        let mut d = vec![0u8; 0x2000];
        ptr(&mut d, 0x38, 0x100);
        d[0x100..0x110].copy_from_slice(b"canonical@legacy");
        ptr(&mut d, 0x48, 0x140);
        d[0x50] = rigs.len() as u8;
        for (i, rig) in rigs.iter().enumerate() {
            let (entry, object, at) = (0x200 + i * 0x20, 0x400 + i * 0x30, RIGS + i * 0x400);
            ptr(&mut d, 0x140 + i * 8, entry);
            ptr(&mut d, entry + 8, object);
            d[object + 0x10] = 1;
            ptr(&mut d, object + 0x20, at);
            d[at..at + rig.len()].copy_from_slice(rig);
        }
        Resource { version: 0, system: d, graphics: Vec::new() }
    }

    fn neck() -> Vec<u8> {
        rig(&[
            section(0xE636_C3E9, &[1, 2, 3, 4, 5, 6]),
            section(FIRST_LIST[0], &channels(&[(0, 3, 0xB8, 0x216B_0232), (1, 3, 0xE4, 0x216B_0232)])),
            section(SECOND_LIST[0], &channels(&[(2, 3, 0x185, 0x84BD_47CA)])),
            name_section("anim/rig/NeckDeformationMale", 0x1234),
        ])
    }

    #[test]
    fn rigs_are_listed_by_name_with_their_sections() {
        let trap = rig(&[
            section(0x9961_3BEB, &[]),
            section(FIRST_LIST[1], &channels(&[])),
            name_section("anim/rig/Door", 0x77),
            section(0xB42E_477D, &[0; 3]),
        ]);
        let dict = parse(&dictionary(&[neck(), trap])).unwrap();
        assert_eq!(dict.name, "canonical@legacy");
        let [door, neck] = &dict.rigs[..] else { panic!("two rigs") };

        assert_eq!((neck.name.as_str(), neck.hash, neck.group), ("anim/rig/NeckDeformationMale", 0x1234, 0x34D9_0761));
        assert_eq!(neck.size, 0x100 + 0x24 + 14 + 28 + 20 + 53);
        let tags: Vec<_> = neck.sections.iter().map(|s| (s.tag, s.size)).collect();
        assert_eq!(tags, [(0xE636_C3E9, 14), (0x2316_833F, 28), (0x7224_F987, 20), (NAME_SECTION, 53)]);
        assert_eq!(
            neck.first,
            [
                RigChannel { name: 0x216B_0232, tag: [0, 3], value: 0xB8 },
                RigChannel { name: 0x216B_0232, tag: [1, 3], value: 0xE4 },
            ]
        );
        assert_eq!(neck.second, [RigChannel { name: 0x84BD_47CA, tag: [2, 3], value: 0x185 }]);

        assert_eq!((door.name.as_str(), door.hash), ("anim/rig/Door", 0x77));
        assert_eq!(door.sections.len(), 4);
        assert_eq!((door.first.len(), door.second.len()), (0, 0));
    }

    #[test]
    fn what_is_no_rig_dictionary_is_refused() {
        let message = |res: Resource| parse(&res).unwrap_err().to_string();
        let format = |text: &str| bad(text).to_string();
        let broken = |at: usize, value: u8| {
            let mut res = dictionary(&[neck()]);
            res.system[RIGS + at] = value;
            message(res)
        };
        assert_eq!(broken(3, 3), format("not a rig"));
        assert_eq!(broken(0x105, 1), format("a rig of another kind"));
        assert_eq!(broken(0x108, 0), format("a rig of another kind"));
        assert_eq!(broken(0x110, 0), format("an implausible number of sections"));
        // The second section starts a byte late, the first says another size.
        assert_eq!(broken(0x118, 0x33), format("sections that do not follow each other"));
        assert_eq!(broken(0x128, 15), format("sections that do not follow each other"));
        // A list that counts three entries and holds two.
        assert_eq!(broken(0x100 + 0x24 + 14 + 8, 3), format("a list of names of another size"));
        assert_eq!(broken(0x100 + 0x24 + 14 + 28 + 20 + 12, 0), format("a rig without a name"));

        let unnamed = rig(&[section(0xE636_C3E9, &[])]);
        assert_eq!(message(dictionary(&[unnamed])), format("a rig without a name"));

        let mut nameless = dictionary(&[neck()]);
        nameless.system[0x100] = 0;
        assert_eq!(message(nameless), format("not a GTA VI rig dictionary"));

        // A rig that says it is longer than the file.
        let mut long = dictionary(&[neck()]);
        long.system[RIGS + 6] = 0x10;
        assert!(parse(&long).is_err());
        assert_eq!(parse(&dictionary(&[])).unwrap().rigs, []);
    }
}
