//! Previews that show a picture: a texture of an open dictionary, and texture dictionaries in archives.

use super::{PreviewSource, texture_dict_preview, texture_image, texture_info};
use crate::*;

type Shown = (Meta, String, Option<Rgba>);

/// A texture of an opened dictionary: its facts and its picture, if it can be decoded.
pub(super) fn texture_preview(dict: &rage_formats::ytd::TextureDictionary, idx: usize) -> Shown {
    match dict.textures.get(idx) {
        Some(t) => {
            let image = texture_image(t);
            let mut meta = texture_info(t);
            if image.is_none() {
                meta.push(note("No preview decoder for this format (DDS export works)."));
            }
            (meta, String::new(), image)
        }
        None => (Meta::new(), String::new(), None),
    }
}

/// Whether an entry of a GTA VI archive is a texture dictionary.
fn rpf9_texture_dict(rpf: &rage_rpf::Rpf9, i: usize) -> bool {
    let name = rpf.loaded().and_then(|entries| Some(rpf.entry_name(entries.get(i)?)));
    name.is_some_and(|name| browser::is_texture_dict(&name))
}

/// Whether an entry of a GTA VI archive has a name that ends with `extension` (lower case, with the dot).
fn rpf9_has_extension(rpf: &rage_rpf::Rpf9, i: usize, extension: &str) -> bool {
    let name = rpf.loaded().and_then(|entries| Some(rpf.entry_name(entries.get(i)?)));
    name.is_some_and(|name| name.to_ascii_lowercase().ends_with(extension))
}

/// A GTA VI mask tile (`.#msk`): its size, its values, and a picture of them.
fn mask_preview(data: Result<Vec<u8>, String>) -> Shown {
    let mask = data.and_then(|d| rage_formats::msk::parse(&d).map_err(|e| e.to_string()));
    match mask {
        Ok(mask) => {
            let mut meta = vec![
                kv("Format", "Mask tile (GTA VI)"),
                kv("Cells", format!("{} × {}", mask.width, mask.height)),
                kv("Cells with a value", mask.stored()),
            ];
            let Some((low, high)) = mask.range() else {
                meta.push(note("This tile has no values."));
                return (meta, String::new(), None);
            };
            meta.push(kv("Values", format!("{low} to {high}")));
            meta.push(note(
                "The picture has north up: the brighter, the higher the value. What the values mean is not known.",
            ));
            (meta, String::new(), Some(mask.to_rgba()))
        }
        Err(e) => (vec![kv("Error", e)], String::new(), None),
    }
}

/// A GTA VI height map tile: where it is, its heights, and its highest ground as a picture.
fn height_map_preview(data: Result<Vec<u8>, String>) -> Shown {
    let map = data.and_then(|d| rage_formats::hmap::parse(&d).map_err(|e| e.to_string()));
    match map {
        Ok(map) => {
            let mut meta = vec![
                kv("Format", "Height map tile (GTA VI)"),
                kv("Tile", &map.name),
                kv("Cells", format!("{} × {}", map.width, map.height)),
                kv("From", format!("{}, {}", map.min[0], map.min[1])),
                kv("To", format!("{}, {}", map.max[0], map.max[1])),
            ];
            if let Some((low, high)) = map.range() {
                meta.push(kv("Ground", format!("{low:.1} to {high:.1}")));
            }
            meta.push(note("The picture shows the highest ground of each cell, north up: the brighter, the higher."));
            (meta, String::new(), Some(map.to_rgba()))
        }
        Err(e) => (vec![kv("Error", e)], String::new(), None),
    }
}

/// A dictionary's first texture, or the error that kept it from being read.
fn dict_or_error(dict: Result<rage_formats::ytd::TextureDictionary, String>) -> Shown {
    match dict {
        Ok(dict) => texture_dict_preview(&dict),
        Err(e) => (vec![kv("Error", e)], String::new(), None),
    }
}

/// The preview of a texture dictionary in an archive; any other source is handed back.
pub(super) fn dictionary_preview(source: PreviewSource) -> Result<Shown, PreviewSource> {
    match source {
        PreviewSource::Rpf9(rpf, i) if rpf9_texture_dict(&rpf, i) => {
            Ok(dict_or_error(openrage_app::textures::gta6_dictionary(&rpf, i).map_err(|e| format!("{e:#}"))))
        }
        PreviewSource::Rpf9(rpf, i) if rpf9_has_extension(&rpf, i, ".#hdat") => {
            Ok(height_map_preview(rpf.read_at(i).map_err(|e| e.to_string())))
        }
        PreviewSource::Rpf9(rpf, i) if rpf9_has_extension(&rpf, i, ".#msk") => {
            Ok(mask_preview(rpf.read_at(i).map_err(|e| e.to_string())))
        }
        PreviewSource::Gta4(a, id) if browser::is_texture_dict(&a.entry(id).name) => Ok(dict_or_error(
            a.read_resource(id)
                .map_err(|e| e.to_string())
                .and_then(|r| rage_formats::ytd::parse_gta4(&r).map_err(|e| e.to_string())),
        )),
        PreviewSource::Entry(rpf, id) if browser::is_texture_dict(&rpf.entry(id).name) => Ok(dict_or_error(
            rpf.read_resource(id)
                .map_err(|e| e.to_string())
                .and_then(|r| rage_formats::ytd::parse(&r).map_err(|e| e.to_string())),
        )),
        other => Err(other),
    }
}
