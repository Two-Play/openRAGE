use slint::Model;

use super::*;
use crate::util::test_support::*;

fn dict() -> Arc<TextureDictionary> {
    let s = game_folder();
    install_app(Some(&game_path(&s)));
    match container_window::list("common.rpf/textures/test.ytd")().expect("listed").location {
        Location::Textures { dict, .. } => dict,
        _ => panic!("not a texture dictionary"),
    }
}

/// A window with the test dictionary read into it.
fn window() -> (AppWindow, TextureWindow, Shared) {
    let dict = dict();
    let ui = headless();
    open(&ui, "common.rpf/textures/test.ytd");
    let (id, win, state) =
        OPEN.with(|o| o.borrow().last().map(|(i, w, s)| (*i, w.clone_strong(), Rc::clone(s)))).expect("a window");
    loaded(&win, id, Ok((dict, false)));
    (ui, win, state)
}

fn names(win: &TextureWindow) -> Vec<String> {
    win.get_rows().iter().map(|r| r.name.to_string()).collect()
}

#[test]
fn a_texture_is_described_by_its_size_format_and_mip_maps() {
    let dict = dict();
    let t = &dict.textures[0];
    assert_eq!(summary(t), format!("8 × 8, {}, 1 mip map", t.format.name()));
    let details = details(t);
    assert!(details.starts_with("Width: 8 · Height: 8 · Pixel format: "), "{details}");
    assert!(details.contains("Mip maps: 1 · Usage: "), "{details}");
}

#[test]
fn the_search_finds_names_in_any_case() {
    let dict = dict();
    assert_eq!(matching(&dict, ""), [0, 1]);
    assert_eq!(matching(&dict, " BET "), [1]);
    assert!(matching(&dict, "gamma").is_empty());
}

#[test]
fn pictures_are_shrunk_for_the_grid_but_never_grown() {
    let small = (4, 2, vec![7; 4 * 2 * 4]);
    assert_eq!(shrink(small.clone(), 128), small);
    let (w, h, rgba) = shrink((256, 64, vec![1; 256 * 64 * 4]), 128);
    assert_eq!((w, h, rgba.len()), (128, 32, 128 * 32 * 4));
}

#[test]
fn the_window_lists_the_textures_and_shows_the_first() {
    let (_ui, win, state) = window();
    assert!(!win.get_loading());
    assert_eq!((win.get_total(), names(&win)), (2, vec!["alpha".to_owned(), "beta".to_owned()]));
    assert_eq!((win.get_picked(), win.get_name().as_str()), (0, "alpha"));
    assert!(win.get_details().starts_with("Width: 8"));
    assert_eq!(win.get_rows().row_data(1).map(|r| r.index), Some(1));

    // A search keeps the picked texture while it is listed, else picks the first it finds.
    win.invoke_query_edited("ALP".into());
    assert_eq!((names(&win), win.get_picked()), (vec!["alpha".to_owned()], 0));
    win.invoke_query_edited("beta".into());
    assert_eq!((names(&win), win.get_name().as_str()), (vec!["beta".to_owned()], "beta"));
    win.invoke_query_edited("nothing".into());
    assert_eq!((win.get_rows().row_count(), win.get_picked()), (0, -1));
    win.invoke_query_edited("".into());
    win.invoke_pick(1);
    assert_eq!(win.get_name(), "beta");
    assert_eq!(state.borrow().shown, [0, 1]);
}

#[test]
fn a_file_that_is_no_dictionary_says_so() {
    let (_ui, win, _) = window();
    let id = OPEN.with(|o| o.borrow().last().map(|(i, ..)| *i)).expect("open");
    loaded(&win, id, Err("This file is not a texture dictionary.".into()));
    assert_eq!(win.get_error(), "This file is not a texture dictionary.");
}

#[test]
fn opening_it_again_brings_the_same_window_and_closing_keeps_the_view() {
    let (ui, win, _) = window();
    let count = OPEN.with(|o| o.borrow().len());
    open(&ui, "common.rpf/textures/test.ytd");
    assert_eq!(OPEN.with(|o| o.borrow().len()), count, "no second window for the same dictionary");
    win.set_grid(true);
    win.set_alpha_background(true);
    win.invoke_close_window();
    assert_eq!(OPEN.with(|o| o.borrow().len()), count - 1);
    assert_eq!(VIEW.with(Cell::get), (false, true, true));
    open(&ui, "common.rpf/textures/test.ytd");
    let next = newest().expect("a new window");
    assert!(next.get_grid() && next.get_alpha_background() && !next.get_original_size());
    VIEW.with(|v| v.set((false, false, false)));
}

