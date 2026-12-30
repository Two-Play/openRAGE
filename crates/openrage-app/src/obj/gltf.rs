//! Reading glTF 2.0 (`.glb`, `.gltf`) as meshes for the import: OpenRAGE's own export and what Blender writes.
//!
//! Every node with a mesh is a part of its name, placed as its parents say. glTF is Y-up, the games Z-up:
//! `(x, y, z) → (x, −z, y)`; texture coordinates grow downwards in both. Files come from anywhere: every
//! index, offset and count is checked before it is used, and what a scene can grow to is limited.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use rage_formats::math::{self, Mat4};
use rage_formats::ydr_write::Blend;
use serde_json::Value;

use super::files::{ModelFile, Picture};
use super::{ObjMesh, texture_name};

mod access;
mod nodes;
mod pictures;

use access::Buffers;
use nodes::Nodes;

/// glTF's axes to the game's.
const Y_UP_TO_Z_UP: Mat4 = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0];
/// Most vertices and corners a scene may have in all: a small file can place one mesh many times.
const MAX_VERTICES: usize = 8 << 20;
const MAX_CORNERS: usize = 48 << 20;
/// How far two placements may be apart to be the same: tools round, and a skin's matrices are multiplied.
const SAME_PLACE: f32 = 1e-3;

/// Extensions a file may require: they change how it looks, not its geometry.
fn is_known_extension(name: &str) -> bool {
    name.starts_with("KHR_materials_")
        || matches!(name, "KHR_texture_transform" | "KHR_lights_punctual" | "KHR_mesh_quantization")
}

/// Reads a glTF file, `.glb` or `.gltf`; `dir` is its folder, for the files it names. With `pictures` also the
/// materials' colour pictures. `placed`: see [`super::files::read`].
pub fn read(data: &[u8], dir: &Path, pictures: bool, placed: &HashMap<String, Mat4>) -> Result<ModelFile> {
    let (json, bin) = if data.starts_with(b"glTF") { chunks(data)? } else { (data, None) };
    let json = json.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(json);
    let doc: Value = serde_json::from_slice(json).context("not a glTF file")?;
    ensure!(doc["asset"].is_object(), "not a glTF file");
    ensure!(doc["asset"]["version"].as_str().is_some_and(|v| v.starts_with("2.")), "only glTF 2 files can be read");
    for name in list(&doc, "extensionsRequired").iter().filter_map(Value::as_str) {
        ensure!(
            is_known_extension(name),
            "the file needs the glTF extension {name}, which cannot be read: export it without compression"
        );
    }
    let mut reader = Reader {
        doc: &doc,
        buffers: Buffers::new(&doc, dir, bin)?,
        out: ModelFile::default(),
        names: material_names(&doc),
        placed,
        vertices: 0,
        corners: 0,
    };
    reader.scene()?;
    reader.finish(dir, pictures)
}

/// The JSON and the binary chunk of a `.glb`.
fn chunks(data: &[u8]) -> Result<(&[u8], Option<&[u8]>)> {
    let word = |at: usize| data.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    ensure!(word(4) == Some(2), "only glTF 2 files can be read");
    let (mut json, mut bin, mut at) = (None, None, 12usize);
    while let (Some(len), Some(kind)) = (word(at), word(at + 4)) {
        let end = (at + 8).checked_add(len as usize).filter(|&e| e <= data.len()).context("the file is cut off")?;
        let chunk = &data[at + 8..end];
        match kind {
            0x4E4F_534A if json.is_none() => json = Some(chunk),
            0x004E_4942 if bin.is_none() => bin = Some(chunk),
            _ => {}
        }
        at = end.next_multiple_of(4);
    }
    Ok((json.context("the file has no scene")?, bin))
}

/// The items of an array of the document, or none.
fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value[key].as_array().map_or(&[], Vec::as_slice)
}

/// An index a file gives, if it has it.
fn index(value: &Value) -> Result<Option<usize>> {
    match value {
        Value::Null => Ok(None),
        v => {
            let n = v.as_u64().and_then(|n| usize::try_from(n).ok());
            Ok(Some(n.with_context(|| format!("{v} is no index"))?))
        }
    }
}

/// Item `index` of the document's list `key`.
fn item<'a>(doc: &'a Value, key: &str, index: usize) -> Result<&'a Value> {
    list(doc, key).get(index).with_context(|| format!("the file has no {key} {index}"))
}

