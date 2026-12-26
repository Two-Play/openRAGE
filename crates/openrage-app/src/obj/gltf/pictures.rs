//! The colour pictures of a glTF file's materials.

use std::path::Path;

use anyhow::{Context, Result};
use serde_json::Value;

use super::access::{Buffers, beside, read_uri};
use super::{Picture, index, item, list, picture};

/// The largest side of a picture that is decoded; the games' textures stop there.
const MAX_SIDE: u32 = 8192;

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
