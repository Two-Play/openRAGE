//! OBJ models into GTA IV's (`.wdr`, `.wdd`, `.wft`).

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result, bail};
use rage_formats::texture::Texture;
use rage_formats::wbn_write::{self as c, Which};
use rage_formats::wdr_write::{self as w, Part};
use rage_formats::ydr_write::{NewMesh, Place};
use rage_resource::Resource;

use super::{Bones, ImportOptions, ObjMesh, Target, Weights, find_name, parts_of, skin};

/// Whether `vpath` names a GTA IV model.
pub fn is_model(vpath: &str) -> bool {
    let lower = vpath.to_ascii_lowercase();
    [".wdr", ".wdd", ".wft"].iter().any(|e| lower.ends_with(e))
}

/// A written model and where its parts went.
pub struct Imported {
    /// The RSC5 file.
    pub file: Vec<u8>,
    pub targets: Vec<Target>,
    /// Parts of a `.wdd` model named after none of its drawables (left out).
    pub unplaced: Vec<String>,
    /// Detail levels given for the first place written.
    pub levels: usize,
    /// Pieces with fewer detail levels in the game than given: they got the
    /// closest ones only.
    pub fewer_levels: Vec<String>,
    /// Textures the model's texture dictionary (`.wtd`) has to contain: a
    /// `.wdd` or `.wft` has none of its own.
    pub outside: Vec<Texture>,
}

/// The place's target, with its bones (vehicles). Where the meshes do not
/// say, bones and weights come from the original's nearest vertex, as the
/// writer takes everything else an OBJ file has no place for.
fn target(template: &Resource, place: Place, names: Vec<String>) -> Result<Target> {
    let owner = if matches!(place, Place::Child(_)) { Place::Main } else { place };
    let mut t = Target::new(place, names, w::usable_shaders_at(template, place)?)
        .with_shader_info(w::shader_infos_at(template, place)?)
        .with_shaders(&w::read_at(template, owner)?.shaders);
    let pieces = w::rigid_pieces_at(template, place)?;
    if !pieces.is_empty() {
        let skeleton = w::read_at(template, place)?.skeleton.unwrap_or_default();
        t.rig = Some(skin::Rig { skeleton, nearest: None, slots: None, cloth: Vec::new() });
        return Ok(t.with_bones(Bones::of_pieces(&pieces)));
    }
    if !w::is_skinned_at(template, place)? {
        return Ok(t);
    }
    let original = w::read_at(template, place)?;
    let skeleton = original.skeleton.unwrap_or_default();
    let nearest = Weights::from_meshes(&original.meshes);
    t.rig = Some(skin::Rig { skeleton: skeleton.clone(), nearest, slots: None, cloth: Vec::new() });
    if place != Place::Main {
        return Ok(t);
    }
    let names: Vec<String> = skeleton.bones.iter().map(|b| b.name.clone()).collect();
    if !Bones::is_vehicle(&names) {
        return Ok(t);
    }
    let own = bones_with_own_models(template, &names);
    Ok(t.with_bones(Bones::new(names).with_own_models(own)))
}

/// The bones whose meshes the fragment's pieces have: the body must not draw
/// them too. A vehicle's wheel is drawn on every wheel bone.
fn bones_with_own_models(template: &Resource, bones: &[String]) -> Vec<String> {
    let mut own: Vec<String> = w::child_models(template).into_iter().map(|c| c.bone).collect();
    let wheel = |n: &str| n.to_ascii_lowercase().starts_with("wheel_");
    if own.iter().any(|n| wheel(n)) {
        own.extend(bones.iter().filter(|b| wheel(b)).cloned());
    }
    own
}

