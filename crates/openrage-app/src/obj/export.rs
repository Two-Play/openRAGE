//! Exporting models and collisions as Wavefront OBJ, so that [`super::replace`] can read them again:
//! objects are named after the bones and drawables they belong to, materials after their shader
//! ([`rage_formats::drawable::Shader::material_name`]).
//!
//! OBJ is Y-up, the games Z-up: `(x, y, z) → (x, z, −y)`, and its texture coordinates grow upwards. A file
//! holds one detail level; the others are written beside it.

use std::collections::HashMap;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use rage_crypto::GtaVKeys;
use rage_formats::drawable::{Drawable, Mesh, Skeleton, with_first_lod};
use rage_formats::math::{self, Mat4};
use rage_formats::ydr_write as w;
use rage_formats::{wbn_write, wdr_write};

use super::replace::{Source, source};
use super::{Bones, gta4, rdr2, texture_name};
use crate::models::{self, LoadedModel};

/// Most detail levels a model has.
const LEVELS: u64 = 4;

/// The files of an export.
#[derive(Default)]
pub struct Exported {
    /// Names (the main one first) and contents.
    pub files: Vec<(String, Vec<u8>)>,
    pub vertices: usize,
    pub triangles: usize,
    /// Detail levels written.
    pub levels: usize,
    /// What is worth knowing about the files, in words.
    pub notes: Vec<String>,
}

impl Exported {
    /// Like [`Self::save`], but keeps files that are there: when one of another content has the name of one of
    /// these (another export's, or one that was edited), all go into a new folder in `dir`.
    pub fn save_beside(&self, dir: &Path) -> Result<PathBuf> {
        let stem = self.files.first().map_or("model", |(n, _)| n.split('.').next().unwrap_or(n));
        let folders = (1u32..).map(|n| if n == 1 { stem.to_owned() } else { format!("{stem}_{n}") });
        let mut places = std::iter::once(dir.to_owned()).chain(folders.map(|f| dir.join(f)));
        let is_folder = |p: &Path| p.is_dir() || p.symlink_metadata().is_err();
        let free = places.find(|p| is_folder(p) && self.others_in(p).is_empty()).context("no free folder")?;
        self.save(&free)
    }

    /// Like [`Self::save`], but an error, with nothing written, when files of another content would be overwritten.
    pub fn save_new(&self, dir: &Path) -> Result<PathBuf> {
        let others = self.others_in(dir);
        if !others.is_empty() {
            bail!("{} has other files of these names, nothing was written: {}", dir.display(), others.join(", "));
        }
        self.save(dir)
    }

    /// The names of files in `dir` that have another content than those of the export.
    fn others_in(&self, dir: &Path) -> Vec<&str> {
        let is_other = |(name, data): &&(String, Vec<u8>)| {
            let path = dir.join(name);
            // A link that leads nowhere counts as a file.
            path.symlink_metadata().is_ok() && !std::fs::read(&path).is_ok_and(|old| old == *data)
        };
        self.files.iter().filter(is_other).map(|(name, _)| name.as_str()).collect()
    }

    /// Writes the files into `dir`; gives the path of the main one.
    pub fn save(&self, dir: &Path) -> Result<PathBuf> {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        for (name, data) in &self.files {
            let path = dir.join(name);
            std::fs::write(&path, data).with_context(|| format!("writing {}", path.display()))?;
        }
        Ok(dir.join(self.files.first().map_or("", |(n, _)| n.as_str())))
    }
}

/// An object of an OBJ file: some meshes at one place.
struct Object<'a> {
    name: String,
    drawable: &'a Drawable,
    transform: Mat4,
    /// The bones of the skeleton; the triangles bound to each become an object of its name.
    by_bone: Option<&'a Skeleton>,
}

