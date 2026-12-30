//! GTA IV's models and texture dictionaries (`.wdr`, `.wft`, `.wdd`, `.wtd`)
//! as openFormats and back.
//!
//! An import puts what the files change into the game file: meshes, the
//! numbers of the shaders, distances, and the textures inside a `.wdr`. The
//! skeleton, the physics and the lights stay the game file's.

use anyhow::{Context, Result, bail};
use rage_core::hash::joaat;
use rage_formats::math;
use rage_formats::openformats::gta4::{self as of, ReadDrawable, ShaderLine, Value};
use rage_formats::openformats::{ExportedFile, Source, name_of_file_stem};
use rage_formats::texture::Texture;
use rage_formats::wdr_write::{self as w, Part, StoredGeometry, StoredModel, StoredVertex};
use rage_formats::ydr_write::{Blend, NewMaterial, NewMesh, Place, vertex_slot};
use rage_formats::ytd_write::Edit;
use rage_resource::Resource;

use super::{ImportOptions, Imported, Kind, close, same_texture, stem};
use crate::models::ped_component_names;

/// The components of a vertex as GTA IV numbers them.
const TEXCOORD0: usize = 6;
const TANGENT: usize = 14;

fn drawable_name(hash: u32) -> Option<String> {
    ped_component_names().get(&hash).cloned()
}

pub(super) fn export(res: &Resource, kind: Kind, name: &str) -> Result<Vec<ExportedFile>> {
    let stem = stem(name);
    Ok(match kind {
        Kind::Drawable => of::export_odr(res, stem)?,
        Kind::Fragment => of::export_oft(res, stem)?,
        Kind::Dictionary => of::export_odd(res, stem, &drawable_name)?,
        Kind::Textures => of::export_otd(stem, &rage_formats::ytd::parse_gta4(res)?.textures),
    })
}

/// What the files change about one drawable.
#[derive(Default)]
struct Change {
    /// Bytes at addresses of the game file.
    values: Vec<(u64, Vec<u8>)>,
    /// Textures inside the model.
    textures: Vec<Texture>,
    meshes: Option<(Place, Vec<Vec<NewMesh>>, Vec<NewMaterial>)>,
}

/// A drawable of the game file.
#[derive(Clone, Copy)]
struct Target<'a> {
    res: &'a Resource,
    root: u64,
    /// `None` without meshes.
    place: Option<Place>,
    options: ImportOptions,
}

pub(super) fn import(
    (template, flags): (&Resource, u32),
    kind: Kind,
    src: Source,
    main: &str,
    options: ImportOptions,
) -> Result<Imported> {
    let mut notes = Vec::new();
    let target = |root, place| Target { res: template, root, place, options };
    let changes = match kind {
        Kind::Textures => return import_textures((template, flags), &of::parse_otd(src, main)?),
        Kind::Drawable => {
            let d = of::parse_odr(src, main)?;
            vec![target(Resource::ROOT, Some(Place::Main)).change(&d, &mut notes)?]
        }
        Kind::Fragment => fragment(template, &of::parse_oft(src, main)?, target, &mut notes)?,
        Kind::Dictionary => dictionary(template, &of::parse_odd(src, main)?, target, &mut notes)?,
    };
    write((template, flags), changes, notes)
}

