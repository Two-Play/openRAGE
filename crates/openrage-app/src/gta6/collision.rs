//! GTA VI collisions (`.#bn`) from a model file.
//!
//! An export has an object for the triangles of every bound (`bound_0`), and one for the capsules and cylinders among
//! them (`bound_0_shapes`), which is only there to look at. What comes back is described in
//! [`rage_formats::ybn_write::gta6`]: the triangles of the bounds the file has, everything else as it is.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use anyhow::{Context, Result, bail};
use rage_formats::bn6::{SHAPES, part_name};
use rage_formats::ybn_write::gta6::{Triangle, mesh_bounds, with_triangles};

use super::forms::with_resource;
use crate::obj::{self, ObjMesh};

/// Whether `vpath` is a collision of GTA VI.
pub fn is_collision(vpath: &str) -> bool {
    vpath.to_ascii_lowercase().ends_with(".#bn")
}

/// The bound an object is of: `None` for the shapes, which are not read back.
fn bound_of(object: &str, bounds: &[usize]) -> Result<Option<usize>> {
    let name = obj::without_copy_number(object.trim());
    if name.ends_with(SHAPES) {
        return Ok(None);
    }
    if let Some(i) = bounds.iter().copied().find(|&i| name == part_name(i)) {
        return Ok(Some(i));
    }
    match bounds {
        // (An object named after another bound is a mistake even then.)
        [only] if !name.starts_with("bound_") => Ok(Some(*only)),
        _ => {
            let known: Vec<String> = bounds.iter().take(8).map(|&i| part_name(i)).collect();
            let more = if bounds.len() > known.len() { ", …" } else { "" };
            bail!(
                "the object {object:?} is none of this collision: each has to be named after the bound its triangles \
                 go into ({}{more})",
                known.join(", ")
            )
        }
    }
}

/// The triangles of the file by the bound they go into.
fn triangles(meshes: &[ObjMesh], bounds: &[usize]) -> Result<BTreeMap<usize, Vec<Triangle>>> {
    let mut out: BTreeMap<usize, Vec<Triangle>> = BTreeMap::new();
    for m in meshes {
        let material = obj::numbered_material(&m.material).map(|(_, hash)| hash);
        let of_parts = m.part_names.iter().map(|name| bound_of(name, bounds)).collect::<Result<Vec<_>>>()?;
        for t in m.indices.as_chunks::<3>().0 {
            let part = m.parts.get(t[0] as usize).and_then(|&p| of_parts.get(usize::from(p)).copied());
            let Some(bound) = part.map_or_else(|| bound_of("", bounds), Ok)? else { continue };
            let corner = |i: u32| m.positions.get(i as usize).copied().context("a triangle names no vertex");
            let corners = [corner(t[0])?, corner(t[1])?, corner(t[2])?];
            out.entry(bound).or_default().push(Triangle { corners, material });
        }
    }
    Ok(out)
}

/// A collision changed by a model file.
pub struct Changed {
    /// As Extract saves it.
    pub file: Vec<u8>,
    /// What was done, in words.
    pub lines: Vec<String>,
}

/// The collision `original` (as Extract saves it) with the triangles of the model file at `file`.
pub fn with_model(original: &[u8], file: &Path) -> Result<Changed> {
    let read = obj::files::read(file, false, &HashMap::new())?;
    let mut lines = read.notes;
    let changed = with_resource(original, |res| {
        let bounds = mesh_bounds(res)?;
        if bounds.is_empty() {
            bail!("the collision has only simple shapes, no triangles that could be replaced");
        }
        let new = triangles(&read.meshes, &bounds)?;
        if new.is_empty() {
            bail!("the file has no triangles");
        }
        let done = with_triangles(res, &new)?;
        lines.push(format!("{} triangles kept, {} new or moved, {} gone", done.kept, done.new, done.gone));
        let left = bounds.iter().filter(|i| !new.contains_key(i)).count();
        if left > 0 {
            lines.push(format!("{left} bounds are not in the file and stay as they were"));
        }
        Ok(done.file)
    })?;
    Ok(Changed { file: changed.unwrap_or_else(|| original.to_vec()), lines })
}

#[cfg(test)]
mod tests;
