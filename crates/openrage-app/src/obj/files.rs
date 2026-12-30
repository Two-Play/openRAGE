//! Reading the model files an import takes: Wavefront OBJ, and glTF (`.glb`, `.gltf`).

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result, bail};
use rage_formats::math::Mat4;
use rage_formats::texture::Texture;

use super::{MtlMaterial, ObjMesh, gltf, materials, read_png, texture_name};

/// The largest model file that is read.
const MAX_FILE: u64 = 1 << 30;

/// A material's picture, decoded.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Made from the material's colour: the file has no picture.
    pub colour_only: bool,
}

impl Picture {
    /// Whether this is the picture a glTF export makes of the dirt texture `base`: named after it and its mask.
    pub(super) fn is_dirt_of(&self, base: &str) -> bool {
        let mask = self.name.strip_prefix(base).and_then(|rest| rest.strip_prefix(super::skin::DIRT));
        mask.is_some_and(|m| !m.is_empty() && m.bytes().all(|b| b.is_ascii_digit() || b == b'_'))
    }

    /// The picture as a texture of the game's.
    pub fn texture(&self) -> Result<Texture> {
        Ok(rage_formats::ydr_write::texture_from_rgba(&self.name, self.width, self.height, &self.rgba)?)
    }

    /// A small white one of the same name.
    pub(super) fn blank(self) -> Self {
        const SIDE: u32 = 4;
        Self { width: SIDE, height: SIDE, rgba: vec![255; (SIDE * SIDE * 4) as usize], ..self }
    }

    /// A small picture of one colour, for a material that has only that.
    pub(super) fn of_colour(material: &str, colour: [f32; 3]) -> Self {
        const SIDE: u32 = 4;
        let px = colour.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
        let rgba = (0..SIDE * SIDE).flat_map(|_| [px[0], px[1], px[2], 255]).collect();
        Self { name: format!("{}_colour", texture_name(material)), width: SIDE, height: SIDE, rgba, colour_only: true }
    }
}

/// What a model file has.
#[derive(Default)]
pub struct ModelFile {
    pub meshes: Vec<ObjMesh>,
    /// The materials' pictures, by material name.
    pub pictures: HashMap<String, Picture>,
    /// What of the file is not used, in words.
    pub notes: Vec<String>,
}

/// Whether a file of this name can be read as a model.
pub fn is_model_file(path: &Path) -> bool {
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase());
    matches!(ext.as_deref(), Some("obj" | "glb" | "gltf"))
}

/// Reads the model file at `path`; with `pictures` also those of its materials. `placed`: where an export puts
/// parts only to show them side by side, by name; glTF parts standing there are taken back.
pub fn read(path: &Path, pictures: bool, placed: &HashMap<String, Mat4>) -> Result<ModelFile> {
    let named = || format!("reading {}", path.display());
    let size = std::fs::metadata(path).with_context(named)?.len();
    if size > MAX_FILE {
        bail!("{} is larger than 1 GB", path.display());
    }
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("obj")) {
        return read_obj(path, pictures).with_context(named);
    }
    if !is_model_file(path) {
        bail!("{}: a model file is an .obj, .glb or .gltf", path.display());
    }
    let data = std::fs::read(path).with_context(named)?;
    gltf::read(&data, folder(path), pictures, placed).with_context(named)
}

fn folder(path: &Path) -> &Path {
    path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."))
}

fn read_obj(path: &Path, pictures: bool) -> Result<ModelFile> {
    // Old programs write names in other encodings; only the names suffer.
    let text = String::from_utf8_lossy(&std::fs::read(path)?).into_owned();
    let mut out = ModelFile { meshes: super::read(&text)?, ..Default::default() };
    if !pictures {
        return Ok(out);
    }
    for (material, mtl) in materials(&text, folder(path)) {
        if let Some(picture) = obj_picture(&material, mtl)? {
            out.pictures.insert(material, picture);
        }
    }
    Ok(out)
}

/// The picture of an OBJ material, or a small one of its colour.
fn obj_picture(material: &str, mtl: MtlMaterial) -> Result<Option<Picture>> {
    Ok(match (mtl.texture, mtl.colour) {
        (Some(png), _) => {
            let name = texture_name(&png.file_stem().unwrap_or_default().to_string_lossy());
            let (width, height, rgba) = read_png(&png).with_context(|| format!("texture of material {material}"))?;
            Some(Picture { name, width, height, rgba, colour_only: false })
        }
        (None, Some(colour)) => Some(Picture::of_colour(material, colour)),
        (None, None) => None,
    })
}
