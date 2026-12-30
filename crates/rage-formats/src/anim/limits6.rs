//! GTA VI joint limits (`.#jd`): how far the joints of a skeleton turn
//! (`ik_biped`, `ik_quadruped`), a set per kind of skeleton (`dog`, `horse`).
//!
//! A dictionary by hash like [`crate::anim::filter6`]: 1 at `0x18`, the
//! sorted hashes at `0x20` and the sets at `0x30` (pointers), each with its
//! count twice in 16 bits behind it. The hash of a set is that of its name.
//!
//! * set, `0x70` bytes: 1 at `0x10`, the joints at `0x20` (count `0x18`,
//!   twice), the name at `0x58` (a text, see [`crate::anim::matcher6`]), a
//!   hash at `0x68`;
//! * joint, `0x90` bytes: 1.0 at `0x0C`, the lowest and the highest twist at
//!   `0x10`, eight places of three floats at `0x18`, how many of them count
//!   at `0x78` (the others are 0), a word at `0x7C` and the hash of the
//!   bone's name at `0x80`.
//!
//! The three floats of a place are the two ends of a twist (0 and 0, or −π
//! and π) and a swing above 0. All angles are in radians.
//!
//! Found by looking at the files; the names of the angles are those of the
//! joint limits of older games, which have the same numbers. Not known: the
//! word at `0x7C` (4, `0x204`, and `0x200` for a joint without swings) and
//! what the hash at `0x68` of a set names.

use std::fmt::Write;

use rage_resource::{Resource, ResourceError};

use crate::anim::hash_text;
use crate::anim::matcher6::text;
use crate::clip::bad;
use crate::world::grid::{lines, number};

const SET_ONE: u64 = 0x10;
const JOINT_SIZE: u64 = 0x90;
const MAX_JOINTS: u32 = 1 << 12;
/// Places for swings in a joint.
const SWINGS: usize = 8;