fn write((template, flags): (&Resource, u32), changes: Vec<Change>, mut notes: Vec<String>) -> Result<Imported> {
    let mut file: Option<Vec<u8>> = None;
    let again = |file: &Option<Vec<u8>>| -> Result<(Resource, u32)> {
        let Some(file) = file else { return Ok((template.clone(), flags)) };
        let (_, flags) = rage_resource::rsc5_header(file).context("the written model is not a resource")?;
        Ok((Resource::from_rsc5(file)?, flags))
    };
    let (mut values, mut textures, mut meshes) = (Vec::new(), Vec::new(), Vec::new());
    for c in changes {
        values.extend(c.values);
        textures.extend(c.textures);
        meshes.extend(c.meshes);
    }
    if !values.is_empty() {
        file = Some(w::put_values(template, flags, &values)?);
    }
    if !textures.is_empty() {
        let names: Vec<&str> = textures.iter().map(|t| t.name.as_str()).collect();
        notes.push(format!("embedded textures replaced: {}", names.join(", ")));
        let (res, flags) = again(&file)?;
        file = Some(w::put_embedded(&res, flags, textures)?);
    }
    if !meshes.is_empty() {
        let lods: Vec<Vec<&[NewMesh]>> =
            meshes.iter().map(|(_, levels, _)| levels.iter().map(Vec::as_slice).collect()).collect();
        let parts: Vec<Part> = meshes
            .iter()
            .zip(&lods)
            .map(|((place, _, materials), lods)| Part { place: *place, lods, materials: Some(materials) })
            .collect();
        let (res, flags) = again(&file)?;
        file = Some(w::replace_parts(&res, flags, &parts)?.file);
        let vertices: usize = meshes.iter().flat_map(|m| m.1.iter().flatten()).map(|m| m.positions.len()).sum();
        notes.push(format!("meshes written: {} drawable(s), {vertices} vertices", meshes.len()));
        // What the game gets must read back.
        let (back, _) = again(&file)?;
        for (place, ..) in &meshes {
            w::stored_at(&back, *place).with_context(|| format!("{place:?} does not read back"))?;
        }
    }
    if file.is_none() {
        notes.push("nothing differs from the game file".into());
    }
    Ok(Imported { file, notes })
}

fn import_textures((template, flags): (&Resource, u32), textures: &[Texture]) -> Result<Imported> {
    let dict = rage_formats::ytd::parse_gta4(template)?;
    let (mut edits, mut notes) = (Vec::new(), Vec::new());
    for t in textures {
        let mut t = t.clone();
        match dict.textures.iter().find(|o| o.name.eq_ignore_ascii_case(&t.name)) {
            Some(old) if same_texture(old, &t) => continue,
            Some(old) => t.name.clone_from(&old.name),
            None => notes.push(format!("added {}", t.name)),
        }
        edits.push(Edit::Set(t));
    }
    for old in &dict.textures {
        if !textures.iter().any(|t| old.name.eq_ignore_ascii_case(&t.name)) {
            notes.push(format!("removed {}", old.name));
            edits.push(Edit::Remove(old.name.clone()));
        }
    }
    if edits.is_empty() {
        return Ok(Imported { file: None, notes: vec!["the textures are the game file's".into()] });
    }
    notes.insert(0, format!("{} texture change(s)", edits.len()));
    let written = rage_formats::wtd_write::apply(template, template.version, flags, &dict, &edits)?;
    Ok(Imported { file: Some(written.file), notes })
}

/// Notes of one of several drawables, with its name in front.
fn named(name: &str, notes: Vec<String>, all: &mut Vec<String>) {
    all.extend(notes.into_iter().map(|n| format!("{name}: {n}")));
}

fn fragment<'a>(
    template: &'a Resource,
    (main, children): &(ReadDrawable, Vec<ReadDrawable>),
    target: impl Fn(u64, Option<Place>) -> Target<'a>,
    notes: &mut Vec<String>,
) -> Result<Vec<Change>> {
    let main_root = of::main_drawable(template)?;
    let shaders: Vec<&str> = main.shaders.iter().filter_map(|s| s.first()).map(String::as_str).collect();
    let known = of::shader_lines(template, main_root)?;
    // The children's meshes name the shaders of the main drawable by number.
    if known.len() != shaders.len() || known.iter().zip(&shaders).any(|(k, s)| !k.preset.eq_ignore_ascii_case(s)) {
        bail!("the fragment's shaders are others than the game file's; they cannot be changed");
    }
    let mut changes = vec![target(main_root, Some(Place::Main)).change(main, notes)?];
    let game = of::child_drawables(template)?;
    for d in children {
        let Some(own) = game.iter().find(|g| g.name.eq_ignore_ascii_case(&d.name)) else {
            notes.push(format!("{} is none of the fragment's parts; it is left out", d.name));
            continue;
        };
        let mut own_notes = Vec::new();
        let change = target(own.root, own.place).change(d, &mut own_notes);
        changes.push(change.with_context(|| format!("part {}", d.name))?);
        named(&d.name, own_notes, notes);
    }
    notes.push("the fragment's physics are kept from the game file".into());
    Ok(changes)
}

