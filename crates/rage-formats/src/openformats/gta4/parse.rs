//! Reading GTA IV's openFormats: what an import takes from them, the
//! shader lines, the names of the bones, the meshes and the textures.

use rage_resource::ResourceError;

use super::super::parse::{Source, dir_of, in_file, resolve, stem_of};
use super::super::text::{self, Node, parse_f32};
use super::super::write::name_of_file_stem;
use super::LEVELS;
use crate::drawable::bad;
use crate::texture::Texture;
use crate::wdr_write::{StoredGeometry, StoredModel, StoredVertex};

/// A detail level: its distance and its models, whose `bone` is not known yet.
#[derive(Debug, Clone, Default)]
pub struct ReadLevel {
    pub distance: f32,
    pub models: Vec<StoredModel>,
}

/// A drawable of the files.
#[derive(Debug, Clone, Default)]
pub struct ReadDrawable {
    /// Its name; a fragment's child's as its file is called.
    pub name: String,
    /// Per shader the words of its line: the preset, then the parameters.
    pub shaders: Vec<Vec<String>>,
    /// The names of the bones by index; empty without a `.skel`.
    pub bones: Vec<String>,
    pub levels: [ReadLevel; 4],
    /// The `.dds` files its shaders name.
    pub textures: Vec<Texture>,
}

struct Files<'a> {
    src: Source<'a>,
    /// The folder of the text being read.
    dir: String,
}

/// The lines of a file after its version.
fn document(src: Source, path: &str) -> Result<Node, ResourceError> {
    let data = src(path)?;
    in_file(path, text::parse_open(&String::from_utf8_lossy(&data)))
}

fn load<T>(
    src: Source,
    path: &str,
    read: impl FnOnce(&Files, &Node) -> Result<T, ResourceError>,
) -> Result<T, ResourceError> {
    let files = Files { src, dir: dir_of(path).to_owned() };
    in_file(path, read(&files, &document(src, path)?))
}

/// An `.odr`.
pub fn parse_odr(src: Source, path: &str) -> Result<ReadDrawable, ResourceError> {
    let mut d = load(src, path, drawable)?;
    d.name = stem_of(path);
    Ok(d)
}

/// An `.odd`: its drawables with their names.
pub fn parse_odd(src: Source, path: &str) -> Result<Vec<ReadDrawable>, ResourceError> {
    load(src, path, |files, root| {
        let one = |n: &Node| {
            let mut d = drawable(files, n)?;
            d.name = n.arg(0)?.to_owned();
            Ok(d)
        };
        root.all("gtaDrawable").map(one).collect()
    })
}

/// An `.oft`: the drawable and those of the children.
pub fn parse_oft(src: Source, path: &str) -> Result<(ReadDrawable, Vec<ReadDrawable>), ResourceError> {
    load(src, path, |files, root| {
        let main = root.get("drawable").map(|n| drawable(files, n)).transpose()?.unwrap_or_default();
        let mut children = Vec::new();
        if let Some(physics) = root.get("fragments") {
            child_files(files, physics, &mut children)?;
        }
        Ok((ReadDrawable { name: stem_of(path), ..main }, children))
    })
}

/// The `.child` files of the groups below `node`.
fn child_files(files: &Files, node: &Node, out: &mut Vec<ReadDrawable>) -> Result<(), ResourceError> {
    for child in node.all("child") {
        for name in child.args().iter().filter(|a| !a.eq_ignore_ascii_case("null")) {
            let path = resolve(&files.dir, name);
            let read = |files: &Files, root: &Node| drawable(files, root.get("drawable").unwrap_or(root));
            out.push(ReadDrawable { name: stem_of(&path), ..load(files.src, &path, read)? });
        }
    }
    node.all("group").try_for_each(|g| child_files(files, g, out))
}

/// The textures of an `.otd`.
pub fn parse_otd(src: Source, path: &str) -> Result<Vec<Texture>, ResourceError> {
    load(src, path, |files, root| {
        let one = |n: &Node| {
            let name = n.get("Name").ok_or_else(|| bad(format!("line {}: a texture without a Name", n.line)))?;
            texture(files, name.arg(0)?)
        };
        root.all("grcTexture").map(one).collect()
    })
}

fn texture(files: &Files, name: &str) -> Result<Texture, ResourceError> {
    let path = resolve(&files.dir, name);
    let data = (files.src)(&path)?;
    crate::dds::from_dds(&name_of_file_stem(&stem_of(&path)), &data).map_err(|e| bad(format!("{path}: {e}")))
}

