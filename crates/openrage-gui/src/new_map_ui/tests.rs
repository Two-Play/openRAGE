use super::*;
use crate::util::test_support::*;

#[test]
fn an_empty_map_is_created_in_the_open_folder_and_selected() {
    let s = game_folder();
    s.write("game/x64/a.txt", b"");
    install_app(Some(&game_path(&s)));
    let ui = headless();
    crate::callbacks::wire_archive(&ui);
    navigate_now(&ui, "x64", true);
    assert!(ui.get_can_new_map());
    folder_action(&ui, "new-ymap");
    assert_eq!(ui.get_prompt_value(), "new.ymap");
    archive_ops::prompt_accepted(&ui, "mine");
    assert_eq!(ui.get_status(), "Unlock editing first.");
    ui.set_edit_mode(true);
    for (action, typed, name) in [("new-ymap", "mine", "mine.ymap"), ("new-ytyp", "Types.YTYP", "Types.YTYP")] {
        folder_action(&ui, action);
        archive_ops::prompt_accepted(&ui, typed);
        let path = game_path(&s).join("mods/x64").join(name);
        assert!(path.is_file(), "{}", ui.get_status_error());
        assert!(ui.get_status().contains(name), "{}", ui.get_status());
        with_app(|a| assert_eq!(a.listing.as_ref().unwrap().items[a.selected.unwrap()].name, name));
        let xml = openrage_app::metadata::load_loose(&path).unwrap();
        assert!(xml.errors.is_empty());
    }
    folder_action(&ui, "new-ymap");
    archive_ops::prompt_accepted(&ui, "MINE");
    assert!(ui.get_status_error().contains("is there already"), "{}", ui.get_status_error());
}

#[test]
fn games_whose_maps_cannot_be_made_do_not_offer_it() {
    let s = Scratch::new("new-map-gta4");
    s.write("game/GTAIV.exe", b"");
    s.write("game/pc/data/a.txt", b"");
    install_app(Some(&game_path(&s)));
    let ui = headless();
    navigate_now(&ui, "pc/data", true);
    assert!(!ui.get_can_new_map());
}