fn dictionary<'a>(
    template: &'a Resource,
    files: &[ReadDrawable],
    target: impl Fn(u64, Option<Place>) -> Target<'a>,
    notes: &mut Vec<String>,
) -> Result<Vec<Change>> {
    let hashes = w::entry_hashes(template)?;
    let roots = of::dictionary_drawables(template)?;
    let mut done = Vec::new();
    let mut changes = Vec::new();
    for d in files {
        let hash = d.name.strip_prefix("0x").and_then(|h| u32::from_str_radix(h, 16).ok());
        let hash = hash.unwrap_or_else(|| joaat(&d.name));
        let i = hashes
            .iter()
            .position(|h| *h == hash)
            .with_context(|| format!("{} is not a drawable of the game file; new ones cannot be added", d.name))?;
        if done.contains(&i) {
            bail!("{} is given twice", d.name);
        }
        done.push(i);
        let mut own_notes = Vec::new();
        let change = target(roots[i], Some(Place::Entry(i))).change(d, &mut own_notes);
        changes.push(change.with_context(|| format!("drawable {}", d.name))?);
        named(&d.name, own_notes, notes);
    }
    if done.len() < hashes.len() {
        notes.push(format!("{} drawables are not among the files; they stay as they are", hashes.len() - done.len()));
    }
    Ok(changes)
}

impl Target<'_> {
    fn change(&self, d: &ReadDrawable, notes: &mut Vec<String>) -> Result<Change> {
        let mut out = Change::default();
        let lines = of::shader_lines(self.res, self.root)?;
        let mut materials = shaders(&lines, d, &mut out.values, notes)?;
        self.textures(d, &mut out, &materials, notes)?;
        let distances = d.levels.iter().zip(rage_formats::drawable::floats::<4>(self.res, self.root + 0x50)?);
        for (k, (level, old)) in distances.enumerate() {
            if !close(level.distance, old) {
                out.values.push((self.root + 0x50 + k as u64 * 4, level.distance.to_le_bytes().to_vec()));
            }
        }
        let Some(place) = self.place else {
            if d.levels.iter().any(|l| !l.models.is_empty()) {
                notes.push("the game file has no meshes there; the ones of the files are left out".into());
            }
            return Ok(out);
        };
        let own = w::stored_at(self.res, place)?;
        let levels: Vec<&[StoredModel]> = d.levels.iter().map(|l| l.models.as_slice()).collect();
        let bones = self.bones(d, notes)?;
        if lines.is_empty() {
            // The shaders of the fragment's main drawable, by number.
            let highest = levels.iter().flat_map(|l| l.iter()).flat_map(|m| &m.geometries).map(|g| g.shader).max();
            materials = (0..=highest.unwrap_or(0)).map(|shader| NewMaterial { shader, texture: None }).collect();
        }
        let same = bones.is_none()
            && materials.iter().zip(0..).all(|(m, i)| m.shader == i && m.texture.is_none())
            && same_levels(&levels, &own);
        if same && !self.options.always_rebuild_meshes {
            return Ok(out);
        }
        let count = levels.iter().rposition(|l| !l.is_empty()).map_or(0, |k| k + 1);
        if count == 0 {
            // A model of which only the shaders or the skeleton are there.
            return if own.is_empty() { Ok(out) } else { bail!("the files have no meshes") };
        }
        if levels[..count].iter().any(|l| l.is_empty()) {
            bail!("a detail level between others has no meshes");
        }
        let meshes: Vec<Vec<NewMesh>> = levels[..count]
            .iter()
            .enumerate()
            .map(|(k, models)| level_meshes(models, k, &own, bones.as_deref()))
            .collect::<Result<_>>()?;
        materials = used_materials(&materials, &meshes)?;
        out.meshes = Some((place, meshes, materials));
        Ok(out)
    }

    /// The textures inside a `.wdr` that the files change, and a note about
    /// those that have no place.
    fn textures(
        &self,
        d: &ReadDrawable,
        out: &mut Change,
        materials: &[NewMaterial],
        notes: &mut Vec<String>,
    ) -> Result<()> {
        let inside = match self.place {
            Some(Place::Main) => rage_formats::wdr::embedded_textures(self.res, self.root),
            _ => None,
        };
        let own = match inside {
            Some(inside) => rage_formats::ytd::parse_gta4_at(self.res, inside.root)?.textures,
            None => Vec::new(),
        };
        for t in &d.textures {
            match own.iter().find(|o| o.name.eq_ignore_ascii_case(&t.name)) {
                Some(o) if same_texture(o, t) => {}
                Some(o) => out.textures.push(Texture { name: o.name.clone(), ..t.clone() }),
                None if materials.iter().any(|m| m.texture.as_ref().is_some_and(|n| n.name == t.name)) => {}
                None => notes.push(format!("texture {} is left out: no shader of the model takes it", t.name)),
            }
        }
        Ok(())
    }

    /// For each bone of the files the game file's of the same name; `None` when they are the same.
    fn bones(&self, d: &ReadDrawable, notes: &mut Vec<String>) -> Result<Option<Vec<Option<u16>>>> {
        let own = of::bone_names(self.res, self.root)?;
        if d.bones.is_empty() || own.is_empty() || d.bones == own {
            return Ok(None);
        }
        notes.push(format!("the skeleton is kept from the game file ({} bones)", own.len()));
        let find = |name: &String| own.iter().position(|o| o.eq_ignore_ascii_case(name)).map(|i| i as u16);
        Ok(Some(d.bones.iter().map(find).collect()))
    }
}

