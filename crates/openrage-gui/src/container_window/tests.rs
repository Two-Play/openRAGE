use super::*;
use crate::util::test_support::*;

fn game() -> (Scratch, AppWindow) {
    let s = game_folder();
    install_app(Some(&game_path(&s)));
    let ui = headless();
    crate::callbacks::wire_callbacks(&ui);
    (s, ui)
}

#[test]
fn texture_dictionaries_and_audio_containers_of_the_folder_open_in_a_window() {
    set_enabled(true);
    assert_eq!(kind_of(&item("cars.ytd", ItemKind::Resource)), Some(Kind::Textures));
    assert_eq!(kind_of(&item("fx.YPT", ItemKind::Resource)), Some(Kind::Textures));
    assert_eq!(kind_of(&item("boar_near.awc", ItemKind::File)), Some(Kind::Sounds));
    assert_eq!(kind_of(&item("readme.txt", ItemKind::File)), None);
    assert_eq!(kind_of(&item("data", ItemKind::Dir)), None);
    let hit = Item { vpath: Some("a.rpf/cars.ytd".into()), ..item("cars.ytd", ItemKind::Resource) };
    assert_eq!(kind_of(&hit), None, "a search hit jumps to its place");
    let removed = Item { mark: Some(Mark::Removed), ..item("boar.awc", ItemKind::File) };
    assert_eq!(kind_of(&removed), None);
}

#[test]
fn the_context_menu_offers_the_way_a_double_click_does_not_take() {
    let awc = item("boar.awc", ItemKind::File);
    set_enabled(true);
    assert_eq!(other_way(&awc), 1);
    set_enabled(false);
    assert_eq!(other_way(&awc), 2);
    assert_eq!(other_way(&item("readme.txt", ItemKind::File)), 0);
    set_enabled(true);
}

#[test]
fn names_for_the_heading_and_exports() {
    assert_eq!(file_name("x64e.rpf/markers.ytd"), "markers.ytd");
    assert_eq!(stem("x64e.rpf/markers.ytd"), "markers");
    assert_eq!(stem("x64e.rpf/.hidden"), ".hidden");
    assert_eq!(stem("plain"), "plain");
}

#[test]
fn a_container_is_read_as_it_is_listed() {
    let (_s, _ui) = game();
    let textures = list("common.rpf/textures/test.ytd")().expect("the dictionary");
    assert!(matches!(textures.location, Location::Textures { ref dict, .. } if dict.textures.len() == 2));
    let sounds = list("common.rpf/sounds.awc")().expect("the container");
    assert!(matches!(sounds.location, Location::Audio { ref awc } if awc.sounds.len() == 1));
    assert!(!matches!(
        list("readme.txt")().map(|l| l.location),
        Ok(Location::Textures { .. } | Location::Audio { .. })
    ));
}

#[test]
fn a_double_click_opens_the_window_or_with_the_setting_off_lists_the_contents() {
    let (s, ui) = game();
    ui.invoke_own_windows_changed(true);
    open_listing(&game_path(&s), "common.rpf/textures");
    ui.invoke_file_open(index_of("test.ytd") as i32);
    let win = texture_window::newest().expect("a texture window");
    assert_eq!(win.get_heading(), "test.ytd");
    assert!(win.get_loading(), "it reads the dictionary in the background");

    // With the setting off, no window opens.
    ui.invoke_own_windows_changed(false);
    assert!(!enabled() && with_app(|a| a.cfg.own_windows) == Some(false));
    win.invoke_close_window();
    open_listing(&game_path(&s), "common.rpf");
    ui.invoke_file_open(index_of("sounds.awc") as i32);
    assert!(sound_window::newest().is_none());
    set_enabled(true);
}

#[test]
fn the_context_menu_takes_the_other_way_of_opening() {
    let (s, ui) = game();
    // With the setting off, a double click lists the contents and the menu opens the window.
    ui.invoke_own_windows_changed(false);
    open_listing(&game_path(&s), "common.rpf/textures");
    crate::callbacks::row_action(&ui, index_of("test.ytd"), "open-other");
    let win = texture_window::newest().expect("a texture window from the context menu");
    assert_eq!(win.get_heading(), "test.ytd");
    win.invoke_close_window();
    ui.invoke_own_windows_changed(true);
    set_enabled(true);
}

#[test]
fn the_setting_is_shown_and_changed_in_the_settings_window() {
    let (_s, ui) = game();
    ui.set_own_windows(true);
    settings_ui::open(&ui, 2);
    let win = settings_ui::window().expect("the settings window");
    assert!(win.get_own_windows());
    win.invoke_own_windows_changed(false);
    assert!(!enabled());
    assert_eq!(with_app(|a| a.cfg.own_windows), Some(false));
    set_enabled(true);
}
