//! Models into Red Dead Redemption 2's drawables (`.ydr`), drawable dictionaries (`.ydd`: ped parts, clothing)
//! and fragments (`.yft`), and collisions into its `.ybn`.

use std::collections::HashMap;

use anyhow::{Context, Result, bail};
use rage_formats::drawable::{Drawable, Skeleton, parse_fragment_rdr2, parse_ydd_rdr2, parse_ydr_rdr2};
use rage_formats::ybn_write;
use rage_formats::ydr_write::{self as w, NewMesh, Place};
use rage_resource::Resource;

use crate::models::{fit_drawable, is_cloth_shader};

use super::{ImportOptions, ObjMesh, Target, Weights, find_name, parts_of, place, skin};

/// Whether `vpath` names a model that can be written.
pub fn is_model(vpath: &str) -> bool {
    let lower = vpath.to_ascii_lowercase();
    [".ydr", ".ydd", ".yft"].iter().any(|e| lower.ends_with(e))
}

/// A collision file (`.ybn`) as the XML that can be put back in its place.
pub fn collision_xml(res: &Resource) -> Result<String> {
    let bounds = ybn_write::bounds_xml_rdr2(res, Resource::ROOT, "RDR2Bounds")?;
    Ok(format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n{bounds}"))
}

/// A written model and where its parts went.
pub struct Imported {
    pub resource: Resource,
    pub targets: Vec<Target>,
    /// Parts named after none of a dictionary's drawables (left out).
    pub unplaced: Vec<String>,
    /// Detail levels of the first place written.
    pub levels: usize,
}

/// The drawable at `place`.
pub fn read_at(res: &Resource, place: Place) -> Result<Drawable> {
    Ok(match place {
        Place::Entry(i) => {
            parse_ydd_rdr2(res)?.into_iter().nth(i).map(|(_, d)| d).with_context(|| format!("no drawable {i}"))?
        }
        _ if res.version == w::VERSION_YFT_RDR2 => parse_fragment_rdr2(res)?.drawable,
        _ => parse_ydr_rdr2(res)?,
    })
}

/// The names of a dictionary's drawables as the viewer and the exports have them.
pub fn entry_names(template: &Resource, vpath: &str) -> Result<Vec<String>> {
    let name = vpath.rsplit('/').next().unwrap_or(vpath);
    let stem = name.split('.').next().unwrap_or(name);
    let hashes = w::entry_hashes_rdr2(template)?;
    Ok(hashes.iter().enumerate().map(|(i, &h)| crate::models::hashed_label(h, stem, i)).collect())
}

/// The drawable of a dictionary `wanted` names: by name, `0x` hash or index.
fn entry(hashes: &[u32], names: &[String], wanted: &str) -> Option<usize> {
    let hash = wanted.strip_prefix("0x").and_then(|h| u32::from_str_radix(h, 16).ok());
    let hash = hash.unwrap_or_else(|| rage_core::hash::joaat(wanted));
    let by_hash = hashes.iter().position(|&h| h == hash);
    by_hash.or_else(|| find_name(names, wanted)).or_else(|| wanted.parse().ok().filter(|&i| i < hashes.len()))
}

/// The places parts can go to, and the one parts named after none go to. `worn`: the skeleton of the ped a part
/// belongs to.
pub fn targets_of(
    template: &Resource,
    vpath: &str,
    drawable: Option<&str>,
    worn: Option<&Skeleton>,
) -> Result<(Vec<Target>, Option<usize>)> {
    if !vpath.to_ascii_lowercase().ends_with(".ydd") {
        if drawable.is_some() {
            bail!("only a drawable dictionary (.ydd) has several drawables to pick one from");
        }
        let mut body = target(template, Place::Main, Vec::new(), worn)?;
        body.not_here = elsewhere(template);
        return Ok((vec![body], Some(0)));
    }
    let (hashes, names) = (w::entry_hashes_rdr2(template)?, entry_names(template, vpath)?);
    let default = match drawable {
        Some(d) => Some(
            entry(&hashes, &names, d)
                .with_context(|| format!("{vpath} has no drawable {d:?}; it has {}", names.join(", ")))?,
        ),
        None => (hashes.len() == 1).then_some(0),
    };
    let mut targets = Vec::new();
    for (i, name) in names.into_iter().enumerate() {
        let known = rage_formats::names::value(hashes[i]);
        targets.push(target(template, Place::Entry(i), vec![name, known], worn)?);
    }
    Ok((targets, default))
}

/// The meshes a fragment has outside its body (wheels, cloth), which cannot be written: an export has them as
/// parts of their own.
fn elsewhere(template: &Resource) -> Vec<String> {
    let Some(f) = (template.version == w::VERSION_YFT_RDR2).then(|| parse_fragment_rdr2(template).ok()).flatten()
    else {
        return Vec::new();
    };
    let skeleton = f.drawable.skeleton.unwrap_or_default();
    let name = |tag: u16| skeleton.find_tag(tag).map(|b| skeleton.bones[b].name.clone());
    let mut out: Vec<String> =
        f.children.iter().map(|c| name(c.bone_tag).unwrap_or_else(|| format!("part_{:04x}", c.bone_tag))).collect();
    let is_wheel = |n: &str| n.to_ascii_lowercase().starts_with("wheel_");
    if out.iter().any(|n| is_wheel(n)) {
        // The viewer shows a wheel on every wheel bone.
        out.extend(skeleton.bones.iter().map(|b| b.name.clone()).filter(|n| is_wheel(n)));
    }
    if !f.cloths.is_empty() {
        out.push(place::CLOTH.to_owned());
    }
    out
}

fn target(template: &Resource, place: Place, names: Vec<String>, worn: Option<&Skeleton>) -> Result<Target> {
    let usable = w::usable_shaders_rdr2_at(template, place)?;
    let original = read_at(template, place)?;
    let mut t = Target::new(place, names, usable.clone()).with_shaders(&original.shaders);
    let skeleton = original.skeleton.clone().unwrap_or_default();
    let fixed = w::fixed_bones_rdr2_at(template, place)?;
    if !fixed.is_empty() {
        t.stand_on(&fixed, skeleton);
        return Ok(t);
    }
    let mut slots = HashMap::new();
    for shader in usable {
        if let Some(s) = w::bone_slots_rdr2_at(template, place, shader)? {
            slots.insert(shader, s);
        }
    }
    if !slots.is_empty() {
        let skeleton = worn.filter(|w| knows_more(w, &skeleton, slots.values())).cloned().unwrap_or(skeleton);
        let shaders = original.shaders.iter().enumerate();
        let cloth = shaders.filter(|(_, s)| is_cloth_shader(s.name_hash)).map(|(i, _)| i as u16).collect();
        let nearest = by_skeleton(original, &skeleton);
        t.rig = Some(skin::Rig { skeleton, nearest, slots: Some(slots), cloth });
    }
    Ok(t)
}

/// Whether `worn` has bones the meshes are bound to that a part's `own` skeleton lacks: that may hold only the
/// bones the part adds to the ped's (an animal's face). Bones said by number are always those of `own`.
fn knows_more<'a>(worn: &Skeleton, own: &Skeleton, mut slots: impl Iterator<Item = &'a w::BoneSlots> + Clone) -> bool {
    let has = |s: &Skeleton, tag: u16| s.find_tag(tag).is_some();
    slots.clone().all(|s| s.by_tag) && slots.any(|s| s.bones.iter().any(|&t| !has(own, t) && has(worn, t)))
}

