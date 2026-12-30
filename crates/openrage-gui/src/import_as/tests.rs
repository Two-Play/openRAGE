use super::*;
use crate::util::test_support::*;

fn target(name: &str, content: &[u8]) -> Target {
    Target::Text(TextFile::of(name, true).expect("a text form"), content.to_vec())
}

#[test]
fn text_and_metadata_are_edited_and_other_files_replaced() {
    let edited = |game: &str, name: &str, format| {
        crate::navigate::set_game_label(game);
        of(&item(name, ItemKind::File), format)
    };
    for name in ["a.ymt", "nodes1.ynd", "a.ynv", "a.ycd"] {
        assert_eq!(edited("GTA V", name, Format::Xml), Some(ImportAs::Xml), "{name}");
    }
    assert_eq!(edited("GTA V", "a.gxt2", Format::Text), Some(ImportAs::Text));
    assert_eq!(edited("GTA V", "a.wad", Format::Text), None, "another game's file");
    assert_eq!(edited("GTA V", "a.gfx", Format::Swf), None);
    for name in ["a.wad", "a.wpfl"] {
        assert_eq!(edited("GTA IV", name, Format::Text), Some(ImportAs::Text), "{name}");
    }
    assert_eq!(edited("RDR2", "a.ydr", Format::Xml), None, "a model has a window for that");
    assert_eq!(edited("GTA VI", "a.#map", Format::Xml), Some(ImportAs::Xml), "into the mods folder");
    assert_eq!(edited("GTA VI", "tile_1_2.#hdat", Format::Text), Some(ImportAs::Text));
    assert_eq!(edited("GTA VI", "Player.#fd", Format::Text), Some(ImportAs::Text));
    assert_eq!(edited("GTA VI", "a.#sm", Format::Text), None, "a list of contents is only exported");
    crate::navigate::set_game_label("GTA V");
}

#[test]
fn only_a_text_that_changes_something_is_written() {
    let names = target("a.nametable", b"one\0two\0");
    assert_eq!(names.edited(b"one\ntwo\n").unwrap(), None);
    assert_eq!(names.edited(b"\xEF\xBB\xBFone\r\n2\r\n").unwrap().unwrap(), b"one\x002\0");
    assert_eq!(names.edited(b"\xFF\xFE").unwrap_err().to_string(), "it is not UTF-8 text");
}

#[test]
fn problems_are_told_before_anything_is_written() {
    let s = game_folder();
    let ui = headless();
    install_app(Some(&game_path(&s)));
    s.write("game/bad.ymt", b"garbage");
    let xml = s.write("new.xml", b"<a/>");
    import(&ui, "bad.ymt".into(), ImportAs::Xml);
    assert_eq!(ui.get_status(), "Cannot import into bad.ymt: files of this kind can be read but not written yet");
    s.write("game/good.ymt", b"<a/>");
    import_file(&ui, "good.ymt".into(), ImportAs::Xml, xml);
    assert_eq!(ui.get_status(), "new.xml says the same as good.ymt; nothing changed");
    import_file(&ui, "good.ymt".into(), ImportAs::Xml, s.write("broken.xml", b"<a>"));
    assert!(ui.get_status().starts_with("Cannot import broken.xml into good.ymt: "), "{}", ui.get_status());
}

/// An empty file of Red Dead Redemption 2 whose root has `size` bytes.
fn empty_rdr2(size: usize) -> Vec<u8> {
    use rage_resource::builder::{Builder, Segment};
    let mut b = Builder::new();
    let root = b.add(Segment::System, vec![0; size]);
    b.add_pages_info(root, 8);
    rage_rpf::rpf8::stream_file(&b.build_one_page(1).unwrap(), true).unwrap()
}