/// The game file's shader for each of the files', with the texture it now
/// shows; changed numbers go into `values`.
fn shaders(
    lines: &[ShaderLine],
    d: &ReadDrawable,
    values: &mut Vec<(u64, Vec<u8>)>,
    notes: &mut Vec<String>,
) -> Result<Vec<NewMaterial>> {
    let mut out = Vec::new();
    let mut taken = vec![false; lines.len()];
    for (i, words) in d.shaders.iter().enumerate() {
        let preset = words.first().map_or("", String::as_str);
        let fits = |k: &usize| lines.get(*k).is_some_and(|l| l.preset.eq_ignore_ascii_case(preset));
        let free = (0..lines.len()).find(|k| fits(k) && !taken[*k]);
        let index = Some(i).filter(fits).or(free).or_else(|| (0..lines.len()).find(fits)).with_context(|| {
            format!("shader {i} ({preset}) is not one of the model's shaders; its shaders cannot be changed")
        })?;
        let first = !std::mem::replace(&mut taken[index], true);
        let mut texture = None;
        let line = &lines[index];
        if words.len() != line.values.len() + 1 {
            notes.push(format!("shader {i} ({preset}): its parameters are other ones than the game file's; they stay"));
        } else {
            for (k, (word, old)) in words[1..].iter().zip(&line.values).enumerate() {
                match old {
                    Value::Numbers(old) if first => numbers(word, old, values)?,
                    Value::Numbers(_) => {}
                    Value::Texture { name, .. } if same_name(word, name.as_deref()) => {}
                    // The first texture is the one meshes are coloured with.
                    Value::Texture { .. } if k == 0 && word.to_ascii_lowercase().ends_with(".dds") => {
                        let name = texture_name(word);
                        texture = d.textures.iter().find(|t| t.name.eq_ignore_ascii_case(&name)).cloned();
                    }
                    Value::Texture { .. } => {
                        notes.push(format!("shader {i} ({preset}): texture {word} is not imported, the model's stays"));
                    }
                }
            }
        }
        out.push(NewMaterial { shader: index as u16, texture });
    }
    Ok(out)
}

fn texture_name(word: &str) -> String {
    let file = word.rsplit(['\\', '/']).next().unwrap_or(word);
    let stem = file.len().checked_sub(4).filter(|&n| file.is_char_boundary(n));
    let stem = stem.filter(|&n| file[n..].eq_ignore_ascii_case(".dds")).map_or(file, |n| &file[..n]);
    name_of_file_stem(stem)
}

