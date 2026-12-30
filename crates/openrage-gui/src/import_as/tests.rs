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
    for name in ["n12_w14_31.#bn", "a.#cd", "a.#ad"] {
        assert_eq!(edited("GTA VI", name, Format::Xml), Some(ImportAs::Xml), "{name}");
    }
    assert_eq!(edited("GTA VI", "a.#sm", Format::Text), None, "a list of contents is only exported");
    for (game, name) in [("RDR2", "a.ynv"), ("RDR2", "a.ypmd"), ("GTA V", "a.ypdb"), ("GTA V", "a.yld")] {
        assert_eq!(edited(game, name, Format::Xml), Some(ImportAs::Xml), "{game} {name}");
    }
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

/// An empty resource whose root is `root`.
fn empty(root: Vec<u8>) -> rage_resource::builder::Builder {
    use rage_resource::builder::{Builder, Segment};
    let mut b = Builder::new();
    let root = b.add(Segment::System, root);
    b.add_pages_info(root, 8);
    b
}

const POINT: &str = "<Point x=\"1.5\" y=\"-2\" z=\"30.25\" heading=\"90.4\" speed=\"128\" flags=\"0\" \
                     sides=\"95 95\" extra=\"0\" />";
const MOMENT: &str = "<Point time=\"160\" x=\"1.5\" y=\"-2\" z=\"30.25\" velocity=\"0.000 0.000 0.000\" \
                      right=\"1.000 0.000 0.000\" forward=\"0.000 1.000 0.000\" steering=\"0\" \
                      accelerator=\"100\" brake=\"0\" handbrake=\"0\" />";

/// Path nodes with one node.
const NODES: &str = r#"<PathNodes area="7"><VehicleNodes><Node x="1" y="2.5" z="1" street="0x00000001" flags="0 0 0 0 0 0" /></VehicleNodes><PedestrianNodes /><Junctions /><JunctionNodes /></PathNodes>"#;

/// Extension, size of the root and what is added to the XML of each kind of record.
const RECORDS: [(&str, usize, &str); 2] = [("ywr", 0x30, POINT), ("yvr", 0x20, MOMENT)];

/// `game/a.rpf` of Red Dead Redemption 2 with a file of each kind.
fn rdr2_game(files: &[(String, Vec<u8>)]) -> Scratch {
    use rage_rpf::rpf8_editor::{Rpf8Editor, empty_archive};
    let s = Scratch::new("rdr2-forms");
    s.write("game/RDR2.exe", b"");
    let path = s.write("game/a.rpf", &empty_archive());
    let mut editor = Rpf8Editor::open(&path, None, None).unwrap();
    for (name, data) in files {
        editor.set(name, data.clone()).unwrap();
    }
    editor.commit(&mut |_| Ok(())).unwrap();
    s
}

/// The file with this extension in the folder or archive `vpath`, with its place. (Archives of Red Dead
/// Redemption 2 have hashes in place of names.)
fn listed(game: &Path, vpath: &str, extension: &str) -> (Item, String) {
    open_listing(game, vpath);
    let found = |i: &&Item| i.name.ends_with(&format!(".{extension}"));
    let item = with_app(|a| a.listing.as_ref()?.items.iter().find(found).cloned());
    let item = item.unwrap_or_else(|| panic!("no .{extension} in {vpath}"));
    let place = browser::join(vpath, &item.name);
    (item, place)
}

/// The menu offers "Edit as XML", Export and Import, whatever the game.
fn offers_xml(item: &Item) {
    let row = crate::navigate::file_row(item);
    assert!(row.is_meta && row.can_edit_xml && !row.can_edit_text, "{}", item.name);
    assert!(file_types::exports(item).contains(&Format::Xml), "{}", item.name);
    assert_eq!(of(item, Format::Xml), Some(ImportAs::Xml), "{}", item.name);
}

