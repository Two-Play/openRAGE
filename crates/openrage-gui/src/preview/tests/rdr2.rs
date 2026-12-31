//! Previews of files in Red Dead Redemption 2 archives.

use rage_formats::texture::{Dimension, Format, Texture};
use rage_rpf::rpf8::{RSC8_MAGIC, Rpf8};
use rage_rpf::rpf8_editor::{Rpf8Editor, empty_archive};

use super::support::{item, keys, listing, value};
use crate::preview::*;
use crate::test_env::{Scratch, pso};

fn texture(name: &str) -> Texture {
    Texture {
        name: name.into(),
        width: 32,
        height: 32,
        depth: 1,
        levels: 1,
        format: Format::BC1_UNORM,
        dimension: Dimension::Texture2D,
        usage: 0,
        data: vec![0; 32 * 32 / 2],
    }
}

/// An `RSC8` file of version 2 with these textures.
fn dictionary_file(names: &[&str]) -> Vec<u8> {
    let textures: Vec<Texture> = names.iter().map(|n| texture(n)).collect();
    let head = [RSC8_MAGIC, 0x1F02, 0, 2].map(u32::to_le_bytes).concat();
    let pages = rage_formats::ytd_rdr2::create(&textures).expect("created");
    openrage_app::rdr2::textures::with_pages(&head, &pages)
}

/// The preview of the only file of an archive.
fn preview_of(dir: &Scratch, name: &str, data: Vec<u8>) -> (Meta, String, Option<Rgba>) {
    let path = dir.write("a.rpf", &empty_archive());
    let mut editor = Rpf8Editor::open(&path, None, None).expect("opens");
    editor.set(name, data).expect("added");
    editor.commit(&mut |_| Ok(())).expect("written");
    let rpf = Arc::new(Rpf8::open_with_keys(&path, None).expect("opens"));
    let i = rpf.find(name).expect("is there");
    load_preview(PreviewSource::Rpf8(rpf, i), None)
}

#[test]
fn a_texture_dictionary_shows_its_textures() {
    let dir = Scratch::new("rdr2-ytd");
    let (meta, body, image) = preview_of(&dir, "tex.ytd", dictionary_file(&["one", "two"]));
    assert_eq!((value(&meta, "Textures"), body.as_str()), (Some("2"), ""));
    assert!(keys(&meta).contains(&"Hash"), "the facts of the archive stay");
    assert!(image.is_some());
}

#[test]
fn a_replaced_dictionary_on_disk_shows_its_textures() {
    let dir = Scratch::new("rdr2-loose-ytd");
    let path = dir.write("lml/replace/tex.ytd", &dictionary_file(&["one"]));
    let (meta, _, image) = load_preview(PreviewSource::DiskFile(path), None);
    assert_eq!(value(&meta, "Textures"), Some("1"));
    assert_eq!(image.map(|i| (i.0, i.1)), Some((32, 32)));
    // One that is cut off says so.
    let cut = dir.write("cut.ytd", &RSC8_MAGIC.to_le_bytes());
    assert!(value(&load_preview(PreviewSource::DiskFile(cut), None).0, "Error").is_some());
}

#[test]
fn the_mods_view_shows_what_the_overlay_folder_has() {
    let dir = Scratch::new("rdr2-overlay");
    dir.write("RDR2.exe", b"");
    let path = dir.write("a.rpf", &empty_archive());
    let mut editor = Rpf8Editor::open(&path, None, None).expect("opens");
    editor.set("old.ymt", pso()).expect("added");
    editor.commit(&mut |_| Ok(())).expect("written");
    let rpf = Arc::new(Rpf8::open_with_keys(&path, None).expect("opens"));
    let changed = dir.write("lml/replace/a/old.ymt", b"<a/>");
    let added = dir.write("lml/replace/a/new.ymap", b"<b/>");
    let game = Some(dir.path().to_path_buf());
    let source = |name: &str, mark, overlay| {
        let item = Item { mark, ..item(name, ItemKind::File) };
        let l = listing("a.rpf", Location::Rpf8(Arc::clone(&rpf), String::new()), vec![item]);
        preview_source(&l, &l.items[0], 0, &game, overlay)
    };
    let on_disk = |source| match source {
        Some(PreviewSource::DiskFile(path)) => Some(path),
        _ => None,
    };
    assert_eq!(on_disk(source("old.ymt", Some(Mark::Replaced), true)), Some(changed));
    assert_eq!(on_disk(source("new.ymap", Some(Mark::New), true)), Some(added));
    // The game's own file, where the mods are not looked at or do not touch it.
    assert!(matches!(source("old.ymt", None, true), Some(PreviewSource::Rpf8(..))));
    assert!(matches!(source("old.ymt", Some(Mark::Replaced), false), Some(PreviewSource::Rpf8(..))));
}

#[test]
fn a_picture_shows_itself() {
    let dir = Scratch::new("rdr2-picture");
    let png = rage_formats::png(2, 1, &[255, 0, 0, 255, 0, 255, 0, 255]).expect("a picture");
    let (meta, _, image) = preview_of(&dir, "shot.png", png);
    assert_eq!(value(&meta, "Format"), Some("PNG image"));
    assert_eq!(image, Some((2, 1, vec![255, 0, 0, 255, 0, 255, 0, 255])));
}

