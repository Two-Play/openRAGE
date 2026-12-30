use std::sync::Mutex;

use super::*;
use crate::util::test_support::*;

/// A game folder with a replaced archive, a new one and a game-only file in `x64`, open in a window at `vpath`.
fn modded(vpath: &str) -> (Scratch, AppWindow) {
    let s = game_folder();
    s.write("game/x64/a.rpf", b"game");
    s.write("game/x64/b.txt", b"game");
    s.write("game/mods/x64/a.rpf", b"mod");
    s.write("game/mods/x64/new.rpf", b"mod");
    install_app(Some(&game_path(&s)));
    with_app(|a| a.overlay = true);
    let ui = headless();
    crate::callbacks::wire_archive(&ui);
    navigate_now(&ui, vpath, true);
    (s, ui)
}

fn select(ui: &AppWindow, name: &str) {
    let row = with_app(|a| {
        let l = a.listing.as_ref()?;
        a.visible.iter().position(|&i| l.items[i].name == name)
    })
    .unwrap_or_else(|| panic!("{name} is not listed"));
    with_app(|a| a.selected = Some(a.visible[row]));
    ui.set_file_selected(row as i32);
}

fn paths_of(name: &str) -> Vec<PathBuf> {
    with_app(|a| {
        let l = a.listing.as_ref().unwrap();
        let item = l.items.iter().find(|i| i.name == name).unwrap();
        let mods = a.game_dir.as_deref().and_then(rage_mods::mods_dir);
        item_paths(l, item, mods.as_deref())
    })
}

#[test]
fn a_row_stands_for_the_file_the_list_shows() {
    let (s, _ui) = modded("x64");
    let game = game_path(&s);
    assert_eq!(paths_of("a.rpf"), [game.join("mods/x64/a.rpf")], "a mod's file, not the original it replaces");
    assert_eq!(paths_of("new.rpf"), [game.join("mods/x64/new.rpf")]);
    assert_eq!(paths_of("b.txt"), [game.join("x64/b.txt")]);
}

#[test]
fn a_game_folder_the_mods_folder_has_too_is_both() {
    let (s, _ui) = modded("");
    let game = game_path(&s);
    assert_eq!(paths_of("x64"), [game.join("mods/x64"), game.join("x64")]);
    assert_eq!(paths_of("readme.txt"), [game.join("readme.txt")]);
}

#[test]
fn without_the_overlay_the_mods_folder_is_a_folder_of_the_game() {
    let s = game_folder();
    s.write("game/mods/x64/a.rpf", b"mod");
    install_app(Some(&game_path(&s)));
    open_listing(&game_path(&s), "mods/x64");
    assert_eq!(paths_of("a.rpf"), [game_path(&s).join("mods/x64/a.rpf")]);
}

#[cfg(unix)]
#[test]
fn a_symlink_is_the_link_itself() {
    let s = game_folder();
    s.write("elsewhere/keep.txt", b"keep");
    std::os::unix::fs::symlink(s.path().join("elsewhere"), game_path(&s).join("link")).unwrap();
    install_app(Some(&game_path(&s)));
    open_listing(&game_path(&s), "");
    assert_eq!(paths_of("link"), [game_path(&s).join("link")]);
}

#[test]
fn only_rows_on_disk_offer_the_trash() {
    let (_s, ui) = modded("");
    let files = ui.get_files();
    assert!(slint::Model::iter(&files).all(|r| r.on_disk), "every row of a game folder is on disk");
    navigate_now(&ui, "common.rpf/data", true);
    assert!(slint::Model::iter(&ui.get_files()).all(|r| !r.on_disk), "entries of an archive are not");
    let pool = listing("x.ttpf", Location::Disk(PathBuf::from("/g/x.ttpf")), Vec::new());
    assert!(!on_disk(&pool), "the pages of a texture pool are not files");
}

#[test]
fn the_marked_rows_are_what_goes_and_their_names_are_listed() {
    let (s, ui) = modded("x64");
    marks::mark_all(&ui);
    let t = with_app(|a| targets(a));
    assert_eq!(t.names.len(), 3);
    assert!(t.paths.contains(&game_path(&s).join("x64/b.txt")));
    assert!(!t.paths.contains(&game_path(&s).join("x64/a.rpf")), "the original stays when its mod goes");
}

#[test]
fn asking_needs_edit_mode() {
    let (_s, ui) = modded("x64");
    select(&ui, "b.txt");
    ask(&ui);
    assert!(!ui.get_trash_visible());
    assert_eq!(ui.get_status(), "Unlock editing to move files to the trash.");
}