/// A name for every material, each only once: two of one name get a number, as Blender does it.
fn material_names(doc: &Value) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (i, m) in list(doc, "materials").iter().enumerate() {
        let name = m["name"].as_str().map(str::trim).filter(|n| !n.is_empty());
        let name = name.map_or_else(|| format!("material_{i}"), str::to_owned);
        let mut unique = name.clone();
        if out.contains(&unique) {
            unique = format!("{name}.{i:03}");
        }
        out.push(unique);
    }
    out
}

struct Reader<'a> {
    doc: &'a Value,
    buffers: Buffers<'a>,
    out: ModelFile,
    /// The materials' names.
    names: Vec<String>,
    placed: &'a HashMap<String, Mat4>,
    vertices: usize,
    corners: usize,
}

/// The vertices of a primitive.
#[derive(Default)]
struct Primitive {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    colors: Vec<[f32; 4]>,
    /// The colours have no alpha.
    no_alpha: bool,
    /// Indices into the skin's joints.
    skin: Vec<Blend>,
    indices: Vec<u32>,
}

impl<'a> Reader<'a> {
    fn note(&mut self, note: String) {
        if !self.out.notes.contains(&note) {
            self.out.notes.push(note);
        }
    }

    /// Reads every mesh the scene shows.
    fn scene(&mut self) -> Result<()> {
        let nodes = Nodes::new(self.doc)?;
        for &n in &nodes.shown {
            let node = item(self.doc, "nodes", n)?;
            let Some(mesh) = index(&node["mesh"])? else { continue };
            let mesh = item(self.doc, "meshes", mesh)?;
            let part = [&node["name"], &mesh["name"]].into_iter().find_map(Value::as_str).unwrap_or("").to_owned();
            let own = math::mul(&Y_UP_TO_Z_UP, &nodes.world[n]);
            let aside = self.aside(&part);
            let skin = match index(&node["skin"])? {
                Some(s) => Some(Joints::read(self.doc, &self.buffers, &nodes, s)?),
                None => None,
            };
            for primitive in list(mesh, "primitives") {
                let uvs = pictures::Placing::of(self.doc, index(&primitive["material"])?)?;
                let Some(p) = self.primitive(primitive, skin.as_ref(), &uvs)? else { continue };
                let material = match index(&primitive["material"])? {
                    Some(m) => self.names.get(m).with_context(|| format!("the file has no material {m}"))?.clone(),
                    None => "default".to_owned(),
                };
                self.add(place(p, &own, aside, skin.as_ref()), material, &part, skin.as_ref());
            }
        }
        Ok(())
    }