/// The original's weights, as bones of `skeleton` (a ped's part names its bones by tag) as an export has them.
fn by_skeleton(mut original: Drawable, skeleton: &Skeleton) -> Option<Weights> {
    let by_tag = original.meshes.iter().any(|m| !m.bone_tags.is_empty());
    original.meshes.retain(|m| m.bone_tags.is_empty() || !skeleton.bones.is_empty());
    if by_tag && !skeleton.bones.is_empty() {
        fit_drawable(&mut original, skeleton);
    }
    Weights::from_meshes(&original.meshes)
}

/// Writes the meshes (one list per detail level) into the model `template` at `vpath`: every part to its
/// place ([`targets_of`]). The shaders and their pictures stay the template's.
pub fn import(template: &Resource, vpath: &str, levels: Vec<Vec<ObjMesh>>, options: ImportOptions) -> Result<Imported> {
    let again = options.skeleton.is_some().then(|| levels.clone());
    let done = import_once(template, vpath, levels, options)?;
    // The file binds vertices to bones the original's meshes do not use (a whole character in place of a shirt):
    // the models get them, too.
    let missing = |t: &&Target| !t.materials.is_empty() && !t.missing_bones.is_empty();
    let Some(levels) = again.filter(|_| done.targets.iter().any(|t| missing(&t))) else { return Ok(done) };
    let mut wider = template.clone();
    for t in done.targets.iter().filter(missing) {
        let tags: Vec<u16> = t.missing_bones.iter().copied().collect();
        wider = w::with_bones_rdr2_at(&wider, t.place, &tags)
            .with_context(|| format!("{}: the file's bones", t.names.first().map_or("the drawable", String::as_str)))?;
    }
    import_once(&wider, vpath, levels, options)
}

