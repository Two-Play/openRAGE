//! Files exported to another format, put back in place of the file they came from.
//!
//! "Replace" with the text, XML or Flash file an entry was exported to writes the entry in its own format, not
//! the exported file as it is, which the game could not read.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use rage_crypto::GtaVKeys;
use rage_rpf::RpfError;
use rage_rpf::vfs::Node;

use crate::gta4::{TextForm, thumbnail};
use crate::textfile::TextFile;
use crate::texttable;

/// What an exported file is turned back into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Back {
    /// A Scaleform movie, from a Flash file.
    Movie,
    /// A text table, from its text.
    Table(texttable::Kind),
    /// A file with a text form ([`TextForm`]), from that text.
    Text(TextForm),
    /// The picture of a clip recorded in GTA IV, from any picture.
    Thumbnail,
    /// Metadata, from its XML.
    Metadata,
    /// A clip dictionary, from its XML.
    Clips,
}

fn has_extension(name: &str, ext: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, e)| e.eq_ignore_ascii_case(ext))
}

/// The text table `vpath` is, if `name` is one exported as text.
fn table_of(vpath: &str, name: &str) -> Option<Back> {
    let yldb = texttable::is_rdr2_text_table(vpath).then_some(texttable::Kind::Yldb);
    let kind = yldb.or_else(|| texttable::Kind::of(vpath))?;
    has_extension(name, kind.text_extension()).then_some(Back::Table(kind))
}

/// What the file `name` can be for the entry `vpath`, by their names.
fn back_of(vpath: &str, name: &str) -> Option<Back> {
    if has_extension(vpath, "gfx") && has_extension(name, "swf") {
        return Some(Back::Movie);
    }
    if thumbnail::is_thumbnail(vpath) && !thumbnail::is_thumbnail(name) && crate::pictures::is_picture(name) {
        return Some(Back::Thumbnail);
    }
    if let Some(form) = TextForm::of(vpath).filter(|f| !f.is_gta5() && is_text_of(*f, vpath, name)) {
        return Some(Back::Text(form));
    }
    if !has_extension(name, "xml") {
        return table_of(vpath, name);
    }
    match TextForm::of(vpath).filter(|f| f.is_xml()) {
        Some(form) => Some(Back::Text(form)),
        None if has_extension(vpath, "ycd") || has_extension(vpath, "yad") => Some(Back::Clips),
        None => crate::metadata::is_metadata(vpath).then_some(Back::Metadata),
    }
}

/// Whether `name` is what the text of a file like `vpath` is exported as (`a.wad.txt`); a `.txt` alone says
/// too little.
fn is_text_of(form: TextForm, vpath: &str, name: &str) -> bool {
    let extension = vpath.rsplit_once('.').map_or("", |(_, e)| e);
    let end = TextFile::Form(form).text_file_name(&format!(".{extension}"));
    name.len() > end.len() && name.to_ascii_lowercase().ends_with(&end.to_ascii_lowercase())
}