/// Exports the model or collision at `vpath` as OBJ files called `name`.
pub fn export(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, vpath: &str, name: &str) -> Result<Exported> {
    let ext = vpath.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    // (GTA VI's have no way back from an OBJ, so what they are made of is not needed.)
    if ext == "#bn" {
        return collision_file(&models::load(game_dir, keys, vpath)?, &[], name);
    }
    let file = source(game_dir, keys.clone(), vpath, false)?;
    if matches!(ext.as_str(), "ybn" | "ybd" | "wbn" | "wbd") {
        let shapes = match ext == "wbd" {
            true => wbn_write::read_dictionary_shapes(&file.resource)?,
            false => Vec::new(),
        };
        return collision_file(&models::load(game_dir, keys, vpath)?, &shapes, name);
    }
    if !matches!(ext.as_str(), "ydr" | "ydd" | "yft" | "wdr" | "wdd" | "wft") {
        bail!(
            "{vpath}: only models (.ydr, .yft, .ydd, .wdr, .wft, .wdd) and collisions (.ybn, .ybd, .wbn, .wbd, .#bn) can be exported as OBJ"
        );
    }
    // The pictures often lie in other files, which the viewer finds.
    let loaded = models::load(game_dir, keys.clone(), vpath).ok();
    let mut out = Exported::default();
    let mut textures = Textures { model: loaded.as_ref(), files: Vec::new(), names: HashMap::new(), missing: 0 };
    let stem = vpath.rsplit('/').next().unwrap_or(vpath).split('.').next().unwrap_or("model");
    let mut shaders = String::new();
    let mut before: HashMap<String, Vec<Shape>> = HashMap::new();
    let mut levels: Vec<(String, Vec<u8>)> = Vec::new();
    for level in 0..LEVELS {
        let (read, _) = with_first_lod(level, || models::own_parts(&file.resource, stem, &ext));
        let (drawables, parts) = read?;
        let objects = objects(&file, &drawables, &parts, &mut before)?;
        if objects.is_empty() {
            continue;
        }
        let mut text = ObjText::new(name);
        for o in &objects {
            text.object(o);
            textures.materials(o.drawable, &mut shaders);
        }
        if levels.is_empty() {
            (out.vertices, out.triangles) = (text.positions, text.triangles);
            if objects.iter().any(|o| shares_a_shader(o.drawable)) {
                out.notes.push("meshes with the same material are joined when the file is read again".to_owned());
            }
        }
        let suffix = if levels.is_empty() { String::new() } else { format!("_lod{}", levels.len()) };
        levels.push((format!("{name}{suffix}.obj"), text.text.into_bytes()));
    }
    if levels.is_empty() {
        bail!("{vpath} has no meshes of its own");
    }
    out.levels = levels.len();
    out.files = levels;
    out.files.push((format!("{name}.mtl"), shaders.into_bytes()));
    if textures.missing > 0 {
        out.notes.push(format!("{} textures were not found", textures.missing));
    }
    out.files.append(&mut textures.files);
    if let Some(collision) = own_collision(game_dir, keys, &file, &ext, name)? {
        out.files.push(collision);
    }
    Ok(out)
}

/// What tells the meshes of one detail level from those of another: vertices, triangles, a vertex.
type Shape = (usize, usize, Option<[f32; 3]>);

/// The meshes of a detail level as objects. A part that is the same as in a level before has no level of its
/// own here (the reader shows another one then); `before` remembers them.
fn objects<'a>(
    file: &Source,
    drawables: &'a [(String, Drawable)],
    parts: &[models::Part],
    before: &mut HashMap<String, Vec<Shape>>,
) -> Result<Vec<Object<'a>>> {
    let mut out: Vec<Object> = Vec::new();
    let mut seen = Vec::new();
    for part in parts {
        // A wheel stands on every wheel bone, but is there once.
        if seen.contains(&part.drawable) {
            continue;
        }
        seen.push(part.drawable);
        let d = &drawables[part.drawable].1;
        let shape = (d.vertex_count(), d.triangle_count(), d.meshes.first().and_then(|m| m.positions.last()).copied());
        let known = before.entry(part.name.clone()).or_default();
        if d.meshes.is_empty() || known.contains(&shape) {
            continue;
        }
        known.push(shape);
        let skeleton = d.skeleton.as_ref().filter(|s| part.drawable == 0 && by_bone(file, s));
        out.push(Object { name: part.name.clone(), drawable: d, transform: part.transform, by_bone: skeleton });
    }
    Ok(out)
}

/// Whether the parts of a model's body go to the bones they are named after.
fn by_bone(file: &Source, skeleton: &Skeleton) -> bool {
    let names: Vec<String> = skeleton.bones.iter().map(|b| b.name.clone()).collect();
    if Bones::is_vehicle(&names) {
        return true;
    }
    let (res, main) = (&file.resource, w::Place::Main);
    if file.flags.is_some() {
        return wdr_write::rigid_pieces_at(res, main).is_ok_and(|p| !p.is_empty());
    }
    if matches!(res.version, w::VERSION_YDR_RDR2 | w::VERSION_YFT_RDR2) && rdr2::read_at(res, main).is_ok() {
        return w::fixed_bones_rdr2_at(res, main).is_ok_and(|b| !b.is_empty());
    }
    w::fixed_bones_at(res, main).is_ok_and(|b| !b.is_empty())
}