    /// Where an export moved a part only to show it; standing there it is taken back.
    fn aside(&self, part: &str) -> Option<&'a Mat4> {
        self.placed.get(part).or_else(|| self.placed.get(super::without_copy_number(part)))
    }

    fn primitive(&mut self, p: &Value, skin: Option<&Joints>, uvs: &pictures::Placing) -> Result<Option<Primitive>> {
        let mode = index(&p["mode"])?.unwrap_or(4);
        if mode < 4 {
            self.note("points and lines are left out".to_owned());
            return Ok(None);
        }
        ensure!(mode <= 6, "a mesh of unknown kind ({mode})");
        let attributes = &p["attributes"];
        let Some(at) = index(&attributes["POSITION"])? else { return Ok(None) };
        let count = self.buffers.count(at)?;
        self.vertices = self.vertices.saturating_add(count);
        ensure!(self.vertices <= MAX_VERTICES, "the scene has more than {MAX_VERTICES} vertices");
        let mut out = Primitive { positions: self.buffers.floats::<3>(at, count)?, ..Default::default() };
        if let Some(a) = index(&attributes["NORMAL"])? {
            out.normals = self.buffers.floats::<3>(a, count)?;
        }
        // A set the mesh lacks is a mistake of the file's: the first one is the best guess.
        let set = index(&attributes[format!("TEXCOORD_{}", uvs.set)])?;
        if let Some(a) = set.map_or_else(|| index(&attributes["TEXCOORD_0"]), |a| Ok(Some(a)))? {
            out.uvs = self.buffers.floats::<2>(a, count)?;
            uvs.apply(&mut out.uvs);
        }
        (out.colors, out.no_alpha) = self.colours(attributes, count)?;
        if let Some(joints) = skin {
            out.skin = self.weights(attributes, count, joints.names.len())?;
        }
        let corners = match index(&p["indices"])? {
            Some(a) => self.buffers.indices(a, count)?,
            None => (0..count as u32).collect(),
        };
        out.indices = triangles(corners, mode);
        self.corners += out.indices.len();
        ensure!(self.corners <= MAX_CORNERS, "the scene has more than {} triangles", MAX_CORNERS / 3);
        ensure!(
            out.positions.iter().chain(&out.normals).flatten().chain(out.uvs.iter().flatten()).all(|v| v.is_finite()),
            "a mesh has values that are not numbers"
        );
        Ok((!out.indices.is_empty()).then_some(out))
    }

    /// The game's own vertex colours, before those that are only for viewers. Blender writes the ones of an
    /// OpenRAGE export as its second set, after a plain white one: the first set with a colour in it counts.
    fn colours(&self, attributes: &Value, count: usize) -> Result<(Vec<[f32; 4]>, bool)> {
        if let Some(a) = index(&attributes[rage_formats::gltf::VERTEX_DATA])? {
            return Ok((self.buffers.colours(a, count)?, !self.buffers.has_alpha(a)?));
        }
        let mut first = (Vec::new(), false);
        for set in 0..4 {
            let Some(a) = index(&attributes[format!("COLOR_{set}")])? else { break };
            let colours = (self.buffers.colours(a, count)?, !self.buffers.has_alpha(a)?);
            if colours.0.iter().any(|c| *c != [1.0; 4]) {
                return Ok(colours);
            }
            first = colours;
        }
        Ok(first)
    }

    /// The four strongest joints of every vertex.
    fn weights(&mut self, attributes: &Value, count: usize, joints: usize) -> Result<Vec<Blend>> {
        let mut sets = Vec::new();
        for set in 0..4 {
            let of = |name: &str| index(&attributes[format!("{name}_{set}").as_str()]);
            let (Some(j), Some(w)) = (of("JOINTS")?, of("WEIGHTS")?) else { break };
            sets.push((self.buffers.joints(j, count)?, self.buffers.floats::<4>(w, count)?));
        }
        let mut dropped = false;
        let mut out = Vec::with_capacity(if sets.is_empty() { 0 } else { count });
        for i in 0..if sets.is_empty() { 0 } else { count } {
            let mut all: Vec<(u16, f32)> = Vec::new();
            for (j, w) in &sets {
                for k in (0..4).filter(|&k| w[i][k] > 0.0) {
                    ensure!(usize::from(j[i][k]) < joints, "a vertex is bound to a joint the skin lacks");
                    all.push((j[i][k], w[i][k]));
                }
            }
            if all.len() > 4 {
                all.sort_by(|a, b| b.1.total_cmp(&a.1));
                dropped = true;
                all.truncate(4);
            }
            let sum: f32 = all.iter().map(|(_, w)| w).sum();
            let mut blend = Blend::default();
            for (k, (j, w)) in all.into_iter().enumerate() {
                (blend.bones[k], blend.weights[k]) = (j, w / sum);
            }
            out.push(blend);
        }
        if dropped {
            self.note("vertices bound to more than four bones keep the four strongest".to_owned());
        }
        Ok(out)
    }

    /// Adds a primitive to the mesh of its material.
    fn add(&mut self, p: Primitive, material: String, part: &str, skin: Option<&Joints>) {
        let at = self.out.meshes.iter().position(|m| m.material == material).unwrap_or_else(|| {
            self.out.meshes.push(ObjMesh { material, ..Default::default() });
            self.out.meshes.len() - 1
        });
        let mesh = &mut self.out.meshes[at];
        let (base, count) = (mesh.positions.len(), p.positions.len());
        let part = super::part_index(mesh, part) as u16;
        mesh.normals.extend(if p.normals.is_empty() { smooth(&p.positions, &p.indices) } else { p.normals });
        fill(&mut mesh.uvs, p.uvs, (base, count), [0.0; 2]);
        if !p.colors.is_empty() {
            mesh.no_alpha = p.no_alpha && (mesh.colors.is_empty() || mesh.no_alpha);
        }
        fill(&mut mesh.colors, p.colors, (base, count), [1.0; 4]);
        let names = skin.map_or(&[][..], |s| &s.names);
        let to: Vec<u16> = names.iter().map(|n| joint_index(&mut mesh.skin.joints, n)).collect();
        // A skin without joints binds nothing.
        let of = |j: u16| to.get(usize::from(j)).copied().unwrap_or(0);
        let bound = p.skin.into_iter().map(|b| Blend { bones: b.bones.map(of), ..b }).collect();
        fill(&mut mesh.skin.vertices, bound, (base, count), Blend::default());
        mesh.positions.extend(p.positions);
        mesh.parts.extend(std::iter::repeat_n(part, count));
        mesh.indices.extend(p.indices.into_iter().map(|i| i + base as u32));
    }

    fn finish(mut self, dir: &Path, wanted: bool) -> Result<ModelFile> {
        if self.out.meshes.is_empty() {
            bail!("the file has no triangles");
        }
        if !list(self.doc, "animations").is_empty() {
            self.note("animations are left out: a model file has none".to_owned());
        }
        if !wanted {
            return Ok(self.out);
        }
        for (i, name) in self.names.iter().enumerate() {
            if !self.out.meshes.iter().any(|m| m.material == *name) {
                continue;
            }
            match pictures::of_material(self.doc, &self.buffers, dir, (i, name)) {
                Ok(Some(picture)) => {
                    self.out.pictures.insert(name.clone(), picture);
                }
                Ok(None) => {}
                Err(e) => bail!(e.context(format!("texture of material {name}"))),
            }
        }
        Ok(self.out)
    }
}