#[test]
fn exports_write_dds_files_into_a_folder_of_the_dictionarys_name() {
    let dict = dict();
    let out = Scratch::new("texture-window-export");
    let msg = write_textures(&dict, None, out.path(), "test", false);
    assert!(msg.starts_with("Exported 2 texture(s)"), "{msg}");
    assert!(out.path().join("test/alpha.dds").is_file() && out.path().join("test/beta.dds").is_file());
    let msg = write_textures(&dict, Some(&[1]), out.path(), "test", true);
    assert!(msg.starts_with("Exported 1 texture(s)"), "{msg}");
    assert!(out.path().join("beta.png").is_file());
}

#[test]
fn a_texture_named_on_opening_is_picked_in_any_case() {
    let dict = dict();
    let ui = headless();
    open_at(&ui, "common.rpf/textures/test.ytd", Some("BETA"));
    let (id, win, state) =
        OPEN.with(|o| o.borrow().last().map(|(i, w, s)| (*i, w.clone_strong(), Rc::clone(s)))).expect("a window");
    loaded(&win, id, Ok((dict, false)));
    assert_eq!((win.get_picked(), win.get_name().as_str()), (1, "beta"));
    // Opening it again picks another texture in the same window; an unknown name keeps the pick.
    open_at(&ui, "common.rpf/textures/test.ytd", Some("alpha"));
    assert_eq!(win.get_name(), "alpha");
    open_at(&ui, "common.rpf/textures/test.ytd", Some("gamma"));
    assert_eq!(win.get_name(), "alpha");
    assert_eq!(row_named(&state.borrow(), "Beta"), Some(1));
}

#[test]
fn show_in_the_file_list_opens_the_dictionary_with_the_picked_texture_selected() {
    let (ui, win, state) = window();
    win.invoke_pick(1);
    let path = list_path(&state.borrow(), win.get_picked());
    assert_eq!(path, "common.rpf/textures/test.ytd/beta");
    assert_eq!(list_path(&state.borrow(), -1), "common.rpf/textures/test.ytd");
    // The file browser opens the dictionary and selects the texture (in a game folder that stays).
    let game = game_folder();
    install_app(Some(&game_path(&game)));
    navigate_now(&ui, &path, true);
    assert_eq!(ui.get_address().as_str(), "common.rpf/textures/test.ytd");
    let selected = with_app(|a| a.selected.and_then(|i| a.listing.as_ref().map(|l| l.items[i].name.clone())));
    assert_eq!(selected.as_deref(), Some("beta"));
    assert!(ui.get_file_selected() >= 0);
}

fn press(win: &TextureWindow, key: slint::platform::Key) {
    let text: slint::SharedString = key.into();
    win.window().dispatch_event(slint::platform::WindowEvent::KeyPressed { text: text.clone() });
    win.window().dispatch_event(slint::platform::WindowEvent::KeyReleased { text });
}

#[test]
fn the_arrow_keys_pick_textures_as_soon_as_the_window_opens() {
    use slint::platform::Key;
    let (_ui, win, _state) = window();
    win.show().unwrap();
    assert_eq!(win.get_picked(), 0);
    press(&win, Key::DownArrow);
    assert_eq!(win.get_picked(), 1);
    press(&win, Key::DownArrow);
    assert_eq!(win.get_picked(), 1, "the last texture stays picked");
    press(&win, Key::LeftArrow);
    assert_eq!(win.get_picked(), 0);
    win.set_grid(true);
    press(&win, Key::RightArrow);
    assert_eq!(win.get_picked(), 1);
    press(&win, Key::UpArrow);
    assert_eq!(win.get_picked(), 0, "up goes a line of tiles back, here to the first");
    win.hide().unwrap();
}

#[test]
fn an_export_from_the_window_waits_for_a_running_task_and_says_so_there() {
    let (ui, win, state) = window();
    let dict = state.borrow().dict.clone().expect("read");
    let out = Scratch::new("texture-window-busy");
    set_busy(&ui, true, "Installing…".into());
    let export = |ui: &AppWindow| {
        export_into(ui, win.as_weak(), Arc::clone(&dict), None, "test".into(), out.path().to_path_buf(), false)
    };
    assert!(export(&ui).is_none());
    assert_eq!(ui.get_status(), mods_ui::WAIT_FOR_TASK);
    assert_eq!(win.get_status(), mods_ui::WAIT_FOR_TASK);
    assert_eq!(std::fs::read_dir(out.path()).unwrap().count(), 0);
}

#[test]
fn a_refusal_in_another_window_goes_away_when_the_export_starts() {
    let (_ui, win, _) = window();
    let notice = || mods_ui::also_in(win.as_weak(), TextureWindow::get_status, TextureWindow::set_status);
    notice()(true);
    assert_eq!(win.get_status(), mods_ui::WAIT_FOR_TASK);
    notice()(false);
    assert_eq!(win.get_status(), "");
    win.set_status("Something else".into());
    notice()(false);
    assert_eq!(win.get_status(), "Something else");
}
