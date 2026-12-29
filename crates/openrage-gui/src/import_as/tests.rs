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
