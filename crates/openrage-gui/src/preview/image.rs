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
