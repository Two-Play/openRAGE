//! The openFormats of GTA IV, another text form than GTA V's.
//!
//! The layout follows files OpenIV wrote (props with their `.odr`, `.oft`,
//! `.child`, `.mesh`, `.skel` and `.light`) and the parameter list of its own
//! shader table ([`shaders`]):
//!
//! * a file starts with `Version <major> <minor>`; blocks and values follow
//!   without braces around them (a mesh and an `.odd` have them), names are
//!   case-insensitive, paths relative to the file with backslashes;
//! * `.odr`: `shadinggroup` with a line per shader, `skel`, `lodgroup`
//!   (`high`/`med`/`low`/`vlow` with the number of models, each model's
//!   `.mesh` and bone, and the distance, or `none` and the distance), `light`;
//! * `.mesh`: `Skinned`, `Bounds` (spheres: around everything when there are
//!   several geometries, then one per geometry), then a `Mtl <shader>` per
//!   geometry with `Prim 0`, `Idx` (15 per line) and `Verts`: position,
//!   normal, colour (as it is stored: blue green red alpha), tangent and six texture
//!   coordinates; skinned ones have weights and bones after the normal and
//!   two texture coordinates;
//! * `.skel`: the bones as a tree ([`skeleton`]);
//! * `.oft`: the physics (`fragments`, a tree of groups and their
//!   `.child` files with a drawable and its collision), `drawable`, the
//!   matrices of the children, `light` ([`fragment`]);
//! * `.odd`: a `gtaDrawable <name>` block per drawable; `.otd`: a
//!   `grcTexture` block per texture.

use rage_resource::{Resource, ResourceError};

use super::text::{Writer, num, nums};
use super::write::{ExportedFile, file_stem};
use crate::drawable::{bad, floats};
use crate::model::wdr::{ptr, valid};
use crate::texture::Texture;
use crate::wdr::embedded_textures;
use crate::wdr_write::{StoredGeometry, StoredModel, StoredVertex, UV_SETS, places, stored_at};
use crate::ydr_write::Place;

mod bound;
mod fragment;
mod parse;
mod shaders;
mod skeleton;

pub use fragment::{ChildDrawable, child_drawables};
pub use parse::{ReadDrawable, ReadLevel, parse_odd, parse_odr, parse_oft, parse_otd};
pub(crate) use shaders::param_name;
pub use shaders::{ShaderLine, Value, shader_lines};
pub use skeleton::bone_names;

const LEVELS: [&str; 4] = ["high", "med", "low", "vlow"];

/// How many texture coordinates a line of a `.mesh` has.
pub const FIXED_UVS: usize = 6;
pub const SKINNED_UVS: usize = 2;

/// Finds the name of a hash.
pub type Names<'a> = &'a dyn Fn(u32) -> Option<String>;

fn version(major: u32, minor: u32) -> Writer {
    let mut w = Writer::default();
    w.line(format!("Version {major} {minor}"));
    w
}

fn finish(path: String, w: Writer) -> ExportedFile {
    ExportedFile { path, data: w.out.into_bytes() }
}

/// A name as part of a file name, its capitals kept.
fn part(name: &str) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"_-.+".contains(&b);
    let text: String =
        name.bytes().map(|b| if plain(b) { (b as char).to_string() } else { format!("%{b:02x}") }).collect();
    if text.is_empty() { "unnamed".to_owned() } else { text }
}

/// Where the files of a drawable go and what they are called.
struct Files<'a> {
    /// The folder the text naming them is in (empty: the export folder).
    base: &'a str,
    /// Their folder, relative to that text.
    dir: &'a str,
    stem: &'a str,
}

impl Files<'_> {
    fn path(&self, name: &str) -> String {
        [self.base, self.dir, name].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join("/")
    }

    /// As the text names it.
    fn named(&self, name: &str) -> String {
        format!("{}\\{name}", self.dir)
    }
}

