//! The drop dialog on the testing backend: what it offers, and that its choices copy (and Undo takes the copy out).

use super::super::*;
use super::support::*;
use crate::util::test_support::*;

fn dialog(ui: &AppWindow) -> [String; 7] {
    [
        ui.get_drop_title(),
        ui.get_drop_names(),
        ui.get_drop_here_path(),
        ui.get_drop_here_note(),
        ui.get_drop_mods_path(),
        ui.get_drop_mods_note(),
        if ui.get_drop_here_ok() { "here" } else { "-" }.into(),
    ]
    .map(|s| s.to_string())
}

#[test]
fn a_drop_on_a_game_archive_offers_only_the_mods_folder() {
    let s = game_folder();
    let ui = window_at(&s, "common.rpf/data");
    drop_on(&ui, &outside(&s, &[("hello.txt", "new hello"), ("new.txt", "new")]));
    assert!(ui.get_drop_visible());
    assert_eq!(
        dialog(&ui),
        [
            "Copy 2 files",
            "hello.txt, new.txt",
            "common.rpf/data",
            "The game's own archives are never changed.",
            "mods/common.rpf/data",
            "1 existing file is replaced.",
            "-"
        ]
    );
    assert!(ui.get_drop_mods_ok());
}

#[test]
fn a_drop_on_a_game_folder_offers_both() {
    let s = game_folder();
    let ui = window_at(&s, "");
    drop_on(&ui, &outside(&s, &[("readme.txt", "changed")]));
    assert_eq!(
        dialog(&ui),
        ["Copy readme.txt", "readme.txt", "the game folder", "1 existing file is replaced.", "mods", "", "here"]
    );
    assert!(ui.get_drop_mods_ok());
}

#[test]
fn copying_into_the_game_folder_can_be_undone_as_one_step() {
    let s = game_folder();
    let ui = window_at(&s, "");
    ui.set_edit_mode(true);
    s.write("drop/pack/a.txt", b"a");
    s.write("drop/pack/b.txt", b"b");
    drop_on(&ui, &[s.path().join("drop/pack"), s.write("drop/readme.txt", b"changed")]);
    assert_eq!(ui.get_drop_title(), "Copy 1 file and 1 folder (3 files)");
    ui.invoke_drop_copy(false);
    assert!(!ui.get_drop_visible());
    wait_until("the copied files", || {
        game_file(&s, "pack/a.txt").is_some()
            && game_file(&s, "pack/b.txt").is_some()
            && game_file(&s, "readme.txt").as_deref() == Some("changed")
    });
    assert_eq!(newest_change(&s).as_deref(), Some("Copied 1 file and 1 folder (3 files) to the game folder"));
    ui.invoke_undo();
    wait_until("undo", || game_file(&s, "readme.txt").as_deref() == Some("loose"));
    assert!(game_file(&s, "pack/a.txt").is_none() && game_file(&s, "pack/b.txt").is_none());
    assert_eq!(newest_change(&s), None, "one undo took the whole drop out");
}

#[test]
fn copying_to_the_mods_folder_puts_the_files_at_the_same_path() {
    let s = game_folder();
    std::fs::create_dir_all(game_path(&s).join("x64/data")).unwrap();
    let ui = window_at(&s, "x64/data");
    ui.set_edit_mode(true);
    drop_on(&ui, &outside(&s, &[("a.meta", "<a/>")]));
    assert_eq!(ui.get_drop_mods_path(), "mods/x64/data");
    ui.invoke_drop_copy(true);
    wait_until("the copy in the mods folder", || game_file(&s, "mods/x64/data/a.meta").is_some());
    assert!(game_file(&s, "x64/data/a.meta").is_none(), "the game folder stays as it is");
    ui.invoke_undo();
    wait_until("undo", || game_file(&s, "mods/x64/data/a.meta").is_none());
}

#[test]
fn copying_into_a_game_archive_goes_into_its_copy_in_the_mods_folder() {
    let s = game_folder();
    let ui = window_at(&s, "common.rpf/data");
    ui.set_edit_mode(true);
    let original = std::fs::read(game_path(&s).join("common.rpf")).unwrap();
    drop_on(&ui, &outside(&s, &[("new.txt", "new")]));
    ui.invoke_drop_copy(true);
    let read = || match rage_mods::resolve(&game_path(&s), "common.rpf/data/new.txt", None).ok()?.0 {
        vfs::Node::ArchiveFile(rpf, id) => rpf.read(id).ok(),
        _ => None,
    };
    wait_until("the entry in the archive copy", || read().as_deref() == Some(b"new".as_slice()));
    assert_eq!(std::fs::read(game_path(&s).join("common.rpf")).unwrap(), original, "the game's archive is untouched");
    assert_eq!(newest_change(&s).as_deref(), Some("Copied new.txt to mods/common.rpf/data"));
    ui.invoke_undo();
    wait_until("undo", || read().is_none());
}

#[test]
fn copying_needs_edit_mode_and_the_dialog_says_so() {
    let s = game_folder();
    let ui = window_at(&s, "");
    drop_on(&ui, &outside(&s, &[("new.txt", "new")]));
    assert!(ui.get_drop_visible(), "the dialog opens while editing is locked");
    ui.invoke_drop_copy(false);
    assert_eq!(ui.get_status(), "Copying needs edit mode: unlock editing, then drop the files again.");
    assert!(game_file(&s, "new.txt").is_none());
}

#[test]
fn a_refused_choice_copies_nothing() {
    let s = game_folder();
    let ui = window_at(&s, "common.rpf/data");
    ui.set_edit_mode(true);
    drop_on(&ui, &outside(&s, &[("new.txt", "new")]));
    ui.invoke_drop_copy(false);
    assert_eq!(ui.get_status(), "The game's own archives are never changed.");
    assert!(!ui.get_busy());
    ui.invoke_drop_copy(true);
    assert!(!ui.get_busy(), "the drop was used up");
}

#[test]
fn places_that_are_not_folders_or_empty_drops_say_why() {
    let s = game_folder();
    let ui = window_at(&s, "");
    drop_on(&ui, &[s.path().join("nothing-here")]);
    assert_eq!(ui.get_status(), "Nothing to copy: only files and folders (with files in them) can be dropped.");
    ui.invoke_files_dropped(slint::DataTransfer::default());
    assert_eq!(ui.get_status(), "Only files and folders can be dropped here.");
    show_items("!history", Location::History, Vec::new());
    drop_on(&ui, &outside(&s, &[("a.txt", "a")]));
    assert_eq!(ui.get_status(), "Drop files on a folder, or on a folder inside an archive.");
    assert!(!ui.get_drop_visible());
    install_app(None);
    drop_on(&ui, &outside(&s, &[("a.txt", "a")]));
    assert_eq!(ui.get_status(), "Open a game first.");
}