/// Names, files and what is added to the XML of each.
fn rdr2_files() -> Vec<(&'static str, Vec<u8>, &'static str)> {
    let point = "<Point x=\"1.5\" y=\"-2\" z=\"30.25\" heading=\"90.4\" speed=\"128\" flags=\"0\" \
                 sides=\"95 95\" extra=\"0\" />";
    let moment = "<Point time=\"160\" x=\"1.5\" y=\"-2\" z=\"30.25\" velocity=\"0 0 0\" right=\"1 0 0\" \
                  forward=\"0 1 0\" steering=\"0\" accelerator=\"100\" brake=\"0\" handbrake=\"0\" />";
    vec![("way.ywr", empty_rdr2(0x30), point), ("car.yvr", empty_rdr2(0x20), moment)]
}

/// `game/a.rpf` with these files.
fn rdr2_game(files: &[(&'static str, Vec<u8>, &'static str)]) -> Scratch {
    use rage_rpf::rpf8_editor::{Rpf8Editor, empty_archive};
    let s = Scratch::new("rdr2-forms");
    s.write("game/RDR2.exe", b"");
    let path = s.write("game/a.rpf", &empty_archive());
    let mut editor = Rpf8Editor::open(&path, None, None).unwrap();
    for (name, data, _) in files {
        editor.set(name, data.clone()).unwrap();
    }
    editor.commit(&mut |_| Ok(())).unwrap();
    s
}

/// The preview of a file of the open game.
fn preview_text(vpath: &str) -> String {
    let source = match rage_mods::resolve(&game_dir().unwrap(), vpath, None).unwrap().0 {
        Node::Rpf8File(rpf, i) => PreviewSource::Rpf8(rpf, i),
        Node::PlainFile(path) => PreviewSource::DiskFile(path),
        _ => panic!("{vpath} is no file"),
    };
    load_preview(source, None).1
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(10), "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn files_in_an_rdr2_archive_are_shown_edited_exported_and_imported() {
    let files = rdr2_files();
    let s = rdr2_game(&files);
    let ui = headless();
    install_app(Some(&game_path(&s)));
    crate::navigate::set_game_label("RDR2");
    for (name, original, added) in &files {
        open_listing(&game_path(&s), "a.rpf");
        let extension = name.rsplit('.').next().unwrap();
        // (The archive has hashes in place of names.)
        let item = with_app(|a| a.listing.as_ref()?.items.iter().find(|i| i.name.ends_with(extension)).cloned());
        let item = item.unwrap_or_else(|| panic!("{name} is not listed"));
        let row = crate::navigate::file_row(&item);
        assert!(row.is_meta && row.can_edit_xml, "{name}: \"Edit as XML\"");
        assert!(file_types::exports(&item).contains(&Format::Xml), "{name}");
        assert_eq!(of(&item, Format::Xml), Some(ImportAs::Xml), "{name}");

        let vpath = format!("a.rpf/{}", item.name);
        let xml = read_xml(&ui, &vpath).unwrap();
        assert_eq!(preview_text(&vpath), xml.text, "{name}");
        // What the editor saves, unchanged and changed.
        let end = xml.text.rfind("</").unwrap();
        let changed = format!("{} {added}\n{}", &xml.text[..end], &xml.text[end..]);
        let doc = xmlview::as_document(vpath.clone(), xml.clone()).unwrap();
        assert_eq!(doc.locked_reason, "", "{name}");
        assert!(doc.save_bytes(&xml.text).unwrap() == *original, "{name}");
        let new = doc.save_bytes(&changed).unwrap();
        assert!(new != *original && new.starts_with(b"RSC8"), "{name}");

        import_file(&ui, vpath.clone(), ImportAs::Xml, s.write("export.xml", xml.text.as_bytes()));
        assert!(ui.get_status().contains("says the same"), "{}", ui.get_status());
        import_file(&ui, vpath.clone(), ImportAs::Xml, s.write("changed.xml", changed.as_bytes()));
        wait_for("the import", || read_rdr2_file(&vpath).is_ok_and(|now| now == new));
        assert!(preview_text(&vpath).contains(added), "{name}: {}", preview_text(&vpath));
        assert!(read_xml(&ui, &vpath).unwrap().text.contains(added), "{name}");
        // (Nothing takes the busy state back without an event loop.)
        set_busy(&ui, false, String::new());
    }
    crate::navigate::set_game_label("GTA V");
}
