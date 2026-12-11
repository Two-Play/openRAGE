//! The window shown while a game archive is copied before its first change, on the testing backend.

use std::fs;

use openrage_app::install::{Dest, FirstCopy, Op};

use super::*;
use crate::util::test_support::*;

fn window_at(s: &Scratch, vpath: &str) -> AppWindow {
    install_app(Some(&game_path(s)));
    let ui = headless();
    navigate_now(&ui, vpath, true);
    ui.set_edit_mode(true);
    ui
}

fn new_folder() -> Vec<(String, OpTarget)> {
    vec![("common.rpf/data/fresh".into(), OpTarget::Op(Op::CreateDir))]
}

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(10), "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn shown_in(game: &Path, vpath: &str) -> Vec<String> {
    let (listing, _) = browser::list(game, vpath, None, false).expect("listing");
    listing.items.into_iter().map(|i| i.name).collect()
}

#[test]
fn the_first_change_to_a_game_archive_shows_the_copy_while_it_runs_in_the_background() {
    let s = game_folder();
    let ui = window_at(&s, "common.rpf/data");
    run_archive_ops(&ui, new_folder(), "Created folder fresh".into(), None);
    // The call returns at once: the copy and the change run on a worker thread, the window says what happens.
    assert!(ui.get_busy());
    assert!(ui.get_copy_visible());
    assert!(ui.get_copy_to_overlay());
    assert_eq!((ui.get_copy_name().as_str(), ui.get_copy_more()), ("common.rpf", 0));
    assert!(!ui.get_copy_size().is_empty());
    let copy = game_path(&s).join("mods/common.rpf");
    wait_until("the copy in the mods folder", || {
        copy.is_file() && !game_path(&s).join("mods/common.rpf.openrage-tmp").exists()
    });
    wait_until("the change", || shown_in(&game_path(&s), "mods/common.rpf/data").contains(&"fresh".to_owned()));
    // The change is done when the window is no longer busy; that closes it.
    set_busy(&ui, false, String::new());
    assert!(!ui.get_copy_visible());
}

#[test]
fn a_change_to_the_copy_already_in_the_mods_folder_shows_no_window() {
    let s = game_folder();
    s.write("game/mods/common.rpf", &sample_archive());
    let ui = window_at(&s, "common.rpf/data");
    run_archive_ops(&ui, new_folder(), "Created folder fresh".into(), None);
    assert!(ui.get_busy());
    assert!(!ui.get_copy_visible());
}

#[test]
fn writing_into_the_game_file_keeps_its_original_first_and_says_so() {
    let s = game_folder();
    let before = fs::read(game_path(&s).join("common.rpf")).unwrap();
    let ui = window_at(&s, "common.rpf/data");
    let dest = Some(Dest::Game { keep_original: true });
    run_archive_ops_to(&ui, new_folder(), "Created folder fresh".into(), None, dest);
    assert!(ui.get_copy_visible());
    assert!(!ui.get_copy_to_overlay(), "the original is kept, nothing goes into the mods folder");
    let kept = game_path(&s).join("mods/.openrage/originals/common.rpf");
    wait_until("the kept original", || fs::read(&kept).is_ok_and(|k| k == before));
    wait_until("the change in the game's own archive", || {
        shown_in(&game_path(&s), "common.rpf/data").contains(&"fresh".to_owned())
    });
    assert!(!game_path(&s).join("mods/common.rpf").exists(), "no copy in the mods folder");
}

#[test]
fn writing_into_the_game_file_without_keeping_originals_shows_no_window() {
    let s = game_folder();
    let ui = window_at(&s, "common.rpf/data");
    run_archive_ops_to(&ui, new_folder(), "x".into(), None, Some(Dest::Game { keep_original: false }));
    assert!(!ui.get_copy_visible());
}

#[test]
fn several_archives_are_named_once_each() {
    let s = game_folder();
    s.write("game/other.rpf", &sample_archive());
    install_app(Some(&game_path(&s)));
    let vpaths = ["common.rpf/data/a", "COMMON.rpf/b", "other.rpf/c", "readme.txt"];
    let copies = first_copies(&game_path(&s), vpaths, Dest::Overlay);
    let names: Vec<&str> = copies.iter().map(|c| c.rel.as_str()).collect();
    assert_eq!(names, ["common.rpf", "other.rpf"]);
    let ui = headless();
    show(&ui, copies);
    assert_eq!((ui.get_copy_name().as_str(), ui.get_copy_more()), ("common.rpf", 1));
    hide(&ui);
    assert!(!ui.get_copy_visible());
}

#[test]
fn the_progress_follows_the_file_being_written_and_never_goes_back() {
    let s = Scratch::new("copy-progress");
    let partial = s.path().join("big.rpf.openrage-tmp");
    let copy = FirstCopy { rel: "big.rpf".into(), size: 400, partial: partial.clone(), to_overlay: true };
    assert_eq!(progress(std::slice::from_ref(&copy)), 0.0, "not started");
    fs::write(&partial, vec![0u8; 100]).unwrap();
    assert_eq!(progress(std::slice::from_ref(&copy)), 0.25);
    install_app(None);
    let ui = headless();
    show(&ui, vec![copy]);
    refresh(&ui);
    assert_eq!(ui.get_copy_progress(), 0.25);
    // Done: the partial file is renamed to the copy; the window keeps what it showed until it closes.
    fs::remove_file(&partial).unwrap();
    refresh(&ui);
    assert_eq!(ui.get_copy_progress(), 0.25);
    hide(&ui);
}