/// The texture dictionary (its virtual path) the model at `vpath` takes its
/// textures from: the one named after it next to it, else the one the game's
/// `.ide` files give it. Those list the drawables of a `.wdd`, not the file:
/// `drawables` are the name hashes of the changed ones, which must agree.
pub fn texture_dictionary(game_dir: &Path, vpath: &str, drawables: &[u32]) -> Option<String> {
    let (folder, name) = vpath.trim_matches('/').rsplit_once('/')?;
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    let beside = format!("{folder}/{stem}.wtd");
    if rage_mods::resolve(game_dir, &beside, None).is_ok() {
        return Some(beside);
    }
    let index = crate::gta4::texture_index(game_dir);
    let of = |model: &str| index.dictionaries_for(model).into_iter().next();
    let dictionary = of(stem).or_else(|| {
        let mut all: Vec<String> = drawables.iter().map(|&h| of(&index.model_name(h)?)).collect::<Option<_>>()?;
        all.sort();
        all.dedup();
        (all.len() == 1).then(|| all.remove(0))
    })?;
    // An episode's own files (`TLAD/…`) before the base game's.
    let prefer = game_dir.join(folder.split('/').next().unwrap_or(folder));
    let archive = index.archives_of(&dictionary, &prefer).into_iter().next()?;
    let archive = archive.strip_prefix(game_dir).ok()?.to_string_lossy().replace('\\', "/");
    // A changed archive in the update folder is the same file to the game.
    let overlay = format!("{}/", rage_mods::overlay::folder_name(game_dir));
    let archive = archive.strip_prefix(&overlay).unwrap_or(&archive);
    Some(format!("{archive}/{dictionary}.wtd"))
}

/// The name hashes of the drawables that got meshes (`.wdd`).
pub fn changed_drawables(template: &Resource, targets: &[Target]) -> Vec<u32> {
    let hashes = w::entry_hashes(template).unwrap_or_default();
    let changed = targets.iter().filter(|t| !t.materials.is_empty());
    changed.filter_map(|t| if let Place::Entry(i) = t.place { hashes.get(i).copied() } else { None }).collect()
}

/// The places of the model at `vpath` parts can go to, and the one parts
/// named after none go to: a drawable or a fragment's body, with its pieces
/// (a vehicle's wheel: parts named after its bone); the drawables of a
/// `.wdd` (`drawable`: the default).
pub fn targets_of(template: &Resource, vpath: &str, drawable: Option<&str>) -> Result<(Vec<Target>, Option<usize>)> {
    let lower = vpath.to_ascii_lowercase();
    if lower.ends_with(".wdd") {
        return entries(template, &lower, drawable);
    }
    if drawable.is_some() {
        bail!("--drawable is for drawable dictionaries (.wdd)");
    }
    let mut targets = vec![target(template, Place::Main, Vec::new())?];
    let children = w::child_models(template);
    let all: Vec<String> = children.iter().map(|c| c.bone.clone()).collect();
    for (i, child) in children.into_iter().enumerate() {
        // The child's own name, and those of further pieces in its model.
        let mut names = vec![child.bone];
        let pieces = w::rigid_pieces_at(template, Place::Child(i)).unwrap_or_default();
        names.extend(pieces.into_iter().map(|(_, n)| n).filter(|n| !all.contains(n)));
        // Children the writer cannot fill keep their models.
        match target(template, Place::Child(i), names.clone()) {
            Ok(t) if !t.shaders.is_empty() => targets.push(t.in_bone_space(&child.transform)),
            // Its meshes must not end up in the body either.
            _ => targets[0].not_here.extend(names),
        }
    }
    // Some fragments only have pieces.
    if targets[0].shaders.is_empty() {
        targets.remove(0);
        return Ok((targets, None));
    }
    Ok((targets, Some(0)))
}