fn same_name(word: &str, name: Option<&str>) -> bool {
    let is_none = word.eq_ignore_ascii_case("null");
    name.map_or(is_none, |name| !is_none && texture_name(word).eq_ignore_ascii_case(name))
}

fn numbers(word: &str, old: &[(u64, f32)], values: &mut Vec<(u64, Vec<u8>)>) -> Result<()> {
    let new = word
        .split(';')
        .filter(|w| !w.is_empty())
        .map(|w| w.parse::<f32>().ok().filter(|v| v.is_finite()).with_context(|| format!("{word} is not a number")));
    let new: Vec<f32> = new.collect::<Result<_>>()?;
    for ((at, old), new) in old.iter().zip(new) {
        if !close(*old, new) {
            values.push((*at, new.to_le_bytes().to_vec()));
        }
    }
    Ok(())
}

/// The materials meshes use; the writer checks each one, used or not.
fn used_materials(materials: &[NewMaterial], levels: &[Vec<NewMesh>]) -> Result<Vec<NewMaterial>> {
    let used: Vec<u16> = levels.iter().flatten().map(|m| m.shader).collect();
    if let Some(missing) = used.iter().find(|&&s| usize::from(s) >= materials.len()) {
        bail!("a mesh uses shader {missing}, which the files do not have");
    }
    let any = used.first().and_then(|&s| materials.get(usize::from(s))).context("no meshes")?;
    let or_any = |(i, m): (usize, &NewMaterial)| if used.contains(&(i as u16)) { m.clone() } else { any.clone() };
    Ok(materials.iter().enumerate().map(or_any).collect())
}

fn same_floats(a: &[f32], b: &[f32]) -> bool {
    a.iter().zip(b).all(|(x, y)| close(*x, *y))
}

fn same_vertex(a: &StoredVertex, b: &StoredVertex, skinned: bool) -> bool {
    let sets = if skinned { of::SKINNED_UVS } else { of::FIXED_UVS };
    // A bone without a weight says nothing.
    let bones =
        |v: &StoredVertex| -> [u16; 4] { std::array::from_fn(|k| if v.weights[k] > 0.0 { v.bones[k] } else { 0 }) };
    bones(a) == bones(b)
        && a.colour == b.colour
        && same_floats(&a.position, &b.position)
        && same_floats(&a.normal, &b.normal)
        && same_floats(&a.weights, &b.weights)
        && same_floats(&a.tangent, &b.tangent)
        && same_floats(a.uvs[..sets].as_flattened(), b.uvs[..sets].as_flattened())
}

fn same_geometry(a: &StoredGeometry, b: &StoredGeometry, skinned: bool) -> bool {
    a.shader == b.shader
        && a.indices == b.indices
        && a.vertices.len() == b.vertices.len()
        && a.vertices.iter().zip(&b.vertices).all(|(a, b)| same_vertex(a, b, skinned))
}

/// The meshes of a level, each with the number of its bone and whether it is skinned.
fn numbered(models: &[StoredModel]) -> Vec<(u8, bool, &StoredGeometry)> {
    models.iter().flat_map(|m| m.geometries.iter().map(|g| (m.number, m.skinned, g))).collect()
}

/// Whether the detail levels of the files are the game file's: the same meshes on the same bones. The writer joins
/// the skinned models of a level to one, so how many models there are says nothing.
pub fn same_levels(files: &[&[StoredModel]], own: &[Vec<StoredModel>]) -> bool {
    let level = |k: usize| own.get(k).map(Vec::as_slice).unwrap_or_default();
    files.iter().enumerate().all(|(k, models)| {
        let (new, old) = (numbered(models), numbered(level(k)));
        new.len() == old.len()
            && new.iter().zip(&old).all(|(a, b)| (a.0, a.1) == (b.0, b.1) && same_geometry(a.2, b.2, a.1))
    })
}