/// Adds the values of a primitive's vertices; `none` for those that have none, where others have.
fn fill<T: Copy>(list: &mut Vec<T>, new: Vec<T>, (base, count): (usize, usize), none: T) {
    if new.is_empty() && list.is_empty() {
        return;
    }
    list.resize(base, none);
    list.extend(new);
    list.resize(base + count, none);
}

/// The place of `name` among a mesh's joints, added if new.
fn joint_index(joints: &mut Vec<String>, name: &str) -> u16 {
    let at = joints.iter().position(|j| j == name).unwrap_or_else(|| {
        joints.push(name.to_owned());
        joints.len() - 1
    });
    at.min(usize::from(u16::MAX)) as u16
}

/// The corners of a list, strip or fan as single triangles.
fn triangles(corners: Vec<u32>, mode: usize) -> Vec<u32> {
    match mode {
        4 => {
            let mut corners = corners;
            corners.truncate(corners.len() / 3 * 3);
            corners
        }
        // Every other triangle of a strip runs the other way.
        5 => (corners.windows(3).enumerate())
            .flat_map(|(i, t)| if i % 2 == 0 { [t[0], t[1], t[2]] } else { [t[1], t[0], t[2]] })
            .collect(),
        _ => corners.windows(2).skip(1).flat_map(|t| [corners[0], t[0], t[1]]).collect(),
    }
}

fn same_place(a: &Mat4, b: &Mat4) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= SAME_PLACE)
}

/// Face normals averaged per vertex.
fn smooth(positions: &[[f32; 3]], indices: &[u32]) -> Vec<[f32; 3]> {
    let mesh = rage_formats::ydr_write::NewMesh {
        positions: positions.to_vec(),
        indices: indices.to_vec(),
        ..Default::default()
    };
    rage_formats::ydr_write::smooth_normals(&mesh)
}

/// The joints of a skin: their names, and what takes a vertex bound to each from the file to the game.
struct Joints {
    names: Vec<String>,
    bind: Vec<Mat4>,
}

impl Joints {
    fn read(doc: &Value, buffers: &Buffers, nodes: &Nodes, skin: usize) -> Result<Self> {
        let skin = item(doc, "skins", skin)?;
        let mut out = Self { names: Vec::new(), bind: Vec::new() };
        let joints = list(skin, "joints");
        ensure!(joints.len() <= usize::from(u16::MAX), "a skin has too many joints");
        let inverse = match index(&skin["inverseBindMatrices"])? {
            Some(a) => buffers.floats::<16>(a, joints.len())?,
            None => vec![math::IDENTITY; joints.len()],
        };
        for (joint, inverse) in joints.iter().zip(inverse) {
            let n = index(joint)?.context("a skin without joints")?;
            let node = item(doc, "nodes", n)?;
            out.names.push(node["name"].as_str().unwrap_or("").to_owned());
            let world = math::mul(&Y_UP_TO_Z_UP, &nodes.world[n]);
            out.bind.push(math::mul(&world, &inverse));
        }
        Ok(out)
    }
}

