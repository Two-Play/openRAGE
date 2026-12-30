//! The fragments (`.yft`) of Red Dead Redemption 2: the body, its cloth and
//! the children with meshes of their own.

use rage_resource::{Resource, ResourceError};

use super::{Drawable, Fragment, FragmentChild, Gen, Skeleton, bad, read_drawable_gen, read_skeleton_gen};

/// A Red Dead Redemption 2 `.yft`: its main drawable (at `0x20` of the
/// fragment; found among the root's pointers if not) and the children with
/// meshes of their own (wheels, see [`read_fragment_children_rdr2`]).
pub fn parse_fragment_rdr2(res: &Resource) -> Result<Fragment, ResourceError> {
    let body = read_drawable_gen(res, fragment_drawable_rdr2(res)?, Gen::Rdr2)?;
    // Cloth and children are optional extras, as in GTA V.
    let (cloth_ptrs, cloths) = read_cloths_rdr2(res, &body).unwrap_or_default();
    let children = read_fragment_children_rdr2(res, &body, &cloth_ptrs).unwrap_or_default();
    Ok(Fragment { drawable: body, children, cloths })
}

/// The cloth of an RDR2 fragment (flags, straps, awnings), in its rest pose:
/// a list at `0x48` of the fragment (16-byte entries, `u16` count at
/// `0x50`), each cloth with its drawable at `0x18`. A cloth drawable without
/// shaders of its own uses the body's. Returns the drawables' addresses too
/// (a cloth's drawable can also be a child of the physics LOD).
fn read_cloths_rdr2(res: &Resource, body: &Drawable) -> Result<(Vec<u64>, Vec<Drawable>), ResourceError> {
    let list = res.u64(Resource::ROOT + 0x48)?;
    if !in_system_block(list) {
        return Ok(Default::default());
    }
    let (mut ptrs, mut out) = (Vec::new(), Vec::new());
    for i in 0..res.u16(Resource::ROOT + 0x50)?.min(64) as u64 {
        let ptr = cloth_drawable_pointer(res, list + i * 16)?;
        if !in_system_block(ptr) || ptrs.contains(&ptr) {
            continue;
        }
        let drawable = cloth_drawable(res, ptr, body)?;
        ptrs.push(ptr);
        if !drawable.meshes.is_empty() {
            out.push(drawable);
        }
    }
    Ok((ptrs, out))
}