/// A drawable (`.wdr`): `<name>.odr` and the folder `<name>/`.
pub fn export_odr(res: &Resource, name: &str) -> Result<Vec<ExportedFile>, ResourceError> {
    let stem = file_stem(name);
    let files = Files { base: "", dir: &stem, stem: &stem };
    let mut out = textures(res, &files)?;
    let mut w = version(110, 12);
    drawable(&mut w, res, (Resource::ROOT, Some(Place::Main)), &files, &mut out)?;
    lights(&mut w, res, Resource::ROOT + LIGHTS_DRAWABLE, &files, &mut out)?;
    out.push(finish(format!("{stem}.odr"), w));
    Ok(out)
}

/// A drawable dictionary (`.wdd`): `<name>.odd` and the folder `<name>/`.
pub fn export_odd(res: &Resource, name: &str, names: Names) -> Result<Vec<ExportedFile>, ResourceError> {
    let stem = file_stem(name);
    let hashes = crate::wdr_write::entry_hashes(res)?;
    let (mut w, mut out) = (version(110, 12), Vec::new());
    w.open();
    for (hash, (root, place)) in hashes.into_iter().zip(places(res)?) {
        let name = drawable_name(hash, names);
        w.line(format!("gtaDrawable {name}"));
        w.open();
        let files = Files { base: "", dir: &stem, stem: &name };
        drawable(&mut w, res, (root, Some(place)), &files, &mut out)?;
        w.close();
    }
    w.close();
    out.push(finish(format!("{stem}.odd"), w));
    Ok(out)
}

/// What a drawable of a dictionary is called in the files: its name, else its hash.
fn drawable_name(hash: u32, names: Names) -> String {
    let fits = |n: &String| part(n) == *n && rage_core::hash::joaat(n) == hash;
    names(hash).filter(fits).unwrap_or_else(|| format!("0x{hash:08X}"))
}

/// A fragment (`.wft`): `<name>.oft` and the folder `<name>/`.
pub fn export_oft(res: &Resource, name: &str) -> Result<Vec<ExportedFile>, ResourceError> {
    fragment::export(res, &file_stem(name))
}

/// A texture dictionary (`.wtd`): `<name>.otd` and the folder `<name>/` with a `.dds` per texture.
pub fn export_otd(name: &str, textures: &[Texture]) -> Vec<ExportedFile> {
    let stem = file_stem(name);
    let files = Files { base: "", dir: &stem, stem: &stem };
    let mut out = dds_files(textures, &files);
    let mut w = version(8, 10);
    w.open();
    for t in textures {
        w.block("grcTexture", |w| {
            w.line("Type regular");
            w.line(format!("Name {}", files.named(&dds_name(t))));
            w.line(format!("MipMaps {}", t.levels));
            w.line(format!("PixelFormat {}", pixel_format(t.format)));
        });
    }
    w.close();
    out.push(finish(format!("{stem}.otd"), w));
    out
}

fn pixel_format(format: crate::texture::Format) -> String {
    use crate::texture::Format;
    match format {
        Format::BC1_UNORM => "DXT1".into(),
        Format::BC2_UNORM => "DXT3".into(),
        Format::BC3_UNORM => "DXT5".into(),
        other => format!("{other:?}").to_ascii_uppercase(),
    }
}

fn dds_name(t: &Texture) -> String {
    format!("{}.dds", part(&t.name))
}

fn dds_files(textures: &[Texture], files: &Files) -> Vec<ExportedFile> {
    let file = |t: &Texture| ExportedFile { path: files.path(&dds_name(t)), data: crate::dds::to_dds(t) };
    textures.iter().map(file).collect()
}

/// The textures inside a `.wdr`.
fn textures(res: &Resource, files: &Files) -> Result<Vec<ExportedFile>, ResourceError> {
    let Some(inside) = embedded_textures(res, Resource::ROOT) else { return Ok(Vec::new()) };
    Ok(dds_files(&crate::ytd::parse_gta4_at(res, inside.root)?.textures, files))
}