fn drawable(files: &Files, node: &Node) -> Result<ReadDrawable, ResourceError> {
    let mut d = ReadDrawable::default();
    if let Some(shaders) = node.get("shadinggroup").and_then(|n| n.get("Shaders")) {
        d.shaders = shaders.children().iter().map(|n| n.words.clone()).collect();
    }
    let mut named: Vec<&str> = Vec::new();
    for word in d.shaders.iter().flat_map(|s| s.iter().skip(1)) {
        let is_file = word.to_ascii_lowercase().ends_with(".dds");
        if is_file && !named.iter().any(|n| n.eq_ignore_ascii_case(word)) {
            named.push(word);
        }
    }
    d.textures = named.into_iter().map(|n| texture(files, n)).collect::<Result<_, _>>()?;
    if let Some(name) = node.get("skel").and_then(|n| n.get("skel")) {
        d.bones = load(files.src, &resolve(&files.dir, name.arg(0)?), |_, root| bones(root))?;
    }
    let levels = node.get("lodgroup").ok_or_else(|| bad("no lodgroup"))?;
    for (level, name) in d.levels.iter_mut().zip(LEVELS) {
        if let Some(line) = levels.get(name) {
            *level = read_level(files, line)?;
        }
    }
    Ok(d)
}

/// The names of the bones, each at its index.
fn bones(root: &Node) -> Result<Vec<String>, ResourceError> {
    fn add(node: &Node, out: &mut Vec<(usize, String)>) -> Result<(), ResourceError> {
        for bone in node.all("bone") {
            let index = bone.get("Index").ok_or_else(|| bad(format!("line {}: a bone without Index", bone.line)))?;
            out.push((index.int()?, bone.arg(0)?.to_owned()));
            bone.get("Children").map_or(Ok(()), |c| add(c, out))?;
        }
        Ok(())
    }
    let mut out = Vec::new();
    add(root, &mut out)?;
    out.sort();
    if out.iter().enumerate().any(|(i, (k, _))| i != *k) {
        return Err(bad("the bones are not numbered from 0 without gaps"));
    }
    Ok(out.into_iter().map(|(_, name)| name).collect())
}

/// `high <count> <mesh> <bone> … <distance>`, or `high none <distance>`.
fn read_level(files: &Files, line: &Node) -> Result<ReadLevel, ResourceError> {
    let mut level = ReadLevel::default();
    let mut words = line.args();
    if !line.arg(0)?.eq_ignore_ascii_case("none") {
        let count: usize = line.int()?;
        let models = words.get(1..count.saturating_mul(2).saturating_add(1));
        let models = models.ok_or_else(|| bad(format!("line {}: {count} models are not all there", line.line)))?;
        for pair in models.as_chunks::<2>().0 {
            let mut model = load(files.src, &resolve(&files.dir, &pair[0]), |_, root| mesh(root))?;
            model.number =
                pair[1].parse().map_err(|_| bad(format!("line {}: {} is not a bone", line.line, pair[1])))?;
            level.models.push(model);
        }
        words = &words[count * 2..];
    }
    if let Some(distance) = words.get(1) {
        level.distance = parse_f32(distance, line.line)?;
    }
    Ok(level)
}

fn mesh(root: &Node) -> Result<StoredModel, ResourceError> {
    let skinned = root.get("Skinned").map(Node::int::<u8>).transpose()?.is_some_and(|v| v != 0);
    let mut m = StoredModel { skinned, ..Default::default() };
    for material in root.all("Mtl") {
        let shader = material.int()?;
        for prim in material.all("Prim") {
            let get = |key: &str| prim.get(key).ok_or_else(|| bad(format!("line {}: no {key}", prim.line)));
            let mut indices = Vec::new();
            for row in get("Idx")?.children() {
                for word in &row.words {
                    indices.push(word.parse().map_err(|_| bad(format!("line {}: {word} is no index", row.line)))?);
                }
            }
            let vertices = get("Verts")?.children().iter().map(|n| vertex(n, skinned)).collect::<Result<_, _>>()?;
            m.geometries.push(StoredGeometry { shader, indices, vertices });
        }
    }
    Ok(m)
}

fn vertex(line: &Node, skinned: bool) -> Result<StoredVertex, ResourceError> {
    let mut parts = line.words.split(|w| w == "/");
    let mut next = |out: &mut [f32]| -> Result<(), ResourceError> {
        let words = parts.next().unwrap_or_default();
        if words.len() < out.len() {
            return Err(bad(format!("line {}: a vertex with too few numbers", line.line)));
        }
        out.iter_mut().zip(words).try_for_each(|(o, w)| {
            *o = parse_f32(w, line.line)?;
            Ok(())
        })
    };
    let mut v = StoredVertex::default();
    next(&mut v.position)?;
    next(&mut v.normal)?;
    let (mut bones, mut colour) = ([0.0; 4], [0.0; 4]);
    if skinned {
        next(&mut v.weights)?;
        next(&mut bones)?;
    }
    next(&mut colour)?;
    next(&mut v.tangent)?;
    let sets = if skinned { super::SKINNED_UVS } else { super::FIXED_UVS };
    v.uvs[..sets].iter_mut().try_for_each(|uv| next(uv))?;
    v.bones = bones.map(|b| b as u16);
    v.colour = colour.map(|c| c.clamp(0.0, 255.0) as u8);
    Ok(v)
}