/// Opens the XML as the editor does, saves it as it is and with `added` in it; the changed text.
fn edit_xml(ui: &AppWindow, vpath: &str, original: &[u8], added: &str) -> String {
    let xml = read_xml(ui, vpath).unwrap();
    let end = xml.text.rfind("</").unwrap();
    let changed = format!("{} {added}\n{}", &xml.text[..end], &xml.text[end..]);
    let doc = xmlview::as_document(vpath.to_owned(), xml.clone()).unwrap();
    assert_eq!(doc.locked_reason, "", "{vpath}");
    assert!(doc.save_bytes(&xml.text).unwrap() == original, "{vpath}: nothing changed");
    let new = doc.save_bytes(&changed).unwrap();
    assert!(new != original && new[..4] == original[..4], "{vpath}");
    changed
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
fn records_in_an_rdr2_archive_are_shown_edited_exported_and_imported() {
    let file = |size| rage_rpf::rpf8::stream_file(&empty(vec![0; size]).build_one_page(1).unwrap(), true).unwrap();
    let files = RECORDS.map(|(extension, size, _)| (format!("a.{extension}"), file(size)));
    let s = rdr2_game(&files);
    let ui = headless();
    install_app(Some(&game_path(&s)));
    crate::navigate::set_game_label("RDR2");
    let journal = openrage_app::journal::Journal::new(&game_path(&s).join("lml/replace"));
    for (done, (extension, _, added)) in RECORDS.into_iter().enumerate() {
        let (item, vpath) = listed(&game_path(&s), "a.rpf", extension);
        offers_xml(&item);
        let text = read_xml(&ui, &vpath).unwrap().text;
        assert_eq!(preview_text(&vpath), text);
        // (Compressed in the archive, but read without that.)
        let original = read_rdr2_file(&vpath).unwrap();
        let changed = edit_xml(&ui, &vpath, &original, added);

        import_file(&ui, vpath.clone(), ImportAs::Xml, s.write("export.xml", text.as_bytes()));
        assert!(ui.get_status().contains("says the same"), "{}", ui.get_status());
        import_file(&ui, vpath.clone(), ImportAs::Xml, s.write("changed.xml", changed.as_bytes()));
        wait_for("the journal", || journal.entries().is_ok_and(|e| e.len() > done));
        wait_for("the import", || read_xml(&ui, &vpath).is_ok_and(|xml| xml.text.contains(added)));
        assert!(preview_text(&vpath).contains(added), "{}", preview_text(&vpath));
        // (Nothing takes the busy state back without an event loop.)
        set_busy(&ui, false, String::new());
    }
    crate::navigate::set_game_label("GTA V");
}

#[test]
fn a_text_table_in_an_rdr2_archive_is_exported_and_imported() {
    use openrage_app::texttable::{Kind, from_text};
    let table = from_text(Kind::Yldb, "Version 2 30\n{\n\t0x00000001 = One\n}\n").unwrap();
    let s = rdr2_game(&[("a.yldb".to_owned(), table)]);
    let ui = headless();
    install_app(Some(&game_path(&s)));
    crate::navigate::set_game_label("RDR2");
    let (item, vpath) = listed(&game_path(&s), "a.rpf", "yldb");
    assert_eq!(of(&item, Format::Text), Some(ImportAs::Text));
    let kind = text_file(&vpath).unwrap();
    // What "Export to text…" writes.
    let text = || kind.to_text(None, &vpath, &read_text_original(&ui, kind, &vpath)?);
    let exported = text().unwrap();
    assert!(exported.contains("One"), "{exported}");

    import_file(&ui, vpath.clone(), ImportAs::Text, s.write("same.oxt", exported.as_bytes()));
    assert!(ui.get_status().contains("says the same"), "{}", ui.get_status());
    let changed = exported.replace("One", "Two");
    import_file(&ui, vpath.clone(), ImportAs::Text, s.write("changed.oxt", changed.as_bytes()));
    wait_for("the import", || text().is_ok_and(|t| t == changed));
    crate::navigate::set_game_label("GTA V");
}

#[test]
fn records_and_paths_of_gta5_are_edited_as_xml_too() {
    let s = game_folder();
    let ui = headless();
    install_app(Some(&game_path(&s)));
    crate::navigate::set_game_label("GTA V");
    for (extension, size, added) in RECORDS {
        let original = empty(vec![0; size]).build(1).unwrap();
        s.write(&format!("game/a.{extension}"), &original);
        let (item, vpath) = listed(&game_path(&s), "", extension);
        offers_xml(&item);
        edit_xml(&ui, &vpath, &original, added);
    }
    // Path nodes: their area is a value of the root.
    let mut root = vec![0; 0x70];
    root[0x48] = 1;
    let template = rage_resource::Resource::from_rsc7(&empty(root).build(1).unwrap()).unwrap();
    let nodes = rage_formats::ynd::PathNodes::from_xml(NODES).unwrap().build(&template).unwrap();
    s.write("game/nodes7.ynd", &nodes);
    let (item, vpath) = listed(&game_path(&s), "", "ynd");
    offers_xml(&item);
    let xml = read_xml(&ui, &vpath).unwrap();
    let doc = xmlview::as_document(vpath, xml.clone()).unwrap();
    assert!(doc.locked_reason.is_empty() && doc.save_bytes(&xml.text).unwrap() == nodes);
    assert!(xml.text.contains("street=\"0x00000001\""), "{}", xml.text);
    let new = doc.save_bytes(&xml.text.replace("street=\"0x00000001\"", "street=\"0x00000002\"")).unwrap();
    assert!(new != nodes && new.starts_with(b"RSC7"));
}
