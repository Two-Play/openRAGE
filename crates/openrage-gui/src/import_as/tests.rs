use super::*;
use crate::util::test_support::*;

fn target(name: &str, content: &[u8]) -> Target {
    Target::Text(TextFile::of(name, true).expect("a text form"), content.to_vec())
}

#[test]
fn a_row_offers_the_way_back_of_its_export() {
    let disk = listing("", Location::Disk("/game".into()), Vec::new());
    let file = |name: &str| of(&disk, &item(name, ItemKind::File));
    crate::navigate::set_game_label("GTA V");
    assert_eq!(file("a.ymt"), Some(ImportAs::Xml));
    assert_eq!(file("a.gxt2"), Some(ImportAs::Text));
    assert_eq!(file("a.wad"), None, "another game's file");
    assert_eq!(file("a.ytd"), None);
    let resource = |name: &str| of(&disk, &item(name, ItemKind::Resource));
    for name in ["nodes1.ynd", "a.ynv", "a.ycd"] {
        assert_eq!(resource(name), Some(ImportAs::Xml), "{name}");
    }
    crate::navigate::set_game_label("GTA IV");
    assert_eq!(file("a.wad"), Some(ImportAs::Text));
    assert_eq!(file("a.wpfl"), Some(ImportAs::Text));
    crate::navigate::set_game_label("GTA VI");
    assert_eq!(file("a.#mt"), Some(ImportAs::Xml));
    assert_eq!(file("tile_1_2.#hdat"), Some(ImportAs::Text));
    assert_eq!(resource("Player.#fd"), Some(ImportAs::Text));
    assert_eq!(resource("n12_w14_31.#bn"), Some(ImportAs::Xml));
    // Lists of contents can be exported, but not put back.
    assert!(exports::of(&disk, &item("a.#sm", ItemKind::Resource)).contains(&exports::Export::Text));
    assert_eq!(resource("a.#sm"), None);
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
