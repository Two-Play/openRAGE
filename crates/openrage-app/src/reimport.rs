//! Files exported to another format, put back in place of the file they came from.
//!
//! "Replace" with the text, XML or Flash file an entry was exported to writes the entry in its own format, not
//! the exported file as it is, which the game could not read. An export that goes back in another way (a model, a
//! picture, a sound) is refused, with the way it does.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use rage_core::game::Game;
use rage_crypto::GtaVKeys;
use rage_rpf::RpfError;
use rage_rpf::vfs::Node;

use crate::formats::{self, Format};
use crate::gta4::thumbnail;
use crate::textfile::TextFile;

/// What an exported file is turned back into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Back {
    /// A Scaleform movie, from a Flash file.
    Movie,
    /// A text table, or another file with a text form, from its text.
    Text(TextFile),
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

/// What the file `name` can be for the entry `vpath` of `game`, by their names.
fn back_of(game: Game, vpath: &str, name: &str) -> Option<Back> {
    if has_extension(vpath, "gfx") && has_extension(name, "swf") {
        return Some(Back::Movie);
    }
    if game == Game::Gta4 && thumbnail::is_thumbnail(vpath) {
        let picture = !thumbnail::is_thumbnail(name) && crate::pictures::is_picture(name);
        return picture.then_some(Back::Thumbnail);
    }
    if let Some(form) = TextFile::in_game(game, vpath) {
        return has_extension(name, form.text_extension()).then_some(Back::Text(form));
    }
    if !has_extension(name, "xml") {
        None
    } else if has_extension(vpath, "ycd") || (game == Game::Rdr2 && has_extension(vpath, "yad")) {
        Some(Back::Clips)
    } else {
        crate::metadata::in_game(game, vpath).then_some(Back::Metadata)
    }
}

/// Whether [`content`] turns an export of this format back into the file called `vpath`.
pub fn takes(game: Game, vpath: &str, format: Format) -> bool {
    let extension = match format {
        Format::Xml => "xml",
        Format::Swf => "swf",
        Format::Png => return back_of(game, vpath, "export.png").is_some(),
        Format::Text => match TextFile::in_game(game, vpath) {
            Some(form) if form.text_extension() != "xml" => form.text_extension(),
            _ => return false,
        },
        _ => return false,
    };
    back_of(game, vpath, &format!("export.{extension}")).is_some()
}

/// The format a file called `name` is an export in, if such a file cannot be the entry itself.
fn export_format(name: &str) -> Option<Format> {
    Some(match formats::extension(name).as_str() {
        "obj" => Format::Obj,
        "glb" | "gltf" => Format::Gltf,
        "xml" => Format::Xml,
        "odr" | "oft" | "odd" | "otd" | "oac" => Format::OpenFormats,
        "wav" => Format::Wav,
        "dds" => Format::Dds,
        "png" | "jpg" | "jpeg" | "tga" | "bmp" | "webp" => Format::Png,
        _ => return None,
    })
}

/// Refuses an export that goes into the entry `vpath`, but not through here: written as it is, the game could not
/// read it.
fn refuse_other_ways(game: Game, vpath: &str, name: &str) -> Result<()> {
    let Some(format) = export_format(name).filter(|f| formats::imports(game, vpath).contains(f)) else {
        return Ok(());
    };
    let way = match format {
        Format::Obj | Format::Gltf | Format::Xml => "use \"Import …\" in its context menu or `openrage replace-model`",
        Format::OpenFormats => "use \"Import openFormats…\" in its context menu or `openrage import-openformats`",
        Format::Wav => "open it and replace its sounds, or use `openrage audio --replace`",
        _ => "open it and replace its textures, or use `openrage textures --set`",
    };
    let entry = vpath.rsplit('/').next().unwrap_or(vpath);
    bail!("{name} cannot take the place of {entry} as it is: {way}")
}

/// The bytes of a file as it is outside an archive (mods included; a resource of Red Dead Redemption 2 with its
/// header); `None` if there is no such file. One that is there but cannot be read is an error.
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
/// entry to take the rest from it is refused, except for a movie, which has everything in its Flash file.
pub fn content(
    game_dir: &Path,
    keys: Option<Arc<GtaVKeys>>,
    vpath: &str,
    name: &str,
    data: Vec<u8>,
) -> Result<Vec<u8>> {
    let game = crate::batch::game_of(game_dir);
    let Some(back) = back_of(game, vpath, name) else {
        refuse_other_ways(game, vpath, name)?;
        return Ok(data);
    };
    let original = read(game_dir, keys, vpath)
        .with_context(|| format!("{vpath} cannot be read, so {name} cannot be turned back into its format"))?;
    let new = match original {
        None => without_original(back, vpath, &data),
        Some(original) => convert(game, back, &original, data),
    };
    new.with_context(|| format!("{name} does not fit {vpath}"))
}

