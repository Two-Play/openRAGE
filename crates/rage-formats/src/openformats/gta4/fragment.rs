//! `.oft` and `.child` files: a fragment's drawable, its physics and the
//! drawables and collisions of its children.

use rage_resource::{Resource, ResourceError};

use super::super::text::{Writer, num, nums};
use super::bound::matrix;
use super::{ExportedFile, Files, LIGHTS_FRAGMENT, bound, drawable, finish, lights, need, part, version};
use crate::drawable::{bad, floats};
use crate::model::wdr::{ptr, valid};
use crate::wdr::TYPE_FRAGMENT;
use crate::wdr_write::places;
use crate::ydr_write::Place;

const ROOT: u64 = Resource::ROOT;
/// The group a group without a parent names as its parent.
const NO_PARENT: u8 = 0xFF;

const DAMPING: [&str; 7] = [
    "unbrokenCGOffset",
    "dampingLinearC",
    "dampingLinearV",
    "dampingLinearV2",
    "dampingAngularC",
    "dampingAngularV",
    "dampingAngularV2",
];

const GROUP: [&str; 13] = [
    "strength",
    "forceTransmissionScaleUp",
    "forceTransmissionScaleDown",
    "jointStiffness",
    "minSoftAngle1",
    "maxSoftAngle1",
    "maxSoftAngle2",
    "maxSoftAngle3",
    "rotationSpeed",
    "rotationStrength",
    "restoringStrength",
    "restoringMaxTorque",
    "latchStrength",
];

/// The bits of the fragment's flags, spelled as OpenIV does.
const FLAGS: [(u8, &str); 4] = [
    (0, "DISAPPEARS_WHEN_DEAD"),
    (1, "UNKNWON_FLAG"),
    (3, "CLONE_BOUND_PARTS_IN_CACHE"),
    (5, "FORCE_LOAD_COMMON_DRAWABLE"),
];

/// A child as its files are called.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildDrawable {
    /// `<group>_<number>`, `<group>_Damaged_<number>`.
    pub name: String,
    pub root: u64,
    /// `None` without meshes.
    pub place: Option<Place>,
}

struct Fragment<'a> {
    res: &'a Resource,
    stem: &'a str,
    groups: Vec<u64>,
    children: Vec<u64>,
    places: Vec<(u64, Place)>,
}

fn pointers(res: &Resource, at: u64, count: u8) -> Result<Vec<u64>, ResourceError> {
    let list = ptr(res, at)?;
    (0..u64::from(count)).map(|i| need(res, ptr(res, list + i * 4)?, "a part of the fragment")).collect()
}

impl<'a> Fragment<'a> {
    fn read(res: &'a Resource, stem: &'a str) -> Result<Self, ResourceError> {
        if res.version != TYPE_FRAGMENT {
            return Err(bad("not a fragment"));
        }
        Ok(Self {
            res,
            stem,
            groups: pointers(res, ROOT + 0xD0, res.u8(ROOT + 0x1F2)?)?,
            children: pointers(res, ROOT + 0xD4, res.u8(ROOT + 0x1F3)?)?,
            places: places(res)?,
        })
    }

    fn group_name(&self, group: u64) -> Result<String, ResourceError> {
        Ok(part(&self.res.string(group + 0x11C)?))
    }

    /// The drawables of child `i`: whole, and damaged where it has one.
    fn drawables(&self, i: usize) -> Result<[Option<ChildDrawable>; 2], ResourceError> {
        let child = self.children[i];
        let group = self.groups.get(usize::from(self.res.u8(child + 0x0C)?));
        let group = self.group_name(*group.ok_or_else(|| bad(format!("child {i} belongs to no group")))?)?;
        let drawable = |field: u64, name: String| -> Result<Option<ChildDrawable>, ResourceError> {
            let root = ptr(self.res, child + field)?;
            let place = self.places.iter().find(|(d, _)| *d == root).map(|(_, p)| *p);
            Ok(valid(self.res, root).then_some(ChildDrawable { name, root, place }))
        };
        Ok([drawable(0x90, format!("{group}_{i}"))?, drawable(0x94, format!("{group}_Damaged_{i}"))?])
    }

    fn physics(&self, w: &mut Writer, out: &mut Vec<ExportedFile>) -> Result<(), ResourceError> {
        let res = self.res;
        for (name, k) in DAMPING.iter().zip(0..) {
            w.line(format!("{name} {}", nums(&floats::<3>(res, ROOT + 0x40 + k * 16)?)));
        }
        w.line(format!("estimatedCacheSize {}", res.u32(ROOT + 0x1E8)?));
        w.line(format!("estimatedArticulatedCacheSize {}", res.u32(ROOT + 0x1EC)?));
        w.line(format!("becomeRope {}", res.u8(ROOT + 0x1F9)?));
        w.line(format!("artAssetID {}", res.u8(ROOT + 0x1FA)?.cast_signed()));
        w.line(format!("attachBottomEnd {}", res.u8(ROOT + 0x1FB)?));
        w.line(format!("minMoveForce {}", num(floats::<1>(res, ROOT + 0x200)?[0])));
        let (archetype, whole) = (ptr(res, ROOT + 0xE4)?, ptr(res, ROOT + 0xEC)?);
        if valid(res, whole) {
            w.line(format!("CenterOfMass {}", nums(&floats::<3>(res, whole + 0x50)?)));
        }
        if valid(res, archetype) {
            for (name, value) in ["gravityFactor", "buoyancyFactor"].iter().zip(floats::<2>(res, archetype + 0x24)?) {
                w.line(format!("{name} {}", num(value)));
            }
        }
        let mut left = self.groups.len();
        for (i, &group) in self.groups.iter().enumerate() {
            if res.u8(group + 0x10D)? == NO_PARENT {
                self.group(w, i, &mut left, out)?;
            }
        }
        let flags = res.u8(ROOT + 0x1F7)?;
        let name = |bit: u8| FLAGS.iter().find(|(b, _)| *b == bit).map_or_else(|| format!("f{bit}"), |f| f.1.into());
        let set: String = (0..8).filter(|bit| flags >> bit & 1 != 0).map(|bit| format!(" {}", name(bit))).collect();
        w.line(format!("flags{set}"));
        Ok(())
    }

