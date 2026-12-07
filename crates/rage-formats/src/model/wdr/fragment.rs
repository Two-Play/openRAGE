//! GTA IV fragments (`.wft`): the main drawable and the children with
//! meshes of their own.

use rage_resource::{Resource, ResourceError};

use super::{name_at, ptr, read_drawable, valid};
use crate::drawable::{Drawable, Fragment, FragmentChild, bad};

/// The name a fragment keeps for itself (`pack:/admiral` → `admiral`).
pub fn fragment_name(res: &Resource) -> Option<String> {
    let n = name_at(res, ptr(res, Resource::ROOT + 0xB0).ok()?)?;
    Some(n.strip_prefix("pack:/").unwrap_or(&n).to_owned())
}

/// The collision bound of a fragment (`0xEC`, usually a composite with one
/// part per breakable or moving piece), read with [`crate::wbn::parse_bound`].
pub fn fragment_bound(res: &Resource) -> Option<u64> {
    let at = ptr(res, Resource::ROOT + 0xEC).ok()?;
    (valid(res, at) && matches!(res.u8(at + 0x04).ok()?, 0 | 1 | 3 | 4 | 10 | 12)).then_some(at)
}

/// A `.wft` file: the main drawable and the children that have meshes of
/// their own (vehicle wheels, …), attached to bones of the main skeleton.
pub fn parse_wft(res: &Resource) -> Result<Fragment, ResourceError> {
    let root = Resource::ROOT;
    let mut fragment = Fragment { drawable: read_wft_main(res)?, ..Default::default() };
    let list = ptr(res, root + 0xD4)?;
    let count = res.u8(root + 0x1F2)? as u64;
    if !valid(res, list) {
        return Ok(fragment);
    }
    for i in 0..count {
        let child = read_wft_child(res, ptr(res, list + i * 4)?, &fragment.drawable)?;
        fragment.children.extend(child);
    }
    Ok(fragment)
}

/// The main drawable of a fragment, with the fragment's name.
fn read_wft_main(res: &Resource) -> Result<Drawable, ResourceError> {
    let main = ptr(res, Resource::ROOT + 0xB4)?;
    if !valid(res, main) {
        return Err(bad("fragment without a drawable"));
    }
    let mut drawable = read_drawable(res, main)?;
    drawable.name = fragment_name(res).unwrap_or_default();
    Ok(drawable)
}

/// The child at `c`, if it has a drawable with meshes; on the bone of `main`'s skeleton it names.
fn read_wft_child(res: &Resource, c: u64, main: &Drawable) -> Result<Option<FragmentChild>, ResourceError> {
    let Some(drawable) = wft_child_drawable(res, c, main)? else { return Ok(None) };
    let bone = res.u16(c + 0x0E)? as usize;
    let tag = main.skeleton.as_ref().and_then(|s| s.bones.get(bone)).map_or(0, |b| b.tag);
    Ok(Some(FragmentChild { bone_tag: tag, drawable }))
}

fn wft_child_drawable(res: &Resource, c: u64, main: &Drawable) -> Result<Option<Drawable>, ResourceError> {
    if !valid(res, c) {
        return Ok(None);
    }
    let d = ptr(res, c + 0x90)?;
    if !valid(res, d) {
        return Ok(None);
    }
    let mut child = read_drawable(res, d)?;
    // Children (wheels) use the main drawable's shaders.
    if !child.meshes.is_empty() && child.shaders.is_empty() {
        child.shaders = main.shaders.clone();
        child.textures = main.textures.clone();
    }
    Ok((!child.meshes.is_empty()).then_some(child))
}