/// The file an export stands for where there is no entry yet.
fn without_original(back: Back, vpath: &str, data: &[u8]) -> Result<Vec<u8>> {
    if back == Back::Movie {
        return Ok(rage_formats::media::swf_to_new_gfx(data)?);
    }
    bail!(
        "there is no {vpath} yet, and an exported file needs the one it came from: it does not hold everything the \
         game's format does. Put that file there first, then replace it with the export"
    )
}

fn convert(game: Game, back: Back, original: &[u8], data: Vec<u8>) -> Result<Vec<u8>> {
    let text = |data: Vec<u8>| String::from_utf8(data).context("the file is not UTF-8 text");
    Ok(match back {
        Back::Movie => rage_formats::media::swf_to_gfx(&data, original)?,
        Back::Thumbnail => thumbnail::from_picture(&data)?,
        Back::Text(form) => {
            let text = text(data)?;
            let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
            form.from_text(text, original)?.unwrap_or_else(|| original.to_vec())
        }
        Back::Metadata | Back::Clips if game == Game::Rdr2 => rdr2_metadata(original, data)?,
        Back::Metadata | Back::Clips => crate::metadata::with_xml(original, &text(data)?)?,
    })
}

/// Red Dead Redemption 2's metadata and clip dictionaries; a file that is text itself is written as it is.
fn rdr2_metadata(original: &[u8], data: Vec<u8>) -> Result<Vec<u8>> {
    if crate::metadata::is_xml_text(original) {
        return Ok(data);
    }
    let text = String::from_utf8(data).context("the file is not UTF-8 text")?;
    crate::rdr2::metadata::from_xml(original, &text)
}

#[cfg(test)]
mod tests {
    use rage_core::game::Gta5Edition;
    use rage_formats::forms::Kind as FormKind;

    use super::*;
    use crate::gta4::TextForm;
    use crate::texttable::Kind;

    const GTA5: Game = Game::Gta5(Gta5Edition::Legacy);

    #[test]
    fn exports_are_recognised_by_both_names() {
        let table = |kind| Some(Back::Text(TextFile::Table(kind)));
        let form = |form| Some(Back::Text(TextFile::Form(form)));
        assert_eq!(back_of(GTA5, "a.rpf/hud.GFX", "hud.swf"), Some(Back::Movie));
        assert_eq!(back_of(GTA5, "a.rpf/nodes1.ynd", "nodes1.ynd.XML"), form(TextForm::PathsV));
        assert_eq!(back_of(GTA5, "a.rpf/x.ymt", "x.ymt.xml"), Some(Back::Metadata));
        assert_eq!(back_of(GTA5, "a.rpf/x.dat54.rel", "x.dat54.rel.xml"), Some(Back::Metadata));
        assert_eq!(back_of(GTA5, "a.rpf/x.ycd", "x.ycd.xml"), Some(Back::Clips));
        assert_eq!(back_of(GTA5, "a.rpf/x.gxt2", "x.oxt"), table(Kind::Gxt2));
        assert_eq!(back_of(Game::Rdr2, "a.rpf/x.yldb", "x.oxt"), table(Kind::Yldb));
        assert_eq!(back_of(Game::Gta4, "a.img/x.nod", "x.nod.txt"), form(TextForm::Paths));
        assert_eq!(back_of(Game::Gta4, "a.img/x.rrr", "Y.RRR.txt"), form(TextForm::Recording));
        assert_eq!(back_of(Game::Gta4, "pc/html/x.whm", "x.whm.html"), form(TextForm::WebPage));
        assert_eq!(back_of(Game::Gta4, "pc/data/x.tag", "y.PNG"), Some(Back::Thumbnail));
        assert_eq!(back_of(Game::Gta4, "pc/data/x.tag", "y.tag"), None);
        for game in [GTA5, Game::Rdr2] {
            assert_eq!(back_of(game, "a.rpf/a.ywr", "a.ywr.xml"), form(TextForm::Resource(FormKind::Waypoints)));
            assert_eq!(back_of(game, "a.rpf/a.ynv", "a.ynv.xml"), form(TextForm::NavMeshV));
        }
        let network = form(TextForm::Resource(FormKind::MoveNetwork));
        assert_eq!(back_of(Game::Rdr2, "a.rpf/a.mrf", "a.mrf.xml"), network);
        assert_eq!(back_of(Game::Rdr2, "a.rpf/x.yad", "x.yad.xml"), Some(Back::Clips));
        assert_eq!(back_of(Game::Rdr2, "a.rpf/x.yas", "x.yas.xml"), Some(Back::Metadata));
        // Text that does not fit is refused when it is read, never written as it is.
        assert_eq!(back_of(Game::Gta4, "a.img/x.wad", "x.txt"), form(TextForm::Animations));
        for (game, vpath, name) in [
            (GTA5, "a.gfx", "b.gfx"),
            (GTA5, "a.ynd", "a.ynd"),
            (GTA5, "a.dat", "a.xml"),
            (GTA5, "a.nod", "a.nod.txt"),
            (Game::Gta4, "a.nod", "a.xml"),
            (Game::Gta4, "a.cut", "a.xml"),
            (GTA5, "a.ypmd", "a.ypmd.xml"),
            (Game::Rdr2, "a.ynd", "a.ynd.xml"),
            (Game::Rdr2, "a.dat54.rel", "a.dat54.rel.xml"),
            (Game::Gta6, "a.dat54.rel", "a.dat54.rel.xml"),
        ] {
            assert_eq!(back_of(game, vpath, name), None, "{vpath} {name}");
        }
    }