fn shares_a_shader(d: &Drawable) -> bool {
    d.meshes.iter().enumerate().any(|(i, m)| d.meshes[..i].iter().any(|o| o.shader == m.shader))
}

/// The material libraries' text and the pictures.
struct Textures<'a> {
    model: Option<&'a LoadedModel>,
    files: Vec<(String, Vec<u8>)>,
    /// Per picture its file, if it has one.
    names: HashMap<String, Option<String>>,
    missing: usize,
}

impl Textures<'_> {
    /// Adds the materials of a drawable's meshes to the library `text`.
    fn materials(&mut self, d: &Drawable, text: &mut String) {
        for m in &d.meshes {
            let Some(shader) = d.shaders.get(usize::from(m.shader)) else { continue };
            let head = format!("newmtl {}\n", shader.material_name(usize::from(m.shader)));
            if text.contains(&head) {
                continue;
            }
            text.push_str(&head);
            if let Some(file) = shader.base_texture().and_then(|t| self.file(d, t)) {
                let _ = writeln!(text, "map_Kd {file}");
            }
        }
    }

    fn file(&mut self, d: &Drawable, texture: &str) -> Option<String> {
        let key = texture_name(texture);
        if let Some(known) = self.names.get(&key) {
            return known.clone();
        }
        let picture = self.model.and_then(|m| m.texture(d, texture));
        let png = picture.and_then(|t| rage_formats::png(t.width, t.height, &t.to_rgba()?).ok());
        self.missing += usize::from(png.is_none());
        let name = png.map(|png| {
            let name = format!("{key}.png");
            self.files.push((name.clone(), png));
            name
        });
        self.names.insert(key, name.clone());
        name
    }
}

/// The text of an OBJ file as it grows.
struct ObjText {
    text: String,
    positions: usize,
    normals: usize,
    uvs: usize,
    triangles: usize,
}

impl ObjText {
    /// A file whose materials are in `library`'s `.mtl`.
    fn new(library: &str) -> Self {
        let text = format!("# OpenRAGE\nmtllib {library}.mtl\n");
        Self { text, positions: 0, normals: 0, uvs: 0, triangles: 0 }
    }

    fn object(&mut self, o: &Object) {
        for m in &o.drawable.meshes {
            let first = [self.positions + 1, self.uvs + 1, self.normals + 1];
            self.vertices(m, &o.transform);
            let material = o.drawable.shaders.get(usize::from(m.shader));
            let material = material.map_or_else(|| "default".to_owned(), |s| s.material_name(usize::from(m.shader)));
            for (name, triangles) in by_name(o, m) {
                let _ = writeln!(self.text, "o {name}\nusemtl {material}");
                self.faces(&triangles, first, (!m.uvs.is_empty(), !m.normals.is_empty()));
            }
        }
    }

    fn vertices(&mut self, m: &Mesh, transform: &Mat4) {
        let moved = *transform != math::IDENTITY;
        let colours = m.colors.len() == m.positions.len();
        for (i, p) in m.positions.iter().enumerate() {
            let [x, y, z] = if moved { math::transform_point(transform, *p) } else { *p };
            let _ = write!(self.text, "v {x} {z} {}", -y);
            if colours {
                let [r, g, b, a] = m.colors[i];
                let _ = write!(self.text, " {r} {g} {b} {a}");
            }
            self.text.push('\n');
        }
        for [u, v] in &m.uvs {
            let _ = writeln!(self.text, "vt {u} {}", 1.0 - v);
        }
        for n in &m.normals {
            let [x, y, z] = if moved { math::transform_dir(transform, *n) } else { *n };
            // One without a direction would make the reader work out all of them anew.
            let [x, y, z] = if [x, y, z] == [0.0; 3] { [0.0, 0.0, 1.0] } else { [x, y, z] };
            let _ = writeln!(self.text, "vn {x} {z} {}", -y);
        }
        self.positions += m.positions.len();
        self.uvs += m.uvs.len();
        self.normals += m.normals.len();
    }

    fn faces(&mut self, triangles: &[[u32; 3]], [v, vt, vn]: [usize; 3], (uvs, normals): (bool, bool)) {
        for t in triangles {
            self.text.push('f');
            for i in t.map(|i| i as usize) {
                let _ = match (uvs, normals) {
                    (true, true) => write!(self.text, " {}/{}/{}", v + i, vt + i, vn + i),
                    (true, false) => write!(self.text, " {}/{}", v + i, vt + i),
                    (false, true) => write!(self.text, " {}//{}", v + i, vn + i),
                    (false, false) => write!(self.text, " {}", v + i),
                };
            }
            self.text.push('\n');
        }
        self.triangles += triangles.len();
    }
}