/// The contents of a drawable: its shaders, skeleton and detail levels.
/// Without a `place` it has no meshes.
fn drawable(
    w: &mut Writer,
    res: &Resource,
    (root, place): (u64, Option<Place>),
    files: &Files,
    out: &mut Vec<ExportedFile>,
) -> Result<(), ResourceError> {
    let lines = shader_lines(res, root)?;
    if !lines.is_empty() {
        w.block("shadinggroup", |w| {
            w.block(format!("Shaders {}", lines.len()), |w| {
                lines.iter().for_each(|l| w.line(l.text(files.dir)));
            });
        });
    }
    let skeleton = ptr(res, root + 0x0C)?;
    if valid(res, skeleton) && !matches!(place, Some(Place::Child(_))) {
        let name = format!("{}.skel", files.stem);
        w.block("skel", |w| w.line(format!("skel {}", files.named(&name))));
        out.push(finish(files.path(&name), skeleton::text(res, skeleton)?));
    }
    levels(w, res, (root, place), files, out)
}

fn levels(
    w: &mut Writer,
    res: &Resource,
    (root, place): (u64, Option<Place>),
    files: &Files,
    out: &mut Vec<ExportedFile>,
) -> Result<(), ResourceError> {
    let stored = place.map(|p| stored_at(res, p)).transpose()?.unwrap_or_default();
    let [centre, min, max]: [[f32; 3]; 3] =
        [floats(res, root + 0x10)?, floats(res, root + 0x20)?, floats(res, root + 0x30)?];
    let distances: [f32; 4] = floats(res, root + 0x50)?;
    let [radius]: [f32; 1] = floats(res, root + 0x70)?;
    w.line("lodgroup");
    w.open();
    for (k, level) in LEVELS.iter().enumerate() {
        let models = stored.get(k).map(Vec::as_slice).unwrap_or_default();
        if models.is_empty() {
            w.line(format!("{level} none {}", num(distances[k])));
            continue;
        }
        let mut line = format!("{level} {}", models.len());
        for (i, m) in models.iter().enumerate() {
            let number = if models.len() == 1 { String::new() } else { format!("_{i}") };
            let name = format!("{}_{level}{number}.mesh", files.stem);
            line.push_str(&format!(" {} {}", files.named(&name), m.number));
            out.push(finish(files.path(&name), mesh(m)));
        }
        w.line(format!("{line} {}", num(distances[k])));
    }
    w.line(format!("center {}", nums(&centre)));
    w.line(format!("AABBMin {}", nums(&min)));
    w.line(format!("AABBMax {}", nums(&max)));
    w.line(format!("radius {}", num(radius)));
    w.close();
    Ok(())
}

fn mesh(m: &StoredModel) -> Writer {
    let mut w = version(11, 13);
    w.open();
    w.line(format!("Skinned {}", u8::from(m.skinned)));
    if !m.skinned {
        w.block(format!("Bounds {}", m.spheres.len()), |w| m.spheres.iter().for_each(|s| w.line(nums(s))));
    }
    for g in &m.geometries {
        w.block(format!("Mtl {}", g.shader), |w| {
            w.block("Prim 0", |w| {
                w.block(format!("Idx {}", g.indices.len()), |w| {
                    let row = |r: &[u16]| r.iter().map(u16::to_string).collect::<Vec<_>>().join(" ");
                    g.indices.chunks(15).for_each(|r| w.line(row(r)));
                });
                w.block(format!("Verts {}", g.vertices.len()), |w| {
                    let empty = Empty::of(g);
                    g.vertices.iter().for_each(|v| w.line(vertex(v, m.skinned, &empty)));
                });
            });
        });
    }
    w.close();
    w
}

/// What no vertex of a mesh has: OpenIV writes it as `0.0`.
struct Empty {
    tangent: bool,
    uvs: [bool; UV_SETS],
}

impl Empty {
    fn of(g: &StoredGeometry) -> Self {
        let none = |has: &dyn Fn(&StoredVertex) -> bool| !g.vertices.iter().any(has);
        Self {
            tangent: none(&|v| v.tangent != [0.0; 4]),
            uvs: std::array::from_fn(|k| none(&|v| v.uvs[k] != [0.0; 2])),
        }
    }
}