    /// Group `index` with its children and the groups below it; `left` of the
    /// file's groups are not written yet.
    fn group(
        &self,
        w: &mut Writer,
        index: usize,
        left: &mut usize,
        out: &mut Vec<ExportedFile>,
    ) -> Result<(), ResourceError> {
        *left = left.checked_sub(1).ok_or_else(|| bad("the fragment's groups are no tree"))?;
        let res = self.res;
        let group = *self.groups.get(index).ok_or_else(|| bad("a group of the fragment is missing"))?;
        w.line(format!("group {}", self.group_name(group)?));
        w.open();
        for (name, value) in GROUP.iter().zip(floats::<13>(res, group + 0xD0)?) {
            w.line(format!("{name} {}", num(value)));
        }
        w.line(format!("disappearsWhenDead {}", res.u8(group + 0x113)?));
        for (name, value) in ["minDamageForce", "damageHealth"].iter().zip(floats::<2>(res, group + 0x114)?) {
            w.line(format!("{name} {}", num(value)));
        }
        let range = |first: u64, count: u64| -> Result<std::ops::Range<usize>, ResourceError> {
            let first = usize::from(res.u8(group + first)?);
            Ok(first..first + usize::from(res.u8(group + count)?))
        };
        for i in range(0x10E, 0x10F)? {
            self.child(w, i, out)?;
        }
        for i in range(0x10C, 0x110)? {
            self.group(w, i, left, out)?;
        }
        w.close();
        Ok(())
    }

    fn child(&self, w: &mut Writer, i: usize, out: &mut Vec<ExportedFile>) -> Result<(), ResourceError> {
        let child = *self.children.get(i).ok_or_else(|| bad("a child of the fragment is missing"))?;
        let mut line = "child".to_owned();
        for d in self.drawables(i)? {
            line.push(' ');
            match d {
                Some(d) => {
                    line.push_str(&format!("{}\\{}.child", self.stem, d.name));
                    self.child_file(&d, out)?;
                }
                None => line.push_str("null"),
            }
        }
        w.line(line);
        w.open();
        for (name, value) in ["pristineMass", "damagedMass"].iter().zip(floats::<2>(self.res, child + 0x04)?) {
            w.line(format!("{name} {}", num(value)));
        }
        matrix(w, self.res, "f50 [Temporarily|Unknown]", child + 0x50)?;
        w.close();
        Ok(())
    }

    fn child_file(&self, d: &ChildDrawable, out: &mut Vec<ExportedFile>) -> Result<(), ResourceError> {
        let mut w = version(112, 2);
        w.line("drawable");
        w.open();
        let files = Files { base: self.stem, dir: &d.name, stem: &d.name };
        drawable(&mut w, self.res, (d.root, d.place), &files, out)?;
        w.close();
        matrix(&mut w, self.res, "boundTransform", d.root + 0x80)?;
        w.line("bound");
        w.open();
        bound::write(&mut w, self.res, ptr(self.res, d.root + 0xC0)?, 0)?;
        w.close();
        out.push(finish(format!("{}/{}.child", self.stem, d.name), w));
        Ok(())
    }
}

pub(super) fn export(res: &Resource, stem: &str) -> Result<Vec<ExportedFile>, ResourceError> {
    let f = Fragment::read(res, stem)?;
    let mut out = Vec::new();
    let mut w = version(112, 2);
    w.line("fragments");
    w.open();
    f.physics(&mut w, &mut out)?;
    w.close();
    let files = Files { base: "", dir: stem, stem };
    let main = ptr(res, ROOT + 0xB4)?;
    if valid(res, main) {
        w.line("drawable");
        w.open();
        drawable(&mut w, res, (main, Some(Place::Main)), &files, &mut out)?;
        w.close();
    }
    let matrices = ptr(res, ROOT + 0xF8)?;
    if valid(res, matrices) {
        w.line("f8 [Temporarily|Unknown]");
        w.open();
        for i in 0..f.children.len() as u64 {
            matrix(&mut w, res, &i.to_string(), matrices + i * 64)?;
        }
        w.close();
    }
    lights(&mut w, res, ROOT + LIGHTS_FRAGMENT, &files, &mut out)?;
    out.push(finish(format!("{stem}.oft"), w));
    Ok(out)
}

/// The drawables of a fragment's children, as an export names them.
pub fn child_drawables(res: &Resource) -> Result<Vec<ChildDrawable>, ResourceError> {
    let f = Fragment::read(res, "")?;
    let all: Vec<_> = (0..f.children.len()).map(|i| f.drawables(i)).collect::<Result<_, _>>()?;
    Ok(all.into_iter().flatten().flatten().collect())
}
