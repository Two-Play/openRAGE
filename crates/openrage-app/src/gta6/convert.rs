//! Files that come back in the form they were exported in.
//!
//! OpenRAGE exports metadata as XML, textures as pictures, models as OBJ,
//! collisions as OBJ and glTF,
//! Scaleform movies as Flash files and some other kinds as text ([`Form`]).
//! Put in the place of a file of GTA VI, such a file is turned into that
//! file's own format, with the file as it is now as the template. What becomes
//! of any other file, and of every file for another game, [`crate::reimport`] says.

use std::path::Path;

use anyhow::{Context, Result, bail};
use rage_formats::ytd_write::Edit;
use rage_rpf::Rpf9;
use rage_rpf::vfs::Node;

use super::forms::Form;
use super::{collision, dictionary, geometry, install};
use crate::textures::ImportOptions;

/// Pictures a texture can be read from.
const PICTURES: [&str; 8] = ["dds", "png", "jpg", "jpeg", "tga", "bmp", "gif", "webp"];

/// What `file` puts at `target`: the path (`name.#map` for an exported
/// `name.#map.xml` and `name.gfx` for `name.swf`, if there is such a file) and
/// the bytes, if the file is an exported form of the one there (`None`: it is not).
pub fn read(game_dir: &Path, target: &str, file: &Path) -> Result<(String, Option<Vec<u8>>)> {
    if install::is_gta6(game_dir)
        && let Some(extension) = file.extension().map(|e| e.to_string_lossy().to_ascii_lowercase())
    {
        let bare = target.strip_suffix(&format!(".{extension}"));
        let movie = bare.filter(|_| extension == "swf").map(|bare| format!("{bare}.gfx"));
        for path in [bare.map(str::to_owned), movie, Some(target.to_owned())].into_iter().flatten() {
            let Ok((Node::Rpf9File(rpf, i), _)) = rage_mods::resolve(game_dir, &path, None) else { continue };
            if let Some(data) = converted(&rpf, i, &path, (file, &extension)).with_context(|| path.clone())? {
                return Ok((path, Some(data)));
            }
        }
    }
    Ok((target.to_owned(), None))
}

/// The file at entry `index` with the content of `file`; `None` when that is
/// no exported form of it.
fn converted(rpf: &Rpf9, index: usize, vpath: &str, (file, extension): (&Path, &str)) -> Result<Option<Vec<u8>>> {
    let lower = vpath.to_ascii_lowercase();
    let own = || super::rpf9::file(rpf, index);
    let text = || std::fs::read_to_string(file).with_context(|| format!("reading {}", file.display()));
    Ok(match extension {
        "obj" | "glb" | "gltf" if collision::is_collision(&lower) => Some(collision::with_model(&own()?, file)?.file),
        "obj" if geometry::is_model(&lower) => Some(geometry::with_obj(&own()?, &text()?)?.0),
        extension if let Some(form) = Form::of(&lower).filter(|f| f.can_import() && f.extension() == extension) => {
            let own = own()?;
            Some(form.from_text(&text()?, &own)?.unwrap_or(own))
        }
        // (A file of the game can be XML itself.)
        "xml" if !lower.ends_with(".xml") && crate::metadata::can_edit(rpf, index)? => {
            Some(crate::metadata::edit_gta6(&own()?, &text()?)?.0)
        }
        // Metadata that is text in the game is exported as it is.
        "xml" if !lower.ends_with(".xml") && own()?.trim_ascii_start().starts_with(b"<") => Some(text()?.into_bytes()),
        "swf" if lower.ends_with(".gfx") => {
            let data = std::fs::read(file).with_context(|| format!("reading {}", file.display()))?;
            Some(rage_formats::media::swf_to_gfx(&data, &own()?)?)
        }
        extension if lower.ends_with(".#td") && PICTURES.contains(&extension) => {
            Some(with_picture(rpf, index, vpath, file)?)
        }
        _ => None,
    })
}

/// The dictionary with a picture for its only texture, or for the one named
/// like the file.
fn with_picture(rpf: &Rpf9, index: usize, vpath: &str, file: &Path) -> Result<Vec<u8>> {
    let dictionary = crate::textures::gta6_dictionary(rpf, index)?;
    let stem = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let named = dictionary.textures.iter().find(|t| t.name.eq_ignore_ascii_case(&stem));
    let Some(old) = named.or(match &dictionary.textures[..] {
        [only] if dictionary.errors.is_empty() => Some(only),
        _ => None,
    }) else {
        bail!("the dictionary has no texture {stem}: name the file like the texture it replaces");
    };
    let texture = dictionary::texture_from_file(Some(old), &old.name, file, &ImportOptions::default())?;
    Ok(dictionary::edit(rpf, index, vpath, &[Edit::Set(texture)])?.file)
}

#[cfg(test)]
mod tests;
