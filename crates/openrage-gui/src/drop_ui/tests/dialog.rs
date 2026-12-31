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
fn a_drop_on_a_game_archive_offers_both_and_warns_about_the_original() {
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
            "Changes the game's own archive. The original is copied once first, which can take a while and as much \
             space as the archive. 1 existing file is replaced.",
            "mods/common.rpf/data",
            "1 existing file is replaced.",
            "here"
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
    // The journal is written after the files: wait for it, as for the files.
    wait_until("the journal", || {
        newest_change(&s).as_deref() == Some("Copied 1 file and 1 folder (3 files) to the game folder")
    });
    // Without an event loop the finished task cannot report back: end its busy state by hand.
    set_busy(&ui, false, String::new());
    ui.invoke_undo();
    // Undo puts back the changed file and takes out the new ones one after another, in the background.
    wait_until("undo", || {
        game_file(&s, "readme.txt").as_deref() == Some("loose")
            && game_file(&s, "pack/a.txt").is_none()
            && game_file(&s, "pack/b.txt").is_none()
    });
    wait_until("one undo taking the whole drop out", || newest_change(&s).is_none());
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
    // Without an event loop the finished task cannot report back: end its busy state by hand.
    set_busy(&ui, false, String::new());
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
    // Without an event loop the finished task cannot report back: end its busy state by hand.
    set_busy(&ui, false, String::new());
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
fn copy_here_in_a_game_archive_changes_the_archive_itself() {
    let s = game_folder();
    let ui = window_at(&s, "common.rpf/data");
    ui.set_edit_mode(true);
    let original = std::fs::read(game_path(&s).join("common.rpf")).unwrap();
    drop_on(&ui, &outside(&s, &[("new.txt", "new")]));
    ui.invoke_drop_copy(false);
    // The entry is readable once the archive's new table is written, the last step of the commit.
    let read = || match rage_mods::resolve(&game_path(&s), "common.rpf/data/new.txt", None).ok()?.0 {
        vfs::Node::ArchiveFile(rpf, id) => rpf.read(id).ok(),
        _ => None,
    };
    wait_until("the entry in the game's archive", || read().as_deref() == Some(b"new".as_slice()));
    wait_until("the journal", || newest_change(&s).as_deref() == Some("Copied new.txt to common.rpf/data"));
    assert!(!game_path(&s).join("mods/common.rpf").exists(), "no copy in the mods folder");
    // Without an event loop the finished task cannot report back: end its busy state by hand.
    set_busy(&ui, false, String::new());
    ui.invoke_undo();
    wait_until("undo", || read().is_none());
    wait_until("the original bytes", || {
        std::fs::read(game_path(&s).join("common.rpf")).is_ok_and(|now| now == original)
    });
}

#[test]
fn the_warning_says_whether_the_original_is_kept() {
    let here = Choice { shown: String::new(), target: Ok(Target::Archive { vpath: "a.rpf".into(), in_game: true }) };
    assert!(warned(&here, String::new(), true).ends_with("as much space as the archive."));
    assert!(warned(&here, "1 existing file is replaced.".into(), false).contains("No copy of the original is kept"));
    let copy = Choice { shown: String::new(), target: Ok(Target::Archive { vpath: "a.rpf".into(), in_game: false }) };
    assert_eq!(warned(&copy, "note".into(), true), "note");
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

#[test]
fn a_dropped_package_is_installed_not_copied() {
    let s = game_folder();
    let ui = window_at(&s, "");
    drop_on(&ui, &outside(&s, &[("mod.oiv", "not really a package")]));
    assert!(!ui.get_drop_visible());
    assert!(with_app(|a| a.pending_drop.is_none()));
}

#[test]
fn copying_waits_for_a_task_started_while_the_dialog_was_open() {
    let s = game_folder();
    let ui = window_at(&s, "");
    ui.set_edit_mode(true);
    drop_on(&ui, &outside(&s, &[("new.txt", "new")]));
    set_busy(&ui, true, "Installing…".into());
    ui.invoke_drop_copy(false);
    assert_eq!(ui.get_status(), mods_ui::WAIT_FOR_TASK);
    assert!(game_file(&s, "new.txt").is_none());
}

#[test]
fn the_dialog_speaks_the_windows_language() {
    let s = game_folder();
    let ui = window_at(&s, "common.rpf/data");
    crate::i18n::apply(&ui, Some("de"));
    s.write("drop/pack/a.txt", b"a");
    let files = outside(&s, &[("hello.txt", "new hello"), ("b.txt", "b"), ("c.txt", "c"), ("d.txt", "d")]);
    let more = [s.path().join("drop/pack"), s.path().join("nothing-here")];
    drop_on(&ui, &[files, more.to_vec()].concat());
    assert_eq!(
        dialog(&ui)[..4],
        [
            "4 Dateien und 1 Ordner (5 Dateien) kopieren",
            "hello.txt, b.txt, c.txt, d.txt und 1 weitere — ausgelassen (weder Datei noch Ordner): nothing-here",
            "common.rpf/data",
            "Ändert das Archiv des Spiels selbst. Das Original wird vorher einmal kopiert; das kann eine Weile dauern und \
             braucht so viel Platz wie das Archiv. 1 vorhandene Datei wird ersetzt.",
        ]
    );
    assert_eq!(ui.get_drop_mods_note(), "1 vorhandene Datei wird ersetzt.");
    ui.invoke_drop_copy(false);
    let locked = ui.get_status();
    assert!(!locked.is_empty() && !locked.contains("edit mode"), "{locked}");

    navigate_now(&ui, "", true);
    drop_on(&ui, &outside(&s, &[("common.rpf", "an archive")]));
    assert_eq!(ui.get_drop_title(), "common.rpf kopieren");
    assert_eq!(ui.get_drop_here_path(), "der Spielordner");
    assert_eq!(
        ui.get_drop_here_note(),
        "Das würde das Spielarchiv common.rpf ersetzen; Spielarchive werden nie ersetzt."
    );
    let pending = with_app(|a| a.pending_drop.take()).unwrap();
    ask(&ui, "Move 2 items".into(), "a, b".into(), pending, [0, 2]);
    assert_eq!(ui.get_drop_title(), "2 Elemente verschieben");
    assert_eq!(ui.get_drop_mods_note(), "2 vorhandene Dateien werden ersetzt.");
    crate::i18n::apply(&ui, Some("en"));
}

#[test]
fn every_place_that_is_refused_says_so_in_the_windows_language() {
    use openrage_app::batch::Game;
    install_app(None);
    let ui = headless();
    crate::i18n::apply(&ui, Some("de"));
    let mut reasons = Vec::new();
    for game in [Game::Rdr2, Game::Gta6, Game::Gta4] {
        for writes_in_game in [false, true] {
            let kind = GameKind { overlay: "mods", game, writes_in_game };
            for in_overlay in [false, true] {
                let folder = Place::Folder { rel: "x64".into(), in_overlay };
                let archive = Place::Archive { vpath: "a.rpf/hash".into(), in_overlay };
                for o in [offer(&kind, &folder, "mods"), offer(&kind, &archive, "mods")] {
                    reasons.extend([o.here.target.err(), o.mods.target.err()].into_iter().flatten());
                }
            }
        }
    }
    reasons.sort();
    reasons.dedup();
    assert_eq!(reasons.len(), 5, "{reasons:?}");
    for reason in &reasons {
        assert_ne!(told(reason), *reason);
    }
    crate::i18n::apply(&ui, Some("en"));
}