fn entries(template: &Resource, lower: &str, drawable: Option<&str>) -> Result<(Vec<Target>, Option<usize>)> {
    let stem = lower.rsplit('/').next().unwrap_or(lower).trim_end_matches(".wdd");
    let hashes = w::entry_hashes(template)?;
    let names = crate::models::dictionary_names(stem, &hashes);
    let by_hash = |d: &str| hashes.iter().position(|h| *h == rage_core::hash::joaat(d));
    let default = match drawable {
        None => None,
        Some(d) => Some(
            find_name(&names, d)
                .or_else(|| by_hash(d))
                .or_else(|| d.parse::<usize>().ok().filter(|&i| i < names.len()))
                .with_context(|| format!("{lower} has no drawable {d:?}; it has {}", names.join(", ")))?,
        ),
    };
    let target = |(i, name)| target(template, Place::Entry(i), vec![name]);
    Ok((names.into_iter().enumerate().map(target).collect::<Result<_>>()?, default))
}

/// Adds the part names whose hash is a drawable's: map models are only known by it.
fn name_by_hash(template: &Resource, targets: &mut [Target], levels: &[Vec<ObjMesh>]) -> Result<()> {
    let hashes = w::entry_hashes(template)?;
    for part in levels.iter().flatten().flat_map(|m| &m.part_names) {
        if let Some(i) = hashes.iter().position(|h| *h == rage_core::hash::joaat(part)) {
            targets[i].names.push(part.clone());
        }
    }
    Ok(())
}

/// Writes OBJ meshes (one list per detail level) into the model `template`
/// at `vpath`, whose RSC5 header has `flags`: every part to its place
/// ([`targets_of`]), checked to read back.
pub fn import(
    (template, flags): (&Resource, u32),
    vpath: &str,
    levels: Vec<Vec<ObjMesh>>,
    textures: &HashMap<String, Texture>,
    options: ImportOptions,
) -> Result<Imported> {
    let (mut targets, default) = targets_of(template, vpath, options.drawable)?;
    if is_dictionary(vpath) {
        name_by_hash(template, &mut targets, &levels)?;
    }
    let mut fitter = options.fitter((targets, default), textures)?;
    let fitted: Vec<Vec<Vec<NewMesh>>> = levels.into_iter().map(|l| fitter.level(l)).collect();
    if !fitter.unusable.is_empty() {
        bail!("materials {}: no such shader can be used there", fitter.unusable.join(", "));
    }
    if default.is_none() && !fitter.unplaced.is_empty() && !is_dictionary(vpath) {
        let pieces: Vec<&str> = fitter.targets().iter().flat_map(|t| &t.names).map(String::as_str).collect();
        bail!(
            "parts {}: this model only has pieces; name each part after the one it replaces ({})",
            fitter.unplaced.join(", "),
            pieces.join(", ")
        );
    }
    let mut parts = parts_of(&fitter, &fitted)?;
    let mut fewer_levels = Vec::new();
    for (place, levels, _) in &mut parts {
        let room = w::levels_at(template, *place)?;
        if matches!(place, Place::Child(_)) && levels.len() > room {
            levels.truncate(room);
            let names = fitter.targets().iter().filter(|t| t.place == *place).flat_map(|t| t.names.clone());
            fewer_levels.extend(names);
        }
    }
    let lods: Vec<Vec<&[NewMesh]>> = parts.iter().map(|(_, l, _)| l.iter().map(Vec::as_slice).collect()).collect();
    let write: Vec<Part> = parts
        .iter()
        .zip(&lods)
        .map(|((place, _, materials), l)| Part { place: *place, lods: l, materials: Some(materials) })
        .collect();
    let written = w::replace_parts(template, flags, &write)?;
    // What the game gets must read back.
    let back = Resource::from_rsc5(&written.file)?;
    for (place, levels, _) in &parts {
        let read = w::read_at(&back, *place).with_context(|| format!("{place:?} does not read back"))?;
        let triangles: usize = levels[0].iter().map(|m| m.indices.len() / 3).sum();
        if read.triangle_count() != triangles {
            bail!("{place:?} reads back with {} triangles instead of {triangles}", read.triangle_count());
        }
    }
    let levels = parts.first().map_or(0, |(_, l, _)| l.len());
    let unplaced = std::mem::take(&mut fitter.unplaced);
    let (file, outside) = (written.file, written.outside);
    Ok(Imported { file, targets: fitter.into_targets(), unplaced, levels, fewer_levels, outside })
}

