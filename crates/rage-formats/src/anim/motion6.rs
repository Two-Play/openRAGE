//! GTA VI motion dictionaries (`.#pm`): the motions of a set of movements
//! (`pack:/idle.motion`, `pack:/walk_start.motion`, …).
//!
//! The header of a clip dictionary ([`crate::clip6`]): name `0x38`, hash
//! buckets `0x48` (count `0x50`), entries chained through `0x10` with the
//! object at `0x08`. The objects are motions:
//!
//! * the dictionary at `0x18`, the hash of the motion's name at `0x28`, its
//!   path at `0x30` (a pointer);
//! * a list at `0x70` (count `0x78`) that starts with the motion's length in
//!   seconds, twice.
//!
//! Found by looking at the files. Not known: what else a motion holds (the
//! lists at `0x60` and `0x90`, the entries of the list at `0x70`), the second
//! hash map of the dictionary (`0x80`) and its block at `0xA0`. So a motion
//! is listed, not played.

use rage_resource::{Resource, ResourceError};

use crate::clip::{bad, map_objects};

/// Most motions a dictionary may list.
const MAX_MOTIONS: usize = 1 << 16;

/// A motion of a dictionary.
#[derive(Debug, Clone, PartialEq)]
pub struct Motion {
    /// The path without the mount and `.motion`.
    pub name: String,
    /// The hash of the name, as the dictionary's map has it.
    pub hash: u32,
    /// Seconds.
    pub duration: f32,
    /// Entries of the list at `0x70`.
    pub parts: usize,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct MotionDictionary {
    pub name: String,
    /// Sorted by name.
    pub motions: Vec<Motion>,
}

fn read_motion(res: &Resource, at: u64) -> Result<Motion, ResourceError> {
    let path = res.string(res.u64(at + 0x30)?)?;
    let name = path.rsplit_once('/').map_or(path.as_str(), |(_, name)| name);
    let Some(name) = name.strip_suffix(".motion").filter(|n| !n.is_empty()) else {
        return Err(bad(format!("a motion without a name ({path:?})")));
    };
    let parts = usize::from(res.u16(at + 0x78)?);
    let duration = f32::from_bits(res.u32(res.u64(at + 0x70)?)?);
    if parts == 0 || !(0.0..1e5).contains(&duration) {
        return Err(bad(format!("{name}: an implausible motion")));
    }
    Ok(Motion { name: name.to_owned(), hash: res.u32(at + 0x28)?, duration, parts })
}

/// Parses a motion dictionary.
pub fn parse(res: &Resource) -> Result<MotionDictionary, ResourceError> {
    let root = Resource::ROOT;
    // A short name is kept in place of its pointer.
    let name = super::matcher6::text(res, root + 0x38)?;
    if res.u64(root)? != 0 || name.is_empty() {
        return Err(bad("not a GTA VI motion dictionary"));
    }
    let objects = map_objects(res, res.u64(root + 0x48)?, u64::from(res.u16(root + 0x50)?))?;
    if objects.len() > MAX_MOTIONS {
        return Err(bad("too many motions"));
    }
    let mut motions = objects.into_iter().map(|at| read_motion(res, at)).collect::<Result<Vec<_>, _>>()?;
    motions.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(MotionDictionary { name, motions })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: u64 = 0x5000_0000;

    fn ptr(d: &mut [u8], at: usize, to: usize) {
        d[at..at + 8].copy_from_slice(&(BASE + to as u64).to_le_bytes());
    }

    /// A dictionary of motions (path, length), each in a bucket of its own.
    fn dictionary(motions: &[(&str, f32)]) -> Resource {
        let mut d = vec![0u8; 0x1000];
        ptr(&mut d, 0x38, 0x100);
        d[0x100..0x105].copy_from_slice(b"walk\0");
        ptr(&mut d, 0x48, 0x140);
        d[0x50] = motions.len() as u8;
        for (i, (path, duration)) in motions.iter().enumerate() {
            let (entry, at) = (0x200 + i * 0x20, 0x400 + i * 0x100);
            ptr(&mut d, 0x140 + i * 8, entry);
            ptr(&mut d, entry + 8, at);
            d[at + 0x28..at + 0x2C].copy_from_slice(&(7 + i as u32).to_le_bytes());
            ptr(&mut d, at + 0x30, at + 0xA0);
            d[at + 0xA0..at + 0xA0 + path.len()].copy_from_slice(path.as_bytes());
            ptr(&mut d, at + 0x70, at + 0x90);
            d[at + 0x78] = 3;
            d[at + 0x90..at + 0x94].copy_from_slice(&duration.to_le_bytes());
        }
        Resource { version: 0, system: d, graphics: Vec::new() }
    }

    #[test]
    fn motions_are_listed_by_name_with_their_length() {
        let dict = parse(&dictionary(&[("pack:/walk_start.motion", 2.5), ("pack:/idle.motion", 9.5)])).unwrap();
        assert_eq!(dict.name, "walk");
        assert_eq!(
            dict.motions,
            [
                Motion { name: "idle".into(), hash: 8, duration: 9.5, parts: 3 },
                Motion { name: "walk_start".into(), hash: 7, duration: 2.5, parts: 3 },
            ]
        );
    }

    #[test]
    fn what_is_no_motion_dictionary_is_refused() {
        let message = |res: Resource| parse(&res).unwrap_err().to_string();
        let format = |text: &str| bad(text).to_string();
        assert_eq!(
            message(dictionary(&[("pack:/clip.anim", 1.0)])),
            format("a motion without a name (\"pack:/clip.anim\")")
        );
        assert_eq!(message(dictionary(&[("pack:/idle.motion", f32::NAN)])), format("idle: an implausible motion"));
        let mut unnamed = dictionary(&[]);
        unnamed.system[0x100] = 0;
        assert_eq!(message(unnamed), format("not a GTA VI motion dictionary"));
        assert_eq!(parse(&dictionary(&[])).unwrap().motions, []);
    }
}