#[test]
fn game_files_get_the_strong_warning() {
    let (_s, ui) = modded("x64");
    ui.set_edit_mode(true);
    select(&ui, "b.txt");
    ask(&ui);
    assert!(ui.get_trash_visible());
    assert_eq!((ui.get_trash_count(), ui.get_trash_names().as_str(), ui.get_trash_more()), (1, "b.txt", 0));
    assert!(ui.get_trash_game_files());
}

#[test]
fn mods_alone_get_the_plain_question() {
    let (_s, ui) = modded("x64");
    ui.set_edit_mode(true);
    select(&ui, "new.rpf");
    ask(&ui);
    assert!(ui.get_trash_visible());
    assert!(!ui.get_trash_game_files());
}

#[test]
fn many_rows_show_the_first_names_and_count_the_rest() {
    let s = game_folder();
    for i in 0..8 {
        s.write(&format!("game/pack/f{i}.txt"), b"x");
    }
    install_app(Some(&game_path(&s)));
    let ui = headless();
    navigate_now(&ui, "pack", true);
    ui.set_edit_mode(true);
    marks::mark_all(&ui);
    ask(&ui);
    assert_eq!(ui.get_trash_count(), 8);
    assert_eq!(ui.get_trash_names().lines().count(), SHOWN);
    assert_eq!(ui.get_trash_more(), 3);
}

/// A trash that records what it is given and takes the file away, like the real one.
#[derive(Default)]
struct FakeBin(Mutex<Vec<PathBuf>>);

impl Bin for FakeBin {
    fn put(&self, path: &Path) -> Result<(), String> {
        self.0.lock().unwrap().push(path.to_path_buf());
        std::fs::remove_file(path).map_err(|e| e.to_string())
    }
}

#[test]
fn confirming_hands_the_paths_to_the_trash_in_the_background() {
    let (s, ui) = modded("x64");
    ui.set_edit_mode(true);
    select(&ui, "b.txt");
    ask(&ui);
    let bin = Arc::new(FakeBin::default());
    confirm_with(&ui, bin.clone());
    assert!(!ui.get_trash_visible());
    assert!(ui.get_busy());
    let start = Instant::now();
    while bin.0.lock().unwrap().is_empty() {
        assert!(start.elapsed() < Duration::from_secs(10), "the trash was never called");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(*bin.0.lock().unwrap(), [game_path(&s).join("x64/b.txt")]);
}

#[test]
fn confirming_without_a_question_does_nothing() {
    let (_s, ui) = modded("x64");
    ui.set_edit_mode(true);
    confirm_with(&ui, Arc::new(FakeBin::default()));
    assert!(!ui.get_busy());
}

#[test]
fn afterwards_the_folder_is_listed_again() {
    let (s, ui) = modded("x64");
    std::fs::remove_file(game_path(&s).join("x64/b.txt")).unwrap();
    finish(&ui, &Outcome { moved: 1, failed: Vec::new() });
    assert!(!slint::Model::iter(&ui.get_files()).any(|r| r.name == "b.txt"));
    assert_eq!(ui.get_status(), "Moved 1 item(s) to the trash");
    assert!(!ui.get_busy());
}

#[test]
fn a_failure_is_an_error_and_says_what_was_moved() {
    let (_s, ui) = modded("x64");
    let failed = vec![(PathBuf::from("/g/a"), "no trash".to_owned()), (PathBuf::from("/g/b"), "no trash".to_owned())];
    finish(&ui, &Outcome { moved: 1, failed });
    let a = Path::new("/g/a").display();
    assert_eq!(ui.get_status_error(), format!("Could not move {a} to the trash: no trash (1 more failed); 1 moved"));
}

#[test]
fn a_dialog_confirmed_while_a_task_runs_moves_nothing() {
    let (s, ui) = modded("x64");
    ui.set_edit_mode(true);
    select(&ui, "b.txt");
    ask(&ui);
    set_busy(&ui, true, "Installing…".into());
    let bin = Arc::new(FakeBin::default());
    confirm_with(&ui, bin.clone());
    assert_eq!(ui.get_status(), mods_ui::WAIT_FOR_TASK);
    assert!(!ui.get_trash_visible());
    assert!(bin.0.lock().unwrap().is_empty());
    assert!(game_path(&s).join("x64/b.txt").is_file());
}
