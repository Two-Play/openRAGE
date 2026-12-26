//! Files exported to another format, put back in place of the file they came from.
//!
//! "Replace" with the text, XML or Flash file an entry was exported to writes the entry in its own format, not
//! the exported file as it is, which the game could not read.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use rage_crypto::GtaVKeys;
use rage_rpf::vfs::Node;

use crate::gta4::TextForm;

/// What an exported file is turned back into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Back {
    /// A Scaleform movie, from a Flash file.
    Movie,
    /// GTA V path nodes or a navigation mesh, from their XML.
    Text(TextForm),
    /// Metadata, from its XML.
    Metadata,
    /// A clip dictionary, from its XML.
    Clips,
}

fn has_extension(name: &str, ext: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, e)| e.eq_ignore_ascii_case(ext))
}

/// What the file `name` can be for the entry `vpath`, by their names.
fn back_of(vpath: &str, name: &str) -> Option<Back> {
    if has_extension(vpath, "gfx") && has_extension(name, "swf") {
        return Some(Back::Movie);
    }
    if !has_extension(name, "xml") {
        return None;
    }
    match TextForm::of(vpath).filter(|f| f.is_gta5()) {
        Some(form) => Some(Back::Text(form)),
        None if has_extension(vpath, "ycd") => Some(Back::Clips),
        None => crate::metadata::is_metadata(vpath).then_some(Back::Metadata),
    }
}

/// The bytes of a file as its archive has it (mods included).
fn read(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, vpath: &str) -> Result<Vec<u8>> {
    Ok(match rage_mods::resolve(game_dir, vpath, keys)?.0 {
        Node::ArchiveFile(rpf, id) => rpf.read(id)?,
        Node::Gta4File(a, id) => a.read(id)?,
        Node::PlainFile(p) => std::fs::read(p)?,
        _ => bail!("{vpath} is not a file that can be converted"),
    })
}

/// What replacing the entry `vpath` with the file `name` holding `data` writes: `data` turned back into the
/// entry's format if the file is an export of it, else `data` as it is.
pub fn content(
    game_dir: &Path,
    keys: Option<Arc<GtaVKeys>>,
    vpath: &str,
    name: &str,
    data: Vec<u8>,
) -> Result<Vec<u8>> {
    let Some(back) = back_of(vpath, name) else { return Ok(data) };
    if matches!(back, Back::Metadata | Back::Clips) && rage_mods::overlay::is_rdr2(game_dir) {
        return rdr2_metadata(game_dir, vpath, data).with_context(|| format!("{name} does not fit {vpath}"));
    }
    let original = match (read(game_dir, keys, vpath), back) {
        (Ok(original), _) => original,
        // GTA VI's archives are not written this way.
        (Err(_), Back::Metadata) => return Ok(data),
        (Err(e), _) => return Err(e),
    };
    convert(back, &original, data).with_context(|| format!("{name} does not fit {vpath}"))
}

/// Red Dead Redemption 2's metadata and clip dictionaries; a file that is text itself is written as it is.
fn rdr2_metadata(game_dir: &Path, vpath: &str, data: Vec<u8>) -> Result<Vec<u8>> {
    let original = crate::rdr2::metadata::file(game_dir, vpath)?;
    if rage_rpf::rpf8::parse_resource_file(&original).is_none() && !rage_formats::pso::is_pso(&original) {
        return Ok(data);
    }
    let text = String::from_utf8(data).context("the file is not UTF-8 text")?;
    crate::rdr2::metadata::from_xml(&original, &text)
}

fn convert(back: Back, original: &[u8], data: Vec<u8>) -> Result<Vec<u8>> {
    let text = |data: Vec<u8>| String::from_utf8(data).context("the file is not UTF-8 text");
    Ok(match back {
        Back::Movie => rage_formats::media::swf_to_gfx(&data, original)?,
        Back::Text(form) => form.from_text(&text(data)?, original)?.unwrap_or_else(|| original.to_vec()),
        Back::Metadata if rage_formats::rbf::is_rbf(original) => crate::metadata::with_xml(original, &text(data)?)?,
        Back::Metadata => data,
        Back::Clips => crate::metadata::with_xml(original, &text(data)?)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exports_are_recognised_by_both_names() {
        assert_eq!(back_of("a.rpf/hud.GFX", "hud.swf"), Some(Back::Movie));
        assert_eq!(back_of("a.rpf/nodes1.ynd", "nodes1.ynd.XML"), Some(Back::Text(TextForm::PathsV)));
        assert_eq!(back_of("a.rpf/x.ymt", "x.ymt.xml"), Some(Back::Metadata));
        assert_eq!(back_of("a.rpf/x.ycd", "x.ycd.xml"), Some(Back::Clips));
        for (vpath, name) in [("a.gfx", "b.gfx"), ("a.ynd", "a.ynd"), ("a.dat", "a.xml"), ("a.nod", "a.xml")] {
            assert_eq!(back_of(vpath, name), None, "{vpath} {name}");
        }
    }

    #[test]
    fn other_files_are_written_as_they_are() {
        let content = content(Path::new("/nowhere"), None, "a.rpf/b.ydr", "c.ydr", vec![1, 2]);
        assert_eq!(content.unwrap(), [1, 2]);
    }

    #[test]
    fn a_flash_file_becomes_a_movie_again() {
        // An empty stage, no frames, and the tag that ends the movie.
        let movie = |signature: &[u8; 3]| [&signature[..], &[8, 15, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]].concat();
        assert_eq!(convert(Back::Movie, &movie(b"GFX"), movie(b"FWS")).unwrap(), movie(b"GFX"));
        assert!(convert(Back::Movie, &movie(b"GFX"), b"nothing".to_vec()).is_err());
    }

    #[test]
    fn only_rbf_is_converted_from_xml_here() {
        assert_eq!(convert(Back::Metadata, b"<a/>", b"<b/>".to_vec()).unwrap(), b"<b/>");
        assert!(convert(Back::Clips, b"RSC7", b"<b/>".to_vec()).is_err(), "a damaged file is no template");
        assert!(convert(Back::Metadata, b"RBF0", b"<b/>".to_vec()).is_err());
    }
}