/// Moves a primitive to where the game has it. A skinned one stands where its joints put it, not its node;
/// with the joints in the pose it was bound in, that is one place for all of its vertices. `aside`: see [`Reader::aside`].
fn place(mut p: Primitive, node: &Mat4, aside: Option<&Mat4>, skin: Option<&Joints>) -> Primitive {
    let standing = |at: &Mat4| if aside.is_some_and(|a| same_place(a, at)) { math::IDENTITY } else { *at };
    let Some(skin) = skin.filter(|_| !p.skin.is_empty()) else {
        move_by(&mut p, &standing(node));
        return p;
    };
    let mut used = vec![false; skin.bind.len()];
    for b in &p.skin {
        (0..4).filter(|&k| b.weights[k] > 0.0).for_each(|k| used[usize::from(b.bones[k])] = true);
    }
    let mut binds = skin.bind.iter().zip(&used).filter(|(_, u)| **u).map(|(m, _)| m);
    let Some(first) = binds.next() else {
        move_by(&mut p, &standing(node));
        return p;
    };
    if binds.all(|m| same_place(m, first)) {
        // The node's own matrix is exact where the joints' product only comes close.
        let to = if same_place(first, node) { *node } else { *first };
        move_by(&mut p, &standing(&to));
        return p;
    }
    let blended: Vec<Mat4> = p.skin.iter().map(|b| blend_of(b, &skin.bind, node)).collect();
    for (v, m) in p.positions.iter_mut().zip(&blended) {
        *v = math::transform_point(m, *v);
    }
    for (n, m) in p.normals.iter_mut().zip(&blended) {
        *n = unit(math::transform_dir(m, *n));
    }
    p
}

/// The weighted matrix of a vertex; one bound to nothing stands where its node does.
fn blend_of(b: &Blend, bind: &[Mat4], node: &Mat4) -> Mat4 {
    if b.weights.iter().all(|w| *w <= 0.0) {
        return *node;
    }
    std::array::from_fn(|i| (0..4).map(|k| b.weights[k] * bind[usize::from(b.bones[k])][i]).sum())
}

fn unit(v: [f32; 3]) -> [f32; 3] {
    let len = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if len > 1e-12 { v.map(|x| x / len) } else { [0.0, 0.0, 1.0] }
}

/// Moves a primitive by `m`; one that mirrors turns its triangles round.
fn move_by(p: &mut Primitive, m: &Mat4) {
    if *m == math::IDENTITY {
        return;
    }
    // Normals go with the inverse transpose, up to a factor the matrix of cofactors.
    let c = |a: usize, b: usize, c: usize, d: usize| m[a] * m[d] - m[b] * m[c];
    let cofactors = [
        [c(5, 6, 9, 10), c(6, 4, 10, 8), c(4, 5, 8, 9)],
        [c(9, 10, 1, 2), c(10, 8, 2, 0), c(8, 9, 0, 1)],
        [c(1, 2, 5, 6), c(2, 0, 6, 4), c(0, 1, 4, 5)],
    ];
    let mirrored = (0..3).map(|k| m[k] * cofactors[0][k]).sum::<f32>() < 0.0;
    let sign = if mirrored { -1.0 } else { 1.0 };
    for v in &mut p.positions {
        *v = math::transform_point(m, *v);
    }
    for n in &mut p.normals {
        *n = unit(std::array::from_fn(|k| sign * (0..3).map(|a| n[a] * cofactors[a][k]).sum::<f32>()));
    }
    if mirrored {
        p.indices.as_chunks_mut::<3>().0.iter_mut().for_each(|t| t.swap(1, 2));
    }
}

/// The picture a name stands for in the game.
fn picture((name, width, height, rgba): (&str, u32, u32, Vec<u8>)) -> Picture {
    Picture { name: texture_name(name), width, height, rgba, colour_only: false }
}

#[cfg(test)]
mod tests;