fn is_dictionary(vpath: &str) -> bool {
    vpath.to_ascii_lowercase().ends_with(".wdd")
}

/// Whether `vpath` names a GTA IV collision file.
pub fn is_collision(vpath: &str) -> bool {
    let lower = vpath.to_ascii_lowercase();
    lower.ends_with(".wbn") || lower.ends_with(".wbd")
}

/// A written collision.
pub struct ImportedCollision {
    /// The RSC5 file.
    pub file: Vec<u8>,
    /// Each OBJ material and the game's collision material it got (none: that
    /// of the original's nearest surface).
    pub materials: Vec<(String, Option<String>)>,
    /// Bounds and triangles of the new collision.
    pub bounds: usize,
    pub triangles: usize,
}

/// The place of the bound called `name`: its model's name or hash (`0x…`); the
/// further shapes of one are `name#2`, `name#3` ….
fn entry_named(hashes: &[u32], name: &str) -> Option<usize> {
    let name = name.split('#').next().unwrap_or(name);
    let hash = rage_core::hash::joaat(name);
    // An export calls one whose name is not known by the eight digits of its hash.
    let digits = name.strip_prefix("0x").or(Some(name).filter(|n| n.len() == 8));
    let hex = digits.and_then(|h| u32::from_str_radix(h, 16).ok());
    hashes.iter().position(|h| *h == hash).or_else(|| hashes.iter().position(|h| Some(*h) == hex))
}

/// Which bounds of a `.wbd` get which meshes: objects named after a bound, as
/// an export has them, go to it, the others to `bound` (a name, hash or index)
/// or to the only one.
fn collision_entries(hashes: &[u32], meshes: &[ObjMesh], bound: Option<&str>) -> Result<Vec<(usize, Vec<ObjMesh>)>> {
    let by_index = |name: &str| name.parse::<usize>().ok().filter(|&i| i < hashes.len());
    let default = match bound {
        Some(name) => {
            let found = entry_named(hashes, name).or_else(|| by_index(name));
            Some(found.with_context(|| format!("the dictionary has no collision {name:?}"))?)
        }
        None => (hashes.len() == 1).then_some(0),
    };
    let mut out: Vec<(usize, Vec<ObjMesh>)> = Vec::new();
    for (name, object) in objects(meshes) {
        let Some(i) = entry_named(hashes, &name).or(default) else {
            bail!(
                "this dictionary has {} collisions, and the object {name:?} is named after none of them: say which \
                 one it is with --drawable (model name or index)",
                hashes.len()
            );
        };
        match out.iter_mut().find(|(entry, _)| *entry == i) {
            Some((_, o)) => o.extend(object),
            None => out.push((i, object)),
        }
    }
    Ok(out)
}

/// Writes OBJ meshes as the collision of a `.wbn`, or as those of a `.wbd`
/// that the objects are named after, or as the one that `bound` names: for a
/// thing that moves, one shape per OBJ object. `names` are the game's
/// collision materials by type.
pub fn import_collision(
    template: (&Resource, u32),
    vpath: &str,
    meshes: &[ObjMesh],
    names: &[String],
    bound: Option<&str>,
) -> Result<ImportedCollision> {
    if vpath.to_ascii_lowercase().ends_with(".wbd") {
        return import_entries(template, meshes, names, bound);
    }
    if bound.is_some() {
        bail!("--drawable is for dictionaries (.wbd, .wdd)");
    }
    let (mesh, materials) = super::collision_mesh(meshes, names);
    let file = c::replace_collision(template.0, template.1, Which::File, &mesh)?;
    let written = c::check_written(&Resource::from_rsc5(&file)?, Which::File).context("the written collision")?;
    Ok(ImportedCollision { file, materials, bounds: written.bounds, triangles: written.triangles })
}