/// The models of level `k` of the files as meshes for the writer.
fn level_meshes(
    models: &[StoredModel],
    k: usize,
    own: &[Vec<StoredModel>],
    bones: Option<&[Option<u16>]>,
) -> Result<Vec<NewMesh>> {
    let bone = |b: u16| -> Result<u16> {
        let Some(bones) = bones else { return Ok(b) };
        let own = bones.get(usize::from(b)).copied().flatten();
        own.with_context(|| format!("a mesh is on bone {b}, which the game file's skeleton does not have"))
    };
    let skinned = own.iter().flatten().any(|m| m.skinned);
    let mut out = Vec::new();
    for (i, m) in models.iter().enumerate() {
        if m.skinned && !skinned {
            bail!("the files have a skinned mesh, the model has fixed ones");
        }
        let (mut on, mut place) = (0, None);
        if m.skinned {
        } else if skinned {
            on = usize::from(bone(m.number.into())?);
        } else {
            let number = bone(m.number.into())?;
            let fits = |o: &&StoredModel| u16::from(o.number) == number;
            let site = own.get(k).and_then(|l| l.get(i)).filter(fits).or_else(|| own.iter().flatten().find(fits));
            let site = site.with_context(|| format!("a mesh is on bone {number}, where the model has none"))?;
            (on, place) = (site.bone, site.place);
        }
        let old = own.get(k).and_then(|l| l.get(i));
        for (n, g) in m.geometries.iter().enumerate() {
            let g = &exact(g, old.and_then(|o| o.geometries.get(n)));
            let mesh = new_mesh(g, m.skinned.then_some(&bone), on, place.as_ref())?;
            out.extend(crate::obj::split(mesh));
        }
    }
    Ok(out)
}

/// The geometry with the numbers the text only rounded taken from the game
/// file's, where both have the same vertices.
fn exact(g: &StoredGeometry, old: Option<&StoredGeometry>) -> StoredGeometry {
    let mut out = g.clone();
    let Some(old) = old.filter(|o| o.vertices.len() == g.vertices.len()) else { return out };
    let keep = |new: &mut [f32], old: &[f32]| {
        if same_floats(new, old) {
            new.copy_from_slice(old);
        }
    };
    for (v, o) in out.vertices.iter_mut().zip(&old.vertices) {
        keep(&mut v.position, &o.position);
        keep(&mut v.normal, &o.normal);
        keep(&mut v.tangent, &o.tangent);
        keep(v.uvs.as_flattened_mut(), o.uvs.as_flattened());
    }
    out
}

fn new_mesh(
    g: &StoredGeometry,
    skin: Option<&dyn Fn(u16) -> Result<u16>>,
    bone: usize,
    place: Option<&math::Mat4>,
) -> Result<NewMesh> {
    let point = |p: [f32; 3]| place.map_or(p, |t| math::transform_point(t, p));
    let direction = |n: [f32; 3]| place.map_or(n, |t| math::transform_dir(t, n));
    let of = |value: &dyn Fn(&StoredVertex) -> [f32; 4]| g.vertices.iter().map(value).collect::<Vec<_>>();
    let sets = if skin.is_some() { of::SKINNED_UVS } else { of::FIXED_UVS };
    let mut components = vec![(vertex_slot(TANGENT), of(&|v| v.tangent))];
    for k in 0..sets {
        components.push((vertex_slot(TEXCOORD0 + k), of(&|v| [v.uvs[k][0], v.uvs[k][1], 0.0, 0.0])));
    }
    let mut mesh = NewMesh {
        shader: g.shader,
        positions: g.vertices.iter().map(|v| point(v.position)).collect(),
        normals: g.vertices.iter().map(|v| direction(v.normal)).collect(),
        uvs: g.vertices.iter().map(|v| v.uvs[0]).collect(),
        colors: g.vertices.iter().map(|v| v.colour.map(|c| f32::from(c) / 255.0)).collect(),
        indices: g.indices.iter().map(|&i| u32::from(i)).collect(),
        components,
        ..Default::default()
    };
    let Some(map) = skin else {
        mesh.bones = vec![bone as u16; mesh.positions.len()];
        return Ok(mesh);
    };
    for v in &g.vertices {
        let mut b = Blend { bones: [0; 4], weights: v.weights };
        for k in (0..4).filter(|&k| v.weights[k] > 0.0) {
            b.bones[k] = map(v.bones[k])?;
        }
        mesh.blend.push(b);
    }
    Ok(mesh)
}

#[cfg(test)]
mod tests;
