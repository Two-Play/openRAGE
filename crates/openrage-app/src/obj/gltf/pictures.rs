//! The colour pictures of a glTF file's materials.

use std::path::Path;

use anyhow::{Context, Result};
use serde_json::Value;

use super::access::{Buffers, beside, read_uri};
use super::{Picture, index, item, list, picture};

/// The largest side of a picture that is decoded; the games' textures stop there.
const MAX_SIDE: u32 = 8192;

/// Which texture coordinates a material's colour picture uses, and how it moves them (`KHR_texture_transform`).
#[derive(Debug, PartialEq)]
pub(super) struct Placing {
    pub(super) set: usize,
    offset: [f32; 2],
    rotation: f32,
    scale: [f32; 2],
}

impl Default for Placing {
    fn default() -> Self {
        Self { set: 0, offset: [0.0; 2], rotation: 0.0, scale: [1.0; 2] }
    }
}

impl Placing {
    pub(super) fn of(doc: &Value, material: Option<usize>) -> Result<Self> {
        let Some(material) = material else { return Ok(Self::default()) };
        let info = &item(doc, "materials", material)?["pbrMetallicRoughness"]["baseColorTexture"];
        let change = &info["extensions"]["KHR_texture_transform"];
        let number = |v: &Value, none: f32| v.as_f64().map_or(none, |v| v as f32);
        let pair = |key: &str, none: f32| [0, 1].map(|k| number(&change[key][k], none));
        Ok(Self {
            set: index(&change["texCoord"])?.or(index(&info["texCoord"])?).unwrap_or(0),
            offset: pair("offset", 0.0),
            rotation: number(&change["rotation"], 0.0),
            scale: pair("scale", 1.0),
        })
    }

    /// The games have no such setting: the coordinates themselves are moved. Scaled, then turned
    /// counter-clockwise (`v` points down), then shifted.
    pub(super) fn apply(&self, uvs: &mut [[f32; 2]]) {
        if *self == (Self { set: self.set, ..Self::default() }) {
            return;
        }
        let (sin, cos) = self.rotation.sin_cos();
        for uv in uvs {
            let [u, v] = [uv[0] * self.scale[0], uv[1] * self.scale[1]];
            *uv = [cos * u + sin * v + self.offset[0], cos * v - sin * u + self.offset[1]];
        }
    }
}

/// The colour picture of a material, or a small one of its colour.
pub(super) fn of_material(
    doc: &Value,
    buffers: &Buffers,
    dir: &Path,
    (material, name): (usize, &str),
) -> Result<Option<Picture>> {
    let pbr = &item(doc, "materials", material)?["pbrMetallicRoughness"];
    let texture = match index(&pbr["baseColorTexture"]["index"])? {
        Some(t) => index(&item(doc, "textures", t)?["source"])?,
        None => None,
    };
    let Some(image) = texture else {
        let colour: Vec<f32> =
            list(pbr, "baseColorFactor").iter().filter_map(Value::as_f64).map(|v| v as f32).collect();
        let colour = colour.first_chunk::<3>().copied();
        return Ok(colour.map(|c| Picture::of_colour(name, c)));
    };
    let image = item(doc, "images", image)?;
    let uri = image["uri"].as_str();
    let read;
    let bytes = match (uri, index(&image["bufferView"])?) {
        (Some(uri), _) => {
            read = read_uri(uri, dir)?;
            &read
        }
        (None, Some(view)) => buffers.view(view)?.0,
        (None, None) => return Ok(None),
    };
    let file = uri.filter(|u| !u.starts_with("data:")).and_then(|u| beside(u).ok());
    let stem = file.and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()));
    let label = image["name"].as_str().filter(|n| !n.is_empty()).map(str::to_owned).or(stem);
    let label = label.unwrap_or_else(|| name.to_owned());
    let (width, height, rgba) = decode(bytes)?;
    // Tools keep the file's ending in the picture's name.
    let label = [".png", ".jpg", ".jpeg", ".dds", ".tga"].iter().find_map(|e| label.strip_suffix(e)).unwrap_or(&label);
    Ok(Some(picture((super::super::without_copy_number(label), width, height, rgba))))
}

fn decode(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>)> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(MAX_SIDE), Some(MAX_SIDE));
    reader.limits(limits);
    let rgba = reader.decode().context("a picture that cannot be read")?.into_rgba8();
    Ok((rgba.width(), rgba.height(), rgba.into_raw()))
}