fn import_once(
    template: &Resource,
    vpath: &str,
    levels: Vec<Vec<ObjMesh>>,
    options: ImportOptions,
) -> Result<Imported> {
    let textures = HashMap::new();
    let mut fitter = options.fitter(targets_of(template, vpath, options.drawable, options.skeleton)?, &textures)?;
    let fitted: Vec<Vec<Vec<NewMesh>>> = levels.into_iter().map(|l| fitter.level(l)).collect();
    if !fitter.unusable.is_empty() {
        bail!("materials {}: no such shader can be used there", fitter.unusable.join(", "));
    }
    if fitter.targets().iter().all(|t| t.materials.is_empty()) && !fitter.unplaced.is_empty() {
        let names: Vec<&str> = fitter.targets().iter().filter_map(|t| t.names.first()).map(String::as_str).collect();
        bail!(
            "{vpath} has {} drawables: name the parts after them, or pick one (command line: --drawable): {}",
            names.len(),
            names.join(", ")
        );
    }
    let parts = parts_of(&fitter, &fitted)?;
    let mut resource = template.clone();
    for (place, mut lods, materials) in parts.clone() {
        lods.iter_mut().flatten().for_each(|m| m.shader = materials[usize::from(m.shader)].shader);
        let lods: Vec<&[NewMesh]> = lods.iter().map(Vec::as_slice).collect();
        resource = w::replace_lods_rdr2_at(&resource, place, &lods).with_context(|| format!("{place:?}"))?;
    }
    for (place, lods, _) in &parts {
        let read = read_at(&resource, *place).with_context(|| format!("{place:?} does not read back"))?;
        let triangles: usize = lods[0].iter().map(|m| m.indices.len() / 3).sum();
        if read.triangle_count() != triangles {
            bail!("{place:?} reads back with {} triangles instead of {triangles}", read.triangle_count());
        }
    }
    let levels = parts.first().map_or(0, |(_, l, _)| l.len());
    let unplaced = std::mem::take(&mut fitter.unplaced);
    Ok(Imported { resource, targets: fitter.into_targets(), unplaced, levels })
}

/// A ped part is found by its file's name: a dictionary whose single drawable is named like the file `old`
/// takes the name of the new file. Gives whether it did.
pub fn follow_file_name(written: &mut Resource, old: &str, new: &str) -> Result<bool> {
    let hashes = w::entry_hashes_rdr2(written)?;
    if old == new || hashes != [rage_core::hash::joaat(old)] {
        return Ok(false);
    }
    w::rename_entry_rdr2(written, rage_core::hash::joaat(new))?;
    Ok(true)
}

/// A written collision, read back: its bounds checked as the game's own are.
pub fn verify_collision(res: &Resource) -> Result<rage_formats::ybn::Stats> {
    for b in ybn_write::bvh_bounds_rdr2(res) {
        ybn_write::check_bvh_rdr2(res, b).context("the written collision")?;
    }
    let (_, stats) = rage_formats::ybn::parse_rdr2(res).context("the written collision does not read back")?;
    Ok(stats)
}

#[cfg(test)]
mod tests;