/// How far a joint turns, in radians.
#[derive(Debug, Clone, PartialEq)]
pub struct Joint {
    /// The hash of the bone's name.
    pub bone: u32,
    pub twist: [f32; 2],
    /// The ends of a twist and the swing.
    pub swings: Vec<[f32; 3]>,
    /// Not known.
    pub flags: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct JointSet {
    pub name: String,
    pub joints: Vec<Joint>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct JointLimits {
    pub sets: Vec<JointSet>,
}

/// Where the sets are.
fn places(res: &Resource) -> Result<Vec<u64>, ResourceError> {
    let root = Resource::ROOT;
    let count = res.u16(root + 0x28)?;
    if res.u64(root)? != 0 || res.u32(root + 0x18)? != 1 || res.u16(root + 0x38)? != count {
        return Err(bad("not GTA VI joint limits"));
    }
    let list = res.u64(root + 0x30)?;
    (0..u64::from(count)).map(|i| res.u64(list + i * 8)).collect()
}

fn floats<const N: usize>(res: &Resource, at: u64) -> Result<[f32; N], ResourceError> {
    let mut out = [0.0; N];
    for (v, at) in out.iter_mut().zip((at..).step_by(4)) {
        *v = f32::from_bits(res.u32(at)?);
    }
    if out.iter().all(|v| v.is_finite()) { Ok(out) } else { Err(bad("an angle that is no number")) }
}

fn read_joint(res: &Resource, at: u64) -> Result<Joint, ResourceError> {
    let count = res.u32(at + 0x78)? as usize;
    let all: [f32; SWINGS * 3] = floats(res, at + 0x18)?;
    let (used, rest) =
        all.split_at_checked(count.saturating_mul(3)).ok_or_else(|| bad("a joint with too many swings"))?;
    if rest.iter().any(|v| *v != 0.0) {
        return Err(bad("a joint has a swing that does not count"));
    }
    let swings = used.as_chunks::<3>().0.to_vec();
    Ok(Joint { bone: res.u32(at + 0x80)?, twist: floats(res, at + 0x10)?, swings, flags: res.u32(at + 0x7C)? })
}

/// Where the joints of the set at `at` are.
fn joint_places(res: &Resource, at: u64) -> Result<impl Iterator<Item = u64>, ResourceError> {
    let (count, list) = (res.u32(at + 0x18)?, res.u64(at + 0x20)?);
    if res.u32(at + SET_ONE)? != 1 || res.u32(at + 0x1C)? != count || count > MAX_JOINTS {
        return Err(bad("not a set of joint limits"));
    }
    Ok((0..u64::from(count)).map(move |i| list + i * JOINT_SIZE))
}

/// Parses joint limits.
pub fn parse(res: &Resource) -> Result<JointLimits, ResourceError> {
    let set = |at: u64| {
        let joints = joint_places(res, at)?.map(|at| read_joint(res, at)).collect::<Result<_, _>>()?;
        Ok(JointSet { name: text(res, at + 0x58)?, joints })
    };
    Ok(JointLimits { sets: places(res)?.into_iter().map(set).collect::<Result<_, ResourceError>>()? })
}

const TEXT_HEADER: &str = "\
# Joint limits of GTA VI: how far the joints of a skeleton turn, in radians (3.1416 is half a turn).
# joint: the bone, the lowest and the highest twist. swing: the two ends of a twist and how far the joint bends there.
# The angles can be changed, and a joint that has swings can have 1 to 8 of them. Sets and joints cannot be added.
# Names nobody knows are written as hash_XXXXXXXX.
";

impl JointLimits {
    /// The limits as text, see [`from_text`].
    pub fn to_text(&self) -> String {
        let mut out = String::from(TEXT_HEADER);
        // Writing to a string does not fail.
        for set in &self.sets {
            let _ = writeln!(out, "\nset {}", set.name);
            for j in &set.joints {
                let _ = writeln!(out, "  joint {} {} {}", hash_text::show(j.bone), j.twist[0], j.twist[1]);
                for [from, to, swing] in &j.swings {
                    let _ = writeln!(out, "    swing {from} {to} {swing}");
                }
            }
        }
        out
    }
}

/// Reads a text into `limits`: the joints of the old ones, which have to be there in the same order.
fn read_text(text: &str, old: &JointLimits) -> Result<JointLimits, String> {
    let mut new = JointLimits::default();
    for (n, words) in lines(text) {
        let wrong = |what: String| format!("line {n}: {what}");
        let angles = || words[1..].iter().rev().map_while(|w| number(w).ok()).collect::<Vec<f32>>();
        let set = new.sets.len().checked_sub(1);
        match words[..] {
            ["set", name] => {
                let known = old.sets.get(new.sets.len()).filter(|s| s.name == name);
                known.ok_or_else(|| wrong(format!("set {name} is not the next one of the file")))?;
                new.sets.push(JointSet { name: name.to_owned(), joints: Vec::new() });
            }
            ["joint", bone, _, _] if let Some(set) = set => {
                let joints = &mut new.sets[set].joints;
                let known = old.sets[set].joints.get(joints.len()).filter(|j| j.bone == hash_text::read(bone));
                let known = known.ok_or_else(|| wrong(format!("joint {bone} is not the next one of the file")))?;
                let [high, low, ..] = angles()[..] else { return Err(wrong("a joint has two angles".into())) };
                if low > high {
                    return Err(wrong(format!("the lowest twist {low} is above the highest")));
                }
                joints.push(Joint { twist: [low, high], swings: Vec::new(), ..known.clone() });
            }
            ["swing", _, _, _] if let Some(joint) = set.and_then(|s| new.sets[s].joints.last_mut()) => {
                let [swing, to, from] = angles()[..] else { return Err(wrong("a swing has three angles".into())) };
                joint.swings.push([from, to, swing]);
            }
            _ => return Err(wrong(format!("{:?} does not belong here", words.join(" ")))),
        }
    }
    if new.sets.len() != old.sets.len() {
        return Err(format!("set {} is missing", old.sets[new.sets.len()].name));
    }
    for (new, old) in new.sets.iter().zip(&old.sets) {
        if let Some(missing) = old.joints.get(new.joints.len()) {
            return Err(format!("joint {} of the set {} is missing", hash_text::show(missing.bone), old.name));
        }
        for (new, old) in new.joints.iter().zip(&old.joints) {
            let allowed = if old.swings.is_empty() { 0..=0 } else { 1..=SWINGS };
            if !allowed.contains(&new.swings.len()) {
                let (bone, low, high) = (hash_text::show(new.bone), allowed.start(), allowed.end());
                return Err(format!("joint {bone} can have {low} to {high} swings, not {}", new.swings.len()));
            }
        }
    }
    Ok(new)
}

fn write_joint(res: &mut Resource, at: u64, joint: &Joint) -> Result<(), ResourceError> {
    let mut angles = [0.0f32; 2 + SWINGS * 3];
    let values = joint.twist.iter().chain(joint.swings.iter().flatten());
    angles.iter_mut().zip(values).for_each(|(place, v)| *place = *v);
    let mut bytes: Vec<u8> = angles.iter().flat_map(|v| v.to_le_bytes()).collect();
    bytes.extend((joint.swings.len() as u32).to_le_bytes());
    let start = (at + 0x10).checked_sub(Resource::ROOT).and_then(|s| usize::try_from(s).ok());
    let place = start.and_then(|s| res.system.get_mut(s..s.checked_add(bytes.len())?));
    place.ok_or_else(|| bad("a joint outside the file"))?.copy_from_slice(&bytes);
    Ok(())
}

/// The limits with what `text` (from [`JointLimits::to_text`], changed) says; `None` if that is what they say already.
pub fn from_text(text: &str, res: &Resource) -> Result<Option<Resource>, ResourceError> {
    let old = parse(res)?;
    let new = read_text(text, &old).map_err(bad)?;
    if new == old {
        return Ok(None);
    }
    let mut out = res.clone();
    for ((at, new), old) in places(res)?.into_iter().zip(&new.sets).zip(&old.sets) {
        for ((at, new), old) in joint_places(res, at)?.zip(&new.joints).zip(&old.joints) {
            if new != old {
                write_joint(&mut out, at, new)?;
            }
        }
    }
    // (A second look at what the game will get.)
    if parse(&out)? != new {
        return Err(bad("the written joint limits do not read back the same"));
    }
    Ok(Some(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    const JOINTS: usize = 0x200;

    fn put(d: &mut [u8], at: usize, bytes: &[u8]) {
        d[at..at + bytes.len()].copy_from_slice(bytes);
    }

    fn put_floats(d: &mut [u8], at: usize, values: &[f32]) {
        values.iter().enumerate().for_each(|(i, v)| put(d, at + i * 4, &v.to_le_bytes()));
    }

    /// The set `dog` with a joint 5 with one swing, a joint 6 with two and a joint 7 without.
    fn sample() -> Resource {
        let mut d = vec![0u8; 0x400];
        let ptr = |d: &mut [u8], at: usize, to: u64| put(d, at, &(Resource::ROOT + to).to_le_bytes());
        d[0x18] = 1;
        ptr(&mut d, 0x20, 0x80);
        ptr(&mut d, 0x30, 0x90);
        (d[0x28], d[0x2A], d[0x38], d[0x3A]) = (1, 1, 1, 1);
        ptr(&mut d, 0x90, 0x100);
        (d[0x110], d[0x118], d[0x11C]) = (1, 3, 3);
        ptr(&mut d, 0x120, JOINTS as u64);
        put(&mut d, 0x158, b"dog");
        d[0x167] = 0x83;
        for (i, swings) in [1u8, 2, 0].into_iter().enumerate() {
            let at = JOINTS + i * JOINT_SIZE as usize;
            put_floats(&mut d, at + 0x0C, &[1.0, -0.5, 0.25]);
            for k in 0..usize::from(swings) {
                put_floats(&mut d, at + 0x18 + k * 12, &[0.0, 0.0, 1.5]);
            }
            (d[at + 0x78], d[at + 0x7C], d[at + 0x80]) = (swings, 4, 5 + i as u8);
        }
        Resource { version: 0, system: d, graphics: Vec::new() }
    }

    fn text(res: &Resource) -> String {
        parse(res).unwrap().to_text()
    }

    #[test]
    fn limits_read_as_text_and_the_text_changes_nothing() {
        let body = "\nset dog
  joint hash_00000005 -0.5 0.25
    swing 0 0 1.5
  joint hash_00000006 -0.5 0.25
    swing 0 0 1.5
    swing 0 0 1.5
  joint hash_00000007 -0.5 0.25\n";
        assert_eq!(text(&sample()).strip_prefix(TEXT_HEADER).unwrap(), body);
        assert!(from_text(&text(&sample()), &sample()).unwrap().is_none());
    }

    #[test]
    fn angles_and_swings_can_be_changed() {
        let before = text(&sample());
        let wanted = before
            .replacen("-0.5 0.25\n    swing 0 0 1.5\n", "-1 2\n    swing -3.5 3.5 1\n    swing 0 0 0.125\n", 1)
            .replace("hash_00000006 -0.5 0.25\n    swing 0 0 1.5\n", "hash_00000006 -0.5 0.25\n");
        let after = from_text(&wanted, &sample()).unwrap().unwrap();
        assert_eq!(text(&after), wanted);
        // What is not shown stays.
        let last = JOINTS + 2 * JOINT_SIZE as usize;
        assert_eq!(after.system[last..], sample().system[last..]);
        assert_eq!(after.system[..JOINTS + 0x10], sample().system[..JOINTS + 0x10]);
        assert_eq!(from_text(&before, &after).unwrap().unwrap().system, sample().system);
    }

    #[test]
    fn a_name_is_understood_also_where_it_is_not_known() {
        let mut res = sample();
        let hash = hash_text::read("limits6_bone_nobody_registered");
        put(&mut res.system, JOINTS + 0x80, &hash.to_le_bytes());
        let shown = text(&res);
        let named = shown.replace(&format!("hash_{hash:08X}"), "limits6_bone_nobody_registered");
        assert_ne!(named, shown);
        assert!(from_text(&named, &res).unwrap().is_none());
    }

    #[test]
    fn what_does_not_fit_is_refused() {
        let refused = |from: &str, to: &str| {
            from_text(&text(&sample()).replacen(from, to, 1), &sample()).err().unwrap().to_string()
        };
        assert!(refused("set dog", "set cat").contains("set cat is not the next one"));
        assert!(refused("hash_00000005", "hash_00000006").contains("is not the next one"));
        assert!(refused("-0.5", "low").contains("a joint has two angles"));
        assert!(refused("-0.5", "0.5").contains("above the highest"));
        assert!(refused("1.5", "NaN").contains("a swing has three angles"));
        assert!(refused("0 0 1.5", "0 1.5").contains("does not belong here"));
        assert!(refused("    swing 0 0 1.5\n", "").contains("can have 1 to 8 swings, not 0"));
        assert!(refused("00007 -0.5 0.25\n", "00007 -0.5 0.25\n swing 0 0 1\n").contains("0 to 0 swings, not 1"));
        assert!(
            refused("  joint hash_00000007 -0.5 0.25\n", "").contains("joint hash_00000007 of the set dog is missing")
        );
        assert!(from_text("", &sample()).err().unwrap().to_string().contains("set dog is missing"));
    }

    #[test]
    fn damaged_limits_are_refused() {
        let with = |at: usize, byte: u8| {
            let mut res = sample();
            res.system[at] = byte;
            parse(&res).unwrap_err().to_string()
        };
        assert!(with(0x18, 2).contains("not GTA VI joint limits"));
        assert!(with(0x11C, 2).contains("not a set of joint limits"));
        assert!(with(JOINTS + 0x78, 9).contains("too many swings"));
        assert!(with(JOINTS + 0x78, 0).contains("does not count"));
    }
}