    #[test]
    fn exports_that_go_back_in_another_way_are_refused() {
        let content = |vpath: &str, name: &str| content(Path::new("/nowhere"), None, vpath, name, vec![1]);
        for (vpath, name) in [("a.rpf/b.ydr", "b.obj"), ("a.rpf/b.ytd", "b.png"), ("a.rpf/b.awc", "b.wav")] {
            let error = content(vpath, name).unwrap_err().to_string();
            assert!(error.contains("openrage "), "{name}: {error}");
        }
        assert_eq!(content("a.rpf/b.dat", "b.obj").unwrap(), [1], "a file no model goes into");
        assert!(content("a.rpf/b.gfx", "b.swf").is_err(), "nothing to convert it for");
    }

    #[test]
    fn other_files_are_written_as_they_are() {
        let content = content(Path::new("/nowhere"), None, "a.rpf/b.ydr", "c.ydr", vec![1, 2]);
        assert_eq!(content.unwrap(), [1, 2]);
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
        assert_eq!(convert(GTA5, Back::Movie, &movie(b"GFX"), movie(b"FWS")).unwrap(), movie(b"GFX"));
        assert!(convert(GTA5, Back::Movie, &movie(b"GFX"), b"nothing".to_vec()).is_err());
    }

    #[test]
    fn the_xml_of_a_resource_goes_back_into_the_file_of_either_game() {
        use crate::forms::tests::{ROUTE, empty_routes};
        let route = Back::Text(TextFile::Form(TextForm::Resource(FormKind::Waypoints)));
        for (game, original) in [GTA5, Game::Rdr2].into_iter().zip(empty_routes()) {
            let file = convert(game, route, &original, ROUTE.into()).unwrap();
            assert!(file != original && file[..4] == original[..4]);
            assert_eq!(convert(game, route, &file, ROUTE.into()).unwrap(), file, "nothing changed");
        }
    }

    #[test]
    fn a_text_table_comes_back_from_its_text() {
        use crate::texttable::{from_text, to_text};
        for (game, kind) in [(Game::Rdr2, Kind::Yldb), (GTA5, Kind::Gxt2)] {
            let (old, new) = ("\t0x00000001 = a\n", "\t0x00000001 = a\n\t0x00000002 = b\n");
            let back = Back::Text(TextFile::Table(kind));
            let original = from_text(kind, old).unwrap();
            let text = to_text(kind, &original).unwrap().0;
            assert_eq!(convert(game, back, &original, text.into_bytes()).unwrap(), original);
            let written = convert(game, back, &original, new.into()).unwrap();
            assert_eq!(to_text(kind, &written).unwrap().1, 2);
            assert!(convert(game, back, &original, vec![0xFF]).is_err());
        }
    }

    #[test]
    fn a_file_is_only_written_with_xml_that_fits_it() {
        assert_eq!(convert(GTA5, Back::Metadata, b"<a/>", b"<b/>".to_vec()).unwrap(), b"<b/>");
        assert!(convert(GTA5, Back::Clips, b"RSC7", b"<b/>".to_vec()).is_err(), "a damaged file is no template");
        assert!(convert(GTA5, Back::Metadata, b"RBF0", b"<b/>".to_vec()).is_err());
    }
}
