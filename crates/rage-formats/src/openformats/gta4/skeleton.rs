//! `.skel` files of GTA IV.

use rage_resource::{Resource, ResourceError};

use super::super::text::{Writer, nums};
use super::{part, version};
use crate::drawable::{bad, floats};
use crate::model::wdr::{ptr, valid};

const BONE_SIZE: u64 = 0xE0;

const FLAGS: [&str; 4] = ["UnknownFlag0", "HaveBoneMappings", "HaveBoneWorldOrient", "AuthoredOrientation"];

const BONE_FLAGS: [&str; 20] = [
    "LockRotXYZ",
    "LockRotX",
    "LockRotY",
    "LockRotZ",
    "LimitRotX",
    "LimitRotY",
    "LimitRotZ",
    "LockTransX",
    "LockTransY",
    "LockTransZ",
    "LimitTransX",
    "LimitTransY",
    "LimitTransZ",
    "LockScaleX",
    "LockScaleY",
    "LockScaleZ",
    "LimitScaleX",
    "LimitScaleY",
    "LimitScaleZ",
    "Invisible",
];

/// The three numbers of every bone after its indices.
const VECTORS: [(&str, u64, usize); 11] = [
    ("LocalOffset", 0x20, 3),
    ("RotationEuler", 0x30, 3),
    ("RotationQuaternion", 0x40, 4),
    ("Scale", 0x50, 3),
    ("WorldOffset", 0x60, 3),
    ("Orient", 0x70, 3),
    ("Sorient", 0x80, 3),
    ("TransMin", 0x90, 3),
    ("TransMax", 0xA0, 3),
    ("RotMin", 0xB0, 3),
    ("RotMax", 0xC0, 3),
];

/// `Flags` and the names of the bits set; those without one as `f<bit>`.
fn flags_line(flags: u32, names: &[&str]) -> String {
    let name = |k: usize| names.get(k).map_or_else(|| format!(" UnknownFlag{k}"), |n| format!(" {n}"));
    let set: String = (0..32).filter(|k| flags >> k & 1 != 0).map(name).collect();
    format!("Flags{set}")
}

struct Bones<'a> {
    res: &'a Resource,
    first: u64,
    children: Vec<Vec<usize>>,
    roots: Vec<usize>,
}

fn bones(res: &Resource, skeleton: u64) -> Result<Bones<'_>, ResourceError> {
    let (first, count) = (ptr(res, skeleton)?, usize::from(res.u16(skeleton + 0x14)?));
    let mut out = Bones { res, first, children: vec![Vec::new(); count], roots: Vec::new() };
    for i in 0..count {
        let parent = ptr(res, out.at(i) + 0x10)?;
        if parent == 0 {
            out.roots.push(i);
            continue;
        }
        let k = parent.checked_sub(first).map(|d| (d / BONE_SIZE) as usize).filter(|&k| k < i);
        out.children[k.ok_or_else(|| bad("a bone comes before its parent"))?].push(i);
    }
    Ok(out)
}

impl Bones<'_> {
    fn at(&self, i: usize) -> u64 {
        self.first + i as u64 * BONE_SIZE
    }

    fn name(&self, i: usize) -> Result<String, ResourceError> {
        let name = ptr(self.res, self.at(i))?;
        Ok(if valid(self.res, name) { part(&self.res.string(name)?) } else { format!("bone_{i}") })
    }

    fn write(&self, w: &mut Writer, i: usize) -> Result<(), ResourceError> {
        let (res, at) = (self.res, self.at(i));
        w.line(format!("bone {}", self.name(i)?));
        w.open();
        w.line(flags_line(res.u32(at + 0x04)?, &BONE_FLAGS));
        for (name, offset) in [("Index", 0x14), ("Id", 0x16), ("Mirror", 0x18)] {
            w.line(format!("{name} {}", res.u16(at + offset)?));
        }
        for (name, offset, count) in VECTORS {
            w.line(format!("{name} {}", nums(&floats::<4>(res, at + offset)?[..count])));
        }
        if !self.children[i].is_empty() {
            w.line(format!("Children {}", self.children[i].len()));
            w.open();
            for &c in &self.children[i] {
                self.write(w, c)?;
            }
            w.close();
        }
        w.close();
        Ok(())
    }
}

pub(super) fn text(res: &Resource, skeleton: u64) -> Result<Writer, ResourceError> {
    let bones = bones(res, skeleton)?;
    let mut w = version(107, 11);
    w.line(format!("NumBones {}", bones.children.len()));
    w.line(flags_line(res.u32(skeleton + 0x1C)?, &FLAGS));
    for &root in &bones.roots {
        bones.write(&mut w, root)?;
    }
    Ok(w)
}

/// The names of the bones of the drawable at `root` as the files have them, by index.
pub fn bone_names(res: &Resource, root: u64) -> Result<Vec<String>, ResourceError> {
    let skeleton = ptr(res, root + 0x0C)?;
    if !valid(res, skeleton) {
        return Ok(Vec::new());
    }
    let bones = bones(res, skeleton)?;
    (0..bones.children.len()).map(|i| bones.name(i)).collect()
}