/// Replaces bounds of a `.wbd`, one after the other.
fn import_entries(
    (template, flags): (&Resource, u32),
    meshes: &[ObjMesh],
    names: &[String],
    bound: Option<&str>,
) -> Result<ImportedCollision> {
    let entries = collision_entries(&c::entry_hashes(template)?, meshes, bound)?;
    let mut out = ImportedCollision { file: Vec::new(), materials: Vec::new(), bounds: 0, triangles: 0 };
    let mut last: Option<(Resource, u32)> = None;
    for (i, meshes) in &entries {
        let (template, flags) = last.as_ref().map_or((template, flags), |(res, flags)| (res, *flags));
        let (mesh, materials) = super::collision_mesh(meshes, names);
        out.file = if c::can_replace(template, Which::Entry(*i)) {
            c::replace_collision(template, flags, Which::Entry(*i), &mesh)?
        } else {
            let shapes: Vec<_> = objects(meshes).iter().map(|(_, o)| super::collision_mesh(o, names).0).collect();
            c::replace_shapes(template, flags, *i, &shapes)?
        };
        let new = materials.into_iter().filter(|m| !out.materials.contains(m)).collect::<Vec<_>>();
        out.materials.extend(new);
        let header = out.file.get(8..12).and_then(|b| b.try_into().ok()).context("the written file has no header")?;
        last = Some((Resource::from_rsc5(&out.file)?, u32::from_le_bytes(header)));
    }
    let written = last.context("no collision was given")?.0;
    for (i, _) in &entries {
        let check = c::check_written(&written, Which::Entry(*i)).context("the written collision")?;
        out.bounds += check.bounds;
        out.triangles += check.triangles;
    }
    Ok(out)
}

/// The meshes of each OBJ object with its name, in the order they first appear.
/// [`ObjMesh`]es are one per material and can belong to several objects.
fn objects(meshes: &[ObjMesh]) -> Vec<(String, Vec<ObjMesh>)> {
    let mut out: Vec<(String, Vec<ObjMesh>)> = Vec::new();
    for m in meshes {
        let part = |corner: u32| m.parts.get(corner as usize).copied().unwrap_or(0);
        let mut used: Vec<u16> = Vec::new();
        for t in m.indices.as_chunks::<3>().0 {
            if !used.contains(&part(t[0])) {
                used.push(part(t[0]));
            }
        }
        for p in used {
            let of_part = m.indices.as_chunks::<3>().0.iter().filter(|t| part(t[0]) == p);
            let mesh = ObjMesh { indices: of_part.flatten().copied().collect(), ..m.clone() };
            let name = m.part_names.get(usize::from(p)).cloned().unwrap_or_default();
            match out.iter_mut().find(|(n, _)| *n == name) {
                Some((_, o)) => o.push(mesh),
                None => out.push((name, vec![mesh])),
            }
        }
    }
    out
}

/// The names of the parts of a fragment's collision that can be replaced:
/// their bones'; the second one on a bone is `name#2`.
pub fn collision_parts(template: &Resource) -> Result<Vec<(usize, String)>> {
    let skeleton = w::read_at(template, Place::Main)?.skeleton.unwrap_or_default();
    let mut on_bone: HashMap<usize, usize> = HashMap::new();
    let mut out = Vec::new();
    for (i, part) in c::fragment_parts(template)?.into_iter().enumerate() {
        let before = on_bone.entry(part.bone).or_default();
        *before += 1;
        let bone = skeleton.bones.get(part.bone).map_or_else(|| format!("part_{}", part.bone), |b| b.name.clone());
        if part.replaceable {
            out.push((i, if *before > 1 { format!("{bone}#{before}") } else { bone }));
        }
    }
    Ok(out)
}