fn vertex(v: &StoredVertex, skinned: bool, empty: &Empty) -> String {
    let mut parts = vec![nums(&v.position), nums(&v.normal)];
    if skinned {
        parts.push(nums(&v.weights));
        parts.push(v.bones.map(|b| b.to_string()).join(" "));
    }
    parts.push(v.colour.map(|c| c.to_string()).join(" "));
    parts.push(if empty.tangent { "0.0 0.0 0.0 0.0".into() } else { nums(&v.tangent) });
    let uvs = if skinned { SKINNED_UVS } else { FIXED_UVS };
    let uv = |(uv, none): (&[f32; 2], &bool)| if *none { "0.0 0.0".into() } else { nums(uv) };
    parts.extend(v.uvs[..uvs].iter().zip(&empty.uvs).map(uv));
    parts.join(" / ")
}

/// Where a `.wdr` and a `.wft` have their list of lights.
const LIGHTS_DRAWABLE: u64 = 0x80;
const LIGHTS_FRAGMENT: u64 = 0x210;
const LIGHT_SIZE: u64 = 0x6C;

/// The lights listed at `list`, in a file of their own.
fn lights(
    w: &mut Writer,
    res: &Resource,
    list: u64,
    files: &Files,
    out: &mut Vec<ExportedFile>,
) -> Result<(), ResourceError> {
    let (first, count) = (ptr(res, list)?, u64::from(res.u16(list + 4)?));
    if count == 0 || !valid(res, first) {
        return Ok(());
    }
    let mut text = version(1, 10);
    text.open();
    for i in 0..count {
        light(&mut text, res, i, first + i * LIGHT_SIZE)?;
    }
    text.close();
    let name = format!("{}.light", files.stem);
    w.block("light", |w| w.line(format!("light {}", files.named(&name))));
    out.push(finish(files.path(&name), text));
    Ok(())
}

fn light(w: &mut Writer, res: &Resource, index: u64, at: u64) -> Result<(), ResourceError> {
    w.line(format!("Attribute {index}"));
    w.open();
    for (name, offset) in [("Position", 0x04), ("Direction", 0x10), ("Origin", 0x1C)] {
        w.line(format!("{name} {}", nums(&floats::<3>(res, at + offset)?)));
    }
    let colour: Vec<String> = res.bytes(at + 0x28, 4)?.iter().map(u8::to_string).collect();
    w.line(format!("Color {}", colour.join(" ")));
    let numbers = ["_f28", "_f2C", "_f30", "Distance", "Range", "CoronaSize", "HotSpot", "Falloff"];
    for (name, value) in numbers.iter().zip(floats::<8>(res, at + 0x2C)?) {
        w.line(format!("{name} {}", num(value)));
    }
    for (name, offset) in [("Flags", 0x4C), ("CoronaHash", 0x50), ("LuminescenceHash", 0x54)] {
        w.line(format!("{name} {}", res.u32(at + offset)?));
    }
    let flags = res.u8(at + 0x58)?;
    let set: String = (0..8).filter(|k| flags >> k & 1 != 0).map(|k| format!(" f{k}")).collect();
    w.line(format!("TypeFlags{set}"));
    w.line(match res.u8(at + 0x5B)? {
        1 => "Type Omni".to_owned(),
        2 => "Type Spot".to_owned(),
        other => format!("Type {other}"),
    });
    for (name, value) in ["_f58", "_f5C", "_f60"].iter().zip(floats::<3>(res, at + 0x5C)?) {
        w.line(format!("{name} {}", num(value)));
    }
    w.line(format!("BoneID {}", res.u16(at + 0x68)?));
    w.line(format!("_f66 {}", res.u16(at + 0x6A)?));
    w.close();
    Ok(())
}

/// Where a fragment has its main drawable.
pub fn main_drawable(res: &Resource) -> Result<u64, ResourceError> {
    need(res, ptr(res, Resource::ROOT + 0xB4)?, "the fragment's drawable")
}

/// Where the drawables of a dictionary are.
pub fn dictionary_drawables(res: &Resource) -> Result<Vec<u64>, ResourceError> {
    Ok(places(res)?.into_iter().map(|(root, _)| root).collect())
}

fn need(res: &Resource, p: u64, what: &str) -> Result<u64, ResourceError> {
    if valid(res, p) { Ok(p) } else { Err(bad(format!("{what} is missing"))) }
}

#[cfg(test)]
mod tests;