/// The bytes of a file as its archive has it (mods included; a resource of Red Dead Redemption 2 with its header);
/// `None` if there is no such entry. One that is there but cannot be read is an error.
fn read(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, vpath: &str) -> Result<Option<Vec<u8>>> {
    let node = match rage_mods::resolve(game_dir, vpath, keys) {
        Ok((node, _)) => node,
        Err(RpfError::NotFound(_)) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    Ok(Some(match node {
        Node::ArchiveFile(rpf, id) => rpf.read(id)?,
        Node::Gta4File(a, id) => a.read(id)?,
        Node::PlainFile(p) => std::fs::read(p)?,
        Node::Rpf8File(..) => crate::rdr2::metadata::file(game_dir, vpath)?,
        _ => bail!("{vpath} is not a file that can be converted"),
    }))
}

/// What `file` puts at `target`: the path (only GTA VI's may differ, see [`crate::gta6::convert::read`]) and the
/// bytes, turned back into the format of the entry there if the file is an export of it.
pub fn read_file(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, target: &str, file: &Path) -> Result<(String, Vec<u8>)> {
    let (target, data) = crate::gta6::convert::read(game_dir, target, file)?;
    if crate::gta6::install::is_gta6(game_dir) {
        return Ok((target, data));
    }
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let data = content(game_dir, keys, &target, &name, data)?;
    Ok((target, data))
}

/// What putting the file `name` holding `data` at `vpath` writes: `data` turned back into the entry's format if the
/// file is an export of it, else `data` as it is.
///
/// An export is never written as it is under the name of a game file, which the game could not read: without an
/// entry to take the rest from it is refused, except for a movie and a text table, whose exports have everything.
pub fn content(
    game_dir: &Path,
    keys: Option<Arc<GtaVKeys>>,
    vpath: &str,
    name: &str,
    data: Vec<u8>,
) -> Result<Vec<u8>> {
    let Some(back) = back_of(vpath, name) else { return Ok(data) };
    let original = read(game_dir, keys, vpath)
        .with_context(|| format!("{vpath} cannot be read, so {name} cannot be turned back into its format"))?;
    let new = match original {
        None => without_original(back, vpath, &data),
        Some(original) if matches!(back, Back::Metadata | Back::Clips) && rage_mods::overlay::is_rdr2(game_dir) => {
            rdr2_metadata(&original, data)
        }
        Some(original) => convert(back, &original, data),
    };
    new.with_context(|| format!("{name} does not fit {vpath}"))
}

/// The file an export stands for where there is no entry yet.
fn without_original(back: Back, vpath: &str, data: &[u8]) -> Result<Vec<u8>> {
    match back {
        Back::Movie => return Ok(rage_formats::media::swf_to_new_gfx(data)?),
        Back::Table(kind) => return texttable::from_text(kind, std::str::from_utf8(data).context(NO_TEXT)?),
        _ => {}
    }
    bail!(
        "there is no {vpath} yet, and an exported file needs the one it came from: it does not hold everything the \
         game's format does. Put that file there first, then replace it with the export"
    )
}

/// Red Dead Redemption 2's metadata and clip dictionaries; a file that is text itself is written as it is.
fn rdr2_metadata(original: &[u8], data: Vec<u8>) -> Result<Vec<u8>> {
    if crate::metadata::is_xml_text(original) {
        return Ok(data);
    }
    let text = String::from_utf8(data).context("the file is not UTF-8 text")?;
    crate::rdr2::metadata::from_xml(original, &text)
}

/// A text table with the content of `text`; the original itself if that is what it says already.
fn table(kind: texttable::Kind, original: &[u8], text: &str) -> Result<Vec<u8>> {
    let new = texttable::from_text(kind, text)?;
    let same =
        texttable::to_text(kind, original).is_ok_and(|old| texttable::to_text(kind, &new).is_ok_and(|n| n == old));
    Ok(if same { original.to_vec() } else { new })
}

const NO_TEXT: &str = "the file is not UTF-8 text";

fn convert(back: Back, original: &[u8], data: Vec<u8>) -> Result<Vec<u8>> {
    let text = |data: Vec<u8>| String::from_utf8(data).context(NO_TEXT);
    Ok(match back {
        Back::Movie => rage_formats::media::swf_to_gfx(&data, original)?,
        Back::Thumbnail => thumbnail::from_picture(&data)?,
        Back::Table(kind) => table(kind, original, &text(data)?)?,
        Back::Text(form) => form.from_text(&text(data)?, original)?.unwrap_or_else(|| original.to_vec()),
        Back::Metadata | Back::Clips => crate::metadata::with_xml(original, &text(data)?)?,
    })
}

#[cfg(test)]
mod tests {
    use rage_formats::forms::Kind;

    use super::*;

    #[test]
    fn exports_are_recognised_by_both_names() {
        assert_eq!(back_of("a.rpf/hud.GFX", "hud.swf"), Some(Back::Movie));
        assert_eq!(back_of("a.rpf/nodes1.ynd", "nodes1.ynd.XML"), Some(Back::Text(TextForm::PathsV)));
        assert_eq!(back_of("a.rpf/a.ywr", "a.ywr.xml"), Some(Back::Text(TextForm::Resource(Kind::Waypoints))));
        assert_eq!(back_of("a.rpf/x.ymt", "x.ymt.xml"), Some(Back::Metadata));
        assert_eq!(back_of("a.rpf/x.dat54.rel", "x.dat54.rel.xml"), Some(Back::Metadata));
        assert_eq!(back_of("a.rpf/x.ycd", "x.ycd.xml"), Some(Back::Clips));
        assert_eq!(back_of("a.rpf/x.yad", "x.yad.xml"), Some(Back::Clips));
        assert_eq!(back_of("a.rpf/x.yas", "x.yas.xml"), Some(Back::Metadata));
        assert_eq!(back_of("a.img/x.rrr", "Y.RRR.txt"), Some(Back::Text(TextForm::Recording)));
        assert_eq!(back_of("pc/html/x.whm", "x.whm.html"), Some(Back::Text(TextForm::WebPage)));
        assert_eq!(back_of("pc/data/x.tag", "y.PNG"), Some(Back::Thumbnail));
        assert_eq!(back_of("pc/data/x.tag", "y.tag"), None);
        assert_eq!(back_of("a.img/x.wad", "x.txt"), None, "it may be anything");
        assert_eq!(back_of("a.img/x.wad", "x.wpl.txt"), None);
        for (vpath, name) in [("a.gfx", "b.gfx"), ("a.ynd", "a.ynd"), ("a.dat", "a.xml"), ("a.nod", "a.xml")] {
            assert_eq!(back_of(vpath, name), None, "{vpath} {name}");
        }
    }

    #[test]
    fn texts_are_recognised_by_both_names() {
        use crate::texttable::Kind;
        for (vpath, name, back) in [
            ("a.rpf/global.yldb", "global.yldb.oxt", Back::Table(Kind::Yldb)),
            ("a.rpf/global.gxt2", "global.OXT", Back::Table(Kind::Gxt2)),
            ("a.rpf/x.nametable", "x.nametable.txt", Back::Table(Kind::NameTable)),
            ("a.img/x.gxt", "x.txt", Back::Table(Kind::Gxt)),
            ("a.img/x.nod", "x.nod.txt", Back::Text(TextForm::Paths)),
        ] {
            assert_eq!(back_of(vpath, name), Some(back), "{vpath} {name}");
        }
        for (vpath, name) in [("a.gxt2", "a.gxt2"), ("a.gxt2", "a.txt"), ("a.ynd", "a.txt"), ("a.txt", "a.txt")] {
            assert_eq!(back_of(vpath, name), None, "{vpath} {name}");
        }
    }

    #[test]
    fn a_text_table_comes_back_from_its_text() {
        use crate::texttable::{Kind, from_text, to_text};
        for kind in [Kind::Yldb, Kind::Gxt2] {
            let (old, new) = ("\t0x00000001 = a\n", "\t0x00000001 = a\n\t0x00000002 = b\n");
            let original = from_text(kind, old).unwrap();
            let text = to_text(kind, &original).unwrap().0;
            assert_eq!(convert(Back::Table(kind), &original, text.into_bytes()).unwrap(), original);
            let written = convert(Back::Table(kind), &original, new.into()).unwrap();
            assert_eq!(to_text(kind, &written).unwrap().1, 2);
            assert_eq!(without_original(Back::Table(kind), "a", new.as_bytes()).unwrap(), written);
            assert!(convert(Back::Table(kind), &original, vec![0xFF]).is_err());
        }
    }

    #[test]
    fn other_files_are_written_as_they_are() {
        // One with an XML form, and one without any.
        for (vpath, name) in [("a.rpf/b.ydr", "c.ydr"), ("a.rpf/b.mrf", "b.mrf"), ("a.rpf/b.ypm", "b.ypm")] {
            let content = content(Path::new("/nowhere"), None, vpath, name, vec![1, 2]);
            assert_eq!(content.unwrap(), [1, 2], "{vpath}");
        }
    }

    #[test]
    fn metadata_of_red_dead_redemption_2_is_only_replaced_by_text_if_it_is_text() {
        assert_eq!(rdr2_metadata(b"<a/>", b"<b/>".to_vec()).unwrap(), b"<b/>");
        for original in [&b"RBF0\0\0"[..], b"RSC8", b"\x01\x02"] {
            assert!(rdr2_metadata(original, b"<b/>".to_vec()).is_err(), "{original:?}");
        }
    }

    #[test]
    fn a_flash_file_becomes_a_movie_again() {
        // An empty stage, no frames, and the tag that ends the movie.
        let movie = |signature: &[u8; 3]| [&signature[..], &[8, 15, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]].concat();
        assert_eq!(convert(Back::Movie, &movie(b"GFX"), movie(b"FWS")).unwrap(), movie(b"GFX"));
        assert!(convert(Back::Movie, &movie(b"GFX"), b"nothing".to_vec()).is_err());
    }

    #[test]
    fn the_xml_of_a_resource_goes_back_into_the_file_of_either_game() {
        use crate::forms::tests::{ROUTE, empty_routes};
        let route = Back::Text(TextForm::Resource(Kind::Waypoints));
        for original in empty_routes() {
            let file = convert(route, &original, ROUTE.into()).unwrap();
            assert!(file != original && file[..4] == original[..4]);
            assert_eq!(convert(route, &file, ROUTE.into()).unwrap(), file, "nothing changed");
        }
    }

    #[test]
    fn a_file_is_only_written_with_xml_that_fits_it() {
        assert_eq!(convert(Back::Metadata, b"<a/>", b"<b/>".to_vec()).unwrap(), b"<b/>");
        assert!(convert(Back::Clips, b"RSC7", b"<b/>".to_vec()).is_err(), "a damaged file is no template");
        assert!(convert(Back::Metadata, b"RBF0", b"<b/>".to_vec()).is_err());
    }
}