/// Writes OBJ meshes as parts of a fragment's (`.wft`) collision: an object
/// named like one of [`collision_parts`] replaces it, the others stay.
pub fn import_fragment_collision(
    (template, flags): (&Resource, u32),
    meshes: &[ObjMesh],
    names: &[String],
) -> Result<ImportedCollision> {
    let parts = collision_parts(template)?;
    let all = || parts.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>().join(", ");
    let mut shapes: Vec<(usize, Vec<ObjMesh>)> = Vec::new();
    for (name, object) in objects(meshes) {
        let Some(&(i, _)) = parts.iter().find(|(_, part)| part.eq_ignore_ascii_case(&name)) else {
            bail!("the collision's object {name:?} is named after no part of the original's, which are {}", all());
        };
        match shapes.iter_mut().find(|(part, _)| *part == i) {
            Some((_, o)) => o.extend(object),
            None => shapes.push((i, object)),
        }
    }
    let materials = super::collision_mesh(meshes, names).1;
    let shapes: Vec<_> = shapes.into_iter().map(|(i, o)| (i, super::collision_mesh(&o, names).0)).collect();
    let file = c::replace_fragment_parts(template, flags, &shapes)?;
    let back = Resource::from_rsc5(&file)?;
    let mut triangles = 0;
    for (i, _) in &shapes {
        triangles += c::check_written(&back, Which::Part(*i)).context("the written collision")?.triangles;
    }
    Ok(ImportedCollision { file, materials, bounds: shapes.len(), triangles })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exported_collisions_go_back_to_the_ones_they_are_named_after() {
        let hashes = [rage_core::hash::joaat("bench"), 0x1234_5678, rage_core::hash::joaat("7")];
        let read = |a: &str, b: &str| {
            super::super::read(&format!(
                "v 0 0 0\nv 1 0 0\nv 0 1 0\nv 0 0 1\no {a}\nusemtl A\nf 1 2 3\no {b}\nf 1 2 4\nf 2 3 4\n"
            ))
            .unwrap()
        };
        let of = |meshes: &[ObjMesh], bound| -> Result<Vec<(usize, usize)>> {
            let count = |(i, o): (usize, Vec<ObjMesh>)| (i, o.iter().map(|m| m.indices.len() / 3).sum());
            Ok(collision_entries(&hashes, meshes, bound)?.into_iter().map(count).collect())
        };
        let whole = read("Bench", "12345678#2");
        assert_eq!(of(&whole, None).unwrap(), [(0, 1), (1, 2)]);
        assert_eq!(of(&whole, Some("2")).unwrap(), [(0, 1), (1, 2)], "named ones keep to theirs");
        let own = read("a", "b");
        assert_eq!(of(&own, Some("bench")).unwrap(), [(0, 3)], "the others are the chosen one");
        assert!(of(&own, None).unwrap_err().to_string().contains("--drawable"));
        assert!(of(&own, Some("table")).is_err());
    }

    #[test]
    fn objects_are_split_where_they_share_a_material() {
        let text =
            "v 0 0 0\nv 1 0 0\nv 0 1 0\nv 0 0 1\no door\nusemtl A\nf 1 2 3\no body\nf 1 2 4\nusemtl B\nf 2 3 4\n";
        let objects = objects(&super::super::read(text).unwrap());
        let found: Vec<(&str, Vec<(&str, usize)>)> = objects
            .iter()
            .map(|(n, o)| (n.as_str(), o.iter().map(|m| (m.material.as_str(), m.indices.len())).collect()))
            .collect();
        assert_eq!(found, [("door", vec![("A", 3)]), ("body", vec![("A", 3), ("B", 3)])]);
        // Corners of other objects do not come along.
        let (mesh, _) = super::super::collision_mesh(&objects[0].1, &[]);
        assert_eq!(mesh.indices.len(), 3);
    }
}