/// Whether the drawable at `drawable` is the one of a cloth of the fragment. In
/// some fragments (flags, awnings, tents) that is the main drawable itself.
pub(crate) fn is_cloth_drawable_rdr2(res: &Resource, drawable: u64) -> Result<bool, ResourceError> {
    let list = res.u64(Resource::ROOT + 0x48)?;
    if !in_system_block(list) {
        return Ok(false);
    }
    for i in 0..res.u16(Resource::ROOT + 0x50)?.min(64) as u64 {
        if cloth_drawable_pointer(res, list + i * 16)? == drawable {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The addresses of the main drawable and of the cloths': those that can have shaders, and textures with them.
pub(super) fn drawables_with_shaders(res: &Resource) -> Result<Vec<u64>, ResourceError> {
    let mut out = vec![fragment_drawable_rdr2(res)?];
    let list = res.u64(Resource::ROOT + 0x48)?;
    if in_system_block(list) {
        for i in 0..u64::from(res.u16(Resource::ROOT + 0x50)?.min(64)) {
            let drawable = cloth_drawable_pointer(res, list + i * 16)?;
            if in_system_block(drawable) && !out.contains(&drawable) {
                out.push(drawable);
            }
        }
    }
    Ok(out)
}

/// Whether an address lies in the resource's system block.
fn in_system_block(p: u64) -> bool {
    (0x5000_0000..0x6000_0000).contains(&p)
}

/// The address of the drawable of the cloth listed at `entry`; 0 when the entry names no cloth.
fn cloth_drawable_pointer(res: &Resource, entry: u64) -> Result<u64, ResourceError> {
    let cloth = res.u64(entry)?;
    if in_system_block(cloth) { res.u64(cloth + 0x18) } else { Ok(0) }
}

/// A cloth's drawable, with the body's shaders when it has none of its own.
fn cloth_drawable(res: &Resource, ptr: u64, body: &Drawable) -> Result<Drawable, ResourceError> {
    let mut drawable = read_drawable_gen(res, ptr, Gen::Rdr2)?;
    if drawable.shaders.is_empty() {
        drawable.shaders = body.shaders.clone();
    }
    Ok(drawable)
}

/// Only the skeleton of an RDR2 `.yft` (much faster than reading the meshes).
pub fn fragment_skeleton_rdr2(res: &Resource) -> Result<Option<Skeleton>, ResourceError> {
    let skeleton = res.u64(fragment_drawable_rdr2(res)? + 0x18)?;
    Ok(if skeleton != 0 { Some(read_skeleton_gen(res, skeleton, Gen::Rdr2)?) } else { None })
}

/// The main drawable of an RDR2 fragment: at `0x20`, else the first of the
/// root's pointers that looks like one.
pub(crate) fn fragment_drawable_rdr2(res: &Resource) -> Result<u64, ResourceError> {
    let root = Resource::ROOT;
    let looks_like_drawable = |p: u64| -> bool {
        let ok = |q: u64| (0x5000_0000..0x6000_0000).contains(&q);
        ok(p)
            && res.u64(p + 0x10).is_ok_and(ok)
            && res.u64(p + 0x50).is_ok_and(|lod| {
                ok(lod) && res.u64(lod).is_ok_and(ok) && res.u16(lod + 8).is_ok_and(|n| n > 0 && n < 64)
            })
    };
    let candidates = std::iter::once(0x20).chain((0..0xC0).step_by(8));
    let found = candidates.filter_map(|o| res.u64(root + o).ok()).find(|&p| looks_like_drawable(p));
    // A fragment that is all cloth (a strap): the body has shaders and a
    // skeleton but no meshes of its own.
    let ok = |q: u64| (0x5000_0000..0x6000_0000).contains(&q);
    let body_of_cloth = || {
        let p = res.u64(root + 0x20).ok().filter(|&p| ok(p))?;
        (res.u64(p + 0x10).is_ok_and(ok) && res.u64(root + 0x48).is_ok_and(ok)).then_some(p)
    };
    found.or_else(body_of_cloth).ok_or_else(|| bad("fragment without a drawable"))
}

/// The children of an RDR2 fragment that have meshes. The physics LOD group
/// is at `0x90` of the fragment, its first LOD at `0x10`. Unlike GTA V's, a
/// child is a drawable itself (list at `0x118` of the LOD, `u8` count at
/// `0x146`) without a shader group: its meshes use the body's shaders. Its
/// bone is named by its group (group of each child: `u16` list at `0x110`;
/// groups at `0xC8`, with the parent group at `+0x06` and the name at
/// `+0x4F`), and a group without a bone of that name sits on its parent's.
fn read_fragment_children_rdr2(
    res: &Resource,
    body: &Drawable,
    cloths: &[u64],
) -> Result<Vec<FragmentChild>, ResourceError> {
    let Some(lod) = Rdr2ChildLod::read(res, body.skeleton.as_ref())? else { return Ok(Vec::new()) };
    let mut seen = cloths.to_vec();
    let mut out = Vec::new();
    for i in 0..lod.count {
        let ptr = res.u64(lod.list + i * 8)?;
        if !is_rdr2_pointer(ptr) || seen.contains(&ptr) {
            continue;
        }
        seen.push(ptr);
        if let Some(child) = lod.read_child(body, i, ptr)? {
            out.push(child);
        }
    }
    Ok(out)
}

/// Whether `p` points into the system part of an RDR2 resource.
fn is_rdr2_pointer(p: u64) -> bool {
    (0x5000_0000..0x6000_0000).contains(&p)
}

/// The first physics LOD of an RDR2 fragment: its drawables and the groups that name their bones.
struct Rdr2ChildLod<'a> {
    res: &'a Resource,
    skeleton: Option<&'a Skeleton>,
    groups: u64,
    group_count: u64,
    group_of: u64,
    list: u64,
    count: u64,
}

impl<'a> Rdr2ChildLod<'a> {
    /// The first LOD of the physics LOD group; `None` if the fragment has none.
    fn first_lod(res: &Resource) -> Result<Option<u64>, ResourceError> {
        let group = res.u64(Resource::ROOT + 0x90)?;
        if !is_rdr2_pointer(group) {
            return Ok(None);
        }
        Ok((0..3).map(|i| res.u64(group + 0x10 + i * 8)).find_map(|p| p.ok().filter(|&p| is_rdr2_pointer(p))))
    }

    /// The groups and drawables lists of the LOD at `lod`.
    fn at(res: &'a Resource, skeleton: Option<&'a Skeleton>, lod: u64) -> Result<Self, ResourceError> {
        let (groups, group_of, list) = (res.u64(lod + 0xC8)?, res.u64(lod + 0x110)?, res.u64(lod + 0x118)?);
        let (group_count, count) = (res.u8(lod + 0x140)? as u64, res.u8(lod + 0x146)? as u64);
        Ok(Self { res, skeleton, groups, group_count, group_of, list, count })
    }

    /// `None` if the fragment has no such LOD or its lists do not point into the resource.
    fn read(res: &'a Resource, skeleton: Option<&'a Skeleton>) -> Result<Option<Self>, ResourceError> {
        let Some(lod) = Self::first_lod(res)? else { return Ok(None) };
        let this = Self::at(res, skeleton, lod)?;
        let lists = [this.groups, this.group_of, this.list];
        Ok(lists.into_iter().all(is_rdr2_pointer).then_some(this))
    }

    /// The bone of group `g`: by its name, else its parent's (at most 64 steps up).
    fn bone_of(&self, mut g: u64) -> Option<u16> {
        let skeleton = self.skeleton?;
        for _ in 0..64 {
            if g >= self.group_count {
                return None;
            }
            let at = self.res.u64(self.groups + g * 8).ok().filter(|&p| is_rdr2_pointer(p))?;
            let name = self.res.string(at + 0x4F).ok()?;
            if let Some(b) = skeleton.find_name(&name) {
                return Some(skeleton.bones[b].tag);
            }
            g = self.res.u8(at + 0x06).ok().filter(|&p| p != 0xFF)? as u64;
        }
        None
    }

    /// Child `i`, whose drawable is at `ptr`; `None` if it has no meshes.
    fn read_child(&self, body: &Drawable, i: u64, ptr: u64) -> Result<Option<FragmentChild>, ResourceError> {
        let mut drawable = read_drawable_gen(self.res, ptr, Gen::Rdr2)?;
        if drawable.meshes.is_empty() {
            return Ok(None);
        }
        if drawable.shaders.is_empty() {
            drawable.shaders = body.shaders.clone();
        }
        let g = self.res.u16(self.group_of + i * 2)? as u64;
        let first_bone = || self.skeleton.and_then(|s| s.bones.first()).map(|b| b.tag);
        let bone_tag = self.bone_of(g).or_else(first_bone).unwrap_or(0);
        Ok(Some(FragmentChild { bone_tag, drawable }))
    }
}