/// The triangles of a mesh by the object they belong to: the one of their bone, or the whole.
fn by_name(o: &Object, m: &Mesh) -> Vec<(String, Vec<[u32; 3]>)> {
    let triangles = m.indices.as_chunks::<3>().0;
    let Some(skeleton) = o.by_bone else { return vec![(o.name.clone(), triangles.to_vec())] };
    let bone = |i: u32| {
        let (b, w) = (m.bone_indices.get(i as usize)?, m.bone_weights.get(i as usize)?);
        let strongest = (0..4).max_by(|&x, &y| w[x].total_cmp(&w[y]))?;
        skeleton.bones.get(usize::from(b[strongest])).map(|b| b.name.as_str()).filter(|n| !n.is_empty())
    };
    let mut out: Vec<(String, Vec<[u32; 3]>)> = Vec::new();
    for t in triangles {
        let name = bone(t[0]).unwrap_or(&o.name);
        match out.iter_mut().find(|(n, _)| n == name) {
            Some((_, list)) => list.push(*t),
            None => out.push((name.to_owned(), vec![*t])),
        }
    }
    out
}

/// A collision file: every bound (a `.wbd` or `.ybd` has several) as an object of its name. One that consists of several
/// `shapes` becomes an object for each (`name`, `name#2` …), as an import makes a shape of each object.
fn collision_file(model: &LoadedModel, shapes: &[Vec<Drawable>], name: &str) -> Result<Exported> {
    let mut text = ObjText::new(name);
    for (i, (label, d)) in model.drawables.iter().enumerate() {
        let parts = shapes.get(i).filter(|s| !s.is_empty()).map_or(std::slice::from_ref(d), Vec::as_slice);
        for (k, d) in parts.iter().enumerate() {
            let name = if k == 0 { label.clone() } else { format!("{label}#{}", k + 1) };
            text.object(&Object { name, drawable: d, transform: math::IDENTITY, by_bone: None });
        }
    }
    if text.triangles == 0 {
        bail!("this collision has no triangles");
    }
    let mut out = Exported { vertices: text.positions, triangles: text.triangles, levels: 1, ..Default::default() };
    let mut library = String::new();
    let mut textures = Textures { model: None, files: Vec::new(), names: HashMap::new(), missing: 0 };
    model.drawables.iter().for_each(|(_, d)| textures.materials(d, &mut library));
    out.files = vec![(format!("{name}.obj"), text.text.into_bytes()), (format!("{name}.mtl"), library.into_bytes())];
    Ok(out)
}

/// The collision inside a model file, where an import can replace it: that of a GTA V `.ydr`, and the parts of
/// a GTA IV `.wft`, named as [`gta4::collision_parts`] has them.
fn own_collision(
    game_dir: &Path,
    keys: Option<Arc<GtaVKeys>>,
    file: &Source,
    ext: &str,
    name: &str,
) -> Result<Option<(String, Vec<u8>)>> {
    let mut parts: Vec<(String, Drawable)> = Vec::new();
    if ext == "ydr" && !matches!(file.resource.version, w::VERSION_YDR_RDR2) {
        if let Some((d, stats)) = rage_formats::ybn::parse_embedded(&file.resource, true) {
            models::register_gta5_materials(game_dir, keys, &stats);
            parts.push(("collision".to_owned(), d));
        }
    } else if ext == "wft" {
        for (i, part) in gta4::collision_parts(&file.resource).unwrap_or_default() {
            parts.push((part, wbn_write::read_fragment_part(&file.resource, i)?));
        }
    }
    let mut text = ObjText::new(&format!("{name}_collision"));
    for (part, d) in &parts {
        text.object(&Object { name: part.clone(), drawable: d, transform: math::IDENTITY, by_bone: None });
    }
    Ok((text.triangles > 0).then(|| (format!("{name}_collision.obj"), text.text.into_bytes())))
}

/// Whether the file at `vpath` can be exported by its name.
pub fn can_export(vpath: &str) -> bool {
    let lower = vpath.to_ascii_lowercase();
    [".ydr", ".ydd", ".yft", ".wdr", ".wdd", ".wft", ".ybn", ".ybd", ".wbn", ".wbd", ".#bn"]
        .iter()
        .any(|e| lower.ends_with(e))
}

#[cfg(test)]
mod tests;