#[test]
fn text_is_shown_as_text_and_the_rest_as_bytes() {
    let dir = Scratch::new("rdr2-bytes");
    assert_eq!(preview_of(&dir, "a.dat", b"hello\tworld".to_vec()).1, "hello    world");
    let body = preview_of(&dir, "b.dat", vec![1, 2, 3, 0xFF]).1;
    assert!(body.starts_with("00000000  01 02 03 ff"), "{body}");
    // A resource without a view of its own: its pages.
    let resource = preview_of(&dir, "c.ypm", dictionary_file(&["one"]));
    assert!(resource.1.starts_with("00000000  ") && resource.2.is_none());
}

#[test]
fn files_with_a_shape_are_shown_as_models() {
    let dir = Scratch::new("rdr2-shapes");
    let path = dir.write("a.rpf", &empty_archive());
    let rpf = Arc::new(Rpf8::open_with_keys(&path, None).expect("opens"));
    let source = PreviewSource::Rpf8(rpf, 0);
    let special = |name: &str, source| {
        let it = Item { kind: ItemKind::Resource, ..browser::dir_item(name.into()) };
        matches!(special_preview(&it, source), Some(SpecialPreview::Model))
    };
    let clips = Item { kind: ItemKind::Resource, ..browser::dir_item("a.yad".into()) };
    assert!(matches!(special_preview(&clips, Some(&source)), Some(SpecialPreview::ClipDictionary)));
    for name in ["a.ydr", "a.ypt", "a.ynv", "a.yvr", "a.ywr"] {
        assert!(special(name, Some(&source)), "{name}");
    }
}

#[test]
fn metadata_without_an_extension_is_shown_as_xml() {
    let dir = Scratch::new("rdr2-manifest");
    let (_, body, _) = preview_of(&dir, "_manifest", pso());
    assert!(body.starts_with("<?xml"), "{body}");
    let (_, body, _) = preview_of(&Scratch::new("rdr2-other"), "_other", b"PSINothing\0\x01".to_vec());
    assert!(!body.starts_with("<?xml"), "{body}");
}

/// The types the game has as plain files; the others are resources. (It has no `.pso`, which GTA V has as a plain one.)
const PLAIN: [&str; 5] = ["pso", "ymf", "ych", "yas", "mrf"];

#[test]
fn every_type_with_an_xml_form_is_converted_in_the_archive() {
    use openrage_app::formats::{Preview, TABLE};
    let shown = TABLE.iter().filter(|r| r.games.has(Game::Rdr2) && r.preview == Preview::Xml);
    let extensions: Vec<&str> = shown.flat_map(|r| r.extensions).copied().collect();
    assert!(extensions.len() > 8 && ["pso", "yas", "ytyp"].iter().all(|e| extensions.contains(e)), "{extensions:?}");
    for extension in extensions {
        let plain = PLAIN.contains(&extension);
        let file = if plain { pso() } else { dictionary_file(&["one"]) };
        let (meta, body, _) = preview_of(&Scratch::new("rdr2-gate"), &format!("a.{extension}"), file);
        if plain && extension != "mrf" {
            assert!(body.starts_with("<?xml"), "{extension}: {meta:?} {body}");
        } else {
            // A dictionary of textures is no such file, nor is a PSO a network, which is said in place of bytes.
            assert!(value(&meta, "Error").is_some() && body.is_empty(), "{extension}: {meta:?} {body}");
        }
    }
}

#[test]
fn a_movie_without_an_extension_is_recognised_by_its_content() {
    // An empty stage, no frames, and the tag that ends the movie.
    let movie = [&b"GFX"[..], &[8, 15, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]].concat();
    let facts = |name: &str| preview_of(&Scratch::new("rdr2-unnamed"), name, movie.clone()).0;
    let known: Vec<_> = openrage_app::media::rows(&movie).unwrap().into_iter().map(|(k, _)| k).collect();
    assert!(!known.is_empty());
    for name in ["0x1a2b3c4d", "hud.gfx"] {
        let shown = facts(name);
        assert!(shown.iter().any(|(k, _)| known.contains(k)), "{name}: {shown:?}");
    }
}

#[test]
fn a_file_of_which_only_the_hash_is_known_is_what_its_contents_say() {
    use openrage_app::formats;
    let picture = rage_formats::png(3, 2, &[9; 24]).expect("encoded");
    let cases: [(&[u8], &str); 5] = [
        (b"<a>1</a>", "xml"),
        (b"shader a\r\n", "sps"),
        (b"1 2 3\r\n", "txt"),
        (&picture, "png"),
        (b"\x01\x02\x03", ""),
    ];
    for (data, extension) in cases {
        let dir = Scratch::new("rdr2-by-content");
        let path = dir.write("a.rpf", &empty_archive());
        let mut editor = Rpf8Editor::open(&path, None, None).expect("opens");
        editor.set("hash/0004C7B9", data.to_vec()).expect("added");
        editor.commit(&mut |_| Ok(())).expect("written");
        let rpf = Arc::new(Rpf8::open_with_keys(&path, None).expect("opens"));
        let name = rpf.entry_name(0);
        assert_eq!(name.trim_start_matches("hash/0004C7B9").trim_start_matches('.'), extension);
        let (meta, body, image) = load_preview(PreviewSource::Rpf8(rpf, 0), None);
        assert_eq!(image.is_some(), extension == "png", "{name}: {meta:?}");
        // The menu and the editors go by the name.
        let row = formats::of(Game::Rdr2, &name).expect("a row for every file");
        let text = matches!(extension, "xml" | "sps" | "txt");
        assert_eq!(row.preview == formats::Preview::Text, text, "{name}");
        assert_eq!(body.as_bytes() == data, text, "{name}: {body}");
    }
}
