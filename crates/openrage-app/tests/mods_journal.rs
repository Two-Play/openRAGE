//! The change journal of the mods folder, and rebuilding an archive with edits.

mod common;

use std::collections::BTreeMap;
use std::sync::Arc;

use common::Scratch;
use openrage_app::journal::{Journal, Kind};
use openrage_app::repack::{Edit, repack, repack_into};
use rage_rpf::{ArchiveWriter, Backup, Rpf7};

fn journal(s: &Scratch) -> Journal {
    Journal::new(&s.join("mods"))
}

fn descriptions(j: &Journal) -> Vec<String> {
    j.entries().unwrap().into_iter().map(|e| e.description).collect()
}

#[test]
fn an_empty_journal_has_nothing_to_undo() {
    let s = Scratch::new("journal-empty");
    let j = journal(&s);
    assert!(j.entries().unwrap().is_empty());
    assert!(j.undo_last().unwrap().is_none());
    assert!(j.groups().unwrap().is_empty());
    assert_eq!(j.undo_group("x").unwrap_err().to_string(), "nothing recorded for \"x\"");
}

#[test]
fn entries_are_numbered_and_listed_newest_first() {
    let s = Scratch::new("journal-order");
    s.write("mods/a.rpf", b"");
    let j = journal(&s);
    assert_eq!(j.record_created("a.rpf", "first").unwrap(), 1);
    assert_eq!(j.record_created("a.rpf", "second\nline").unwrap(), 2);
    let entries = j.entries().unwrap();
    assert_eq!(entries.iter().map(|e| e.id).collect::<Vec<_>>(), [2, 1]);
    assert_eq!(entries[0].description, "second line", "a description is one line");
    assert_eq!(
        (entries[0].kind.clone(), entries[0].archive.as_str(), entries[0].group.clone()),
        (Kind::Created, "a.rpf", None)
    );
    assert!(entries[0].time >= entries[1].time);
}

#[test]
fn undoing_a_created_file_removes_it_and_a_missing_one_is_an_error() {
    let s = Scratch::new("journal-created");
    s.write("mods/x/a.rpf", b"data");
    let j = journal(&s);
    j.record_created("X/A.rpf", "created").unwrap();
    let undone = j.undo_last().unwrap().unwrap();
    assert_eq!(undone.description, "created");
    assert!(!s.join("mods/x/a.rpf").exists());
    j.record_created("x/a.rpf", "again").unwrap();
    let error = j.undo_last().unwrap_err().to_string();
    assert_eq!(error, "x/a.rpf no longer exists in the mods folder");
    assert_eq!(j.entries().unwrap().len(), 1, "an entry that could not be undone stays");
}

#[test]
fn an_edit_is_undone_from_its_backup() {
    let s = Scratch::new("journal-edit");
    let path = s.write("mods/a.rpf", b"NEW!yy");
    let j = journal(&s);
    let backup = Backup { old_len: 4, new_len: 6, region: b"old.".to_vec() };
    j.record_edit("a.rpf", "edit", &backup).unwrap();
    assert!(matches!(j.entries().unwrap()[0].kind, Kind::Edited { old_len: 4, new_len: 6, in_game: false }));
    j.undo_last().unwrap().unwrap();
    assert_eq!(std::fs::read(path).unwrap(), b"old.");
    assert!(j.entries().unwrap().is_empty());
}

#[test]
fn an_edit_is_not_undone_when_the_archive_changed_since() {
    let s = Scratch::new("journal-edit-changed");
    s.write("mods/a.rpf", b"NEW!yyzz");
    let j = journal(&s);
    j.record_edit("a.rpf", "edit", &Backup { old_len: 4, new_len: 6, region: b"old.".to_vec() }).unwrap();
    let error = j.undo_last().unwrap_err().to_string();
    assert!(error.starts_with("cannot undo \"edit\": "), "{error}");
    assert!(error.contains("length 8, expected 6"), "{error}");
    assert_eq!(std::fs::read(s.join("mods/a.rpf")).unwrap(), b"NEW!yyzz");
    assert_eq!(j.entries().unwrap().len(), 1);
}

#[test]
fn a_game_edit_is_undone_in_the_game_folder() {
    let s = Scratch::new("journal-game-edit");
    let path = s.write("pc/a.img", b"NEW!yy");
    s.write("mods/.keep", b"");
    let j = journal(&s);
    j.record_game_edit("pc/a.img", "in game", &Backup { old_len: 4, new_len: 6, region: b"old.".to_vec() }).unwrap();
    assert!(matches!(j.entries().unwrap()[0].kind, Kind::Edited { in_game: true, .. }));
    j.undo_last().unwrap();
    assert_eq!(std::fs::read(path).unwrap(), b"old.");
}

#[test]
fn a_written_file_is_restored_or_removed_on_undo() {
    let s = Scratch::new("journal-files");
    s.write("mods/cfg/a.txt", b"before");
    let j = journal(&s);
    let path = j.write_file(false, "CFG/a.txt", b"after", "overwrite").unwrap();
    assert_eq!(path, s.join("mods/cfg/a.txt"), "the existing file's own spelling is used");
    j.write_file(false, "new/b.txt", b"fresh", "create").unwrap();
    assert_eq!(std::fs::read(s.join("mods/new/b.txt")).unwrap(), b"fresh");
    j.undo_last().unwrap();
    assert!(!s.join("mods/new/b.txt").exists());
    j.undo_last().unwrap();
    assert_eq!(std::fs::read(s.join("mods/cfg/a.txt")).unwrap(), b"before");
}

#[test]
fn a_file_written_into_the_game_folder_is_undone_there() {
    let s = Scratch::new("journal-game-file");
    s.write("mods/.keep", b"");
    let j = journal(&s);
    j.write_file(true, "plugin.asi", b"asi", "plugin").unwrap();
    assert_eq!(std::fs::read(s.join("plugin.asi")).unwrap(), b"asi");
    assert!(matches!(j.entries().unwrap()[0].kind, Kind::FileWritten { in_game: true, existed: false }));
    j.undo_last().unwrap();
    assert!(!s.join("plugin.asi").exists());
}

#[test]
fn unsafe_or_missing_paths_are_refused() {
    let s = Scratch::new("journal-paths");
    s.write("mods/.keep", b"");
    let j = journal(&s);
    assert_eq!(
        j.write_file(false, "../x.txt", b"x", "escape").unwrap_err().to_string(),
        "../x.txt: not a valid relative path"
    );
    assert_eq!(j.delete_file("../x.txt", "escape").unwrap_err().to_string(), "../x.txt: not a valid relative path");
    assert_eq!(j.delete_file("nothing.txt", "delete").unwrap_err().to_string(), "no such file");
    assert!(j.entries().unwrap().is_empty(), "nothing is recorded for a refused change");
}

#[test]
fn a_deleted_file_comes_back_on_undo() {
    let s = Scratch::new("journal-delete");
    s.write("mods/a.txt", b"keep");
    let j = journal(&s);
    j.delete_file("a.txt", "delete").unwrap();
    assert!(!s.join("mods/a.txt").exists());
    j.undo_last().unwrap();
    assert_eq!(std::fs::read(s.join("mods/a.txt")).unwrap(), b"keep");
}

#[test]
fn a_file_deleted_under_another_spelling_comes_back_under_its_own() {
    let s = Scratch::new("journal-delete-case");
    s.write("mods/sub/a.txt", b"keep");
    let j = journal(&s);
    j.delete_file("SUB/A.TXT", "delete").unwrap();
    assert_eq!(j.entries().unwrap()[0].archive, "sub/a.txt");
    j.undo_last().unwrap();
    assert_eq!(std::fs::read(s.join("mods/sub/a.txt")).unwrap(), b"keep");
    let names: Vec<_> = std::fs::read_dir(s.join("mods/sub")).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(names, ["a.txt"]);
}

#[test]
fn a_group_is_undone_together_newest_first() {
    let s = Scratch::new("journal-group");
    s.write("mods/.keep", b"");
    let j = journal(&s);
    let pkg = Journal::new(&s.join("mods")).grouped(Some("Pkg 1"));
    j.write_file(false, "solo.txt", b"s", "solo").unwrap();
    pkg.write_file(false, "a.txt", b"a", "pkg a").unwrap();
    pkg.write_file(false, "b.txt", b"b", "pkg b").unwrap();
    assert_eq!(j.groups().unwrap(), [("Pkg 1".to_owned(), 2)]);
    let undone: Vec<String> = j.undo_group("Pkg 1").unwrap().into_iter().map(|e| e.description).collect();
    assert_eq!(undone, ["pkg b", "pkg a"]);
    assert_eq!(descriptions(&j), ["solo"]);
    assert!(!s.join("mods/a.txt").exists() && s.join("mods/solo.txt").exists());
}

#[test]
fn a_group_is_not_undone_after_a_later_change_to_one_of_its_files() {
    let s = Scratch::new("journal-group-later");
    s.write("mods/.keep", b"");
    let j = journal(&s);
    let pkg = Journal::new(&s.join("mods")).grouped(Some("Pkg"));
    pkg.write_file(false, "a.txt", b"a", "pkg a").unwrap();
    j.write_file(false, "A.txt", b"changed", "later").unwrap();
    let error = j.undo_group("Pkg").unwrap_err().to_string();
    assert_eq!(error, "\"later\" changed A.txt later; undo that first");
    assert_eq!(descriptions(&j), ["later", "pkg a"]);
}

#[test]
fn files_that_are_no_entry_are_skipped_but_keep_their_number() {
    let s = Scratch::new("journal-foreign");
    let j = journal(&s);
    j.record_created("a.rpf", "known").unwrap();
    let dir = s.join("mods/.openrage/journal");
    // `1.txt` is not how entries are named: it must not stand in for `000001.txt`.
    std::fs::write(dir.join("1.txt"), "kind=mystery\n").unwrap();
    std::fs::write(dir.join("notes.txt"), "kind=created\n").unwrap();
    std::fs::write(dir.join("000003.bin"), b"orphan").unwrap();
    assert_eq!(descriptions(&j), ["known"]);
    assert_eq!(j.record_created("b.rpf", "next").unwrap(), 4, "no file name's number is used again");
}

#[test]
fn a_damaged_entry_is_never_overwritten() {
    let s = Scratch::new("journal-damaged");
    let j = journal(&s);
    let damaged = s.write("mods/.openrage/journal/000007.txt", b"\xff\xfe");
    let lone = s.write("mods/.openrage/journal/000001.bin", b"keep");
    assert_eq!(j.entries().unwrap().len(), 1);
    assert_eq!(j.record_created("a.rpf", "next").unwrap(), 8);
    assert_eq!(std::fs::read(damaged).unwrap(), b"\xff\xfe");
    assert_eq!(std::fs::read(lone).unwrap(), b"keep");
}

#[test]
fn a_damaged_entry_is_listed_and_blocks_only_what_came_before_it() {
    let s = Scratch::new("journal-damaged-between");
    s.write("mods/.keep", b"");
    let j = journal(&s);
    j.write_file(false, "old.txt", b"o", "older").unwrap();
    s.write("mods/.openrage/journal/000002.txt", b"\xff\xfe");
    j.write_file(false, "new.txt", b"n", "newer").unwrap();

    let entries = j.entries().unwrap();
    assert_eq!(entries.iter().map(|e| e.id).collect::<Vec<_>>(), [3, 2, 1]);
    assert!(matches!(entries[1].kind, Kind::Damaged { locked: false, .. }));
    assert!(entries[1].description.starts_with("Damaged entry 000002 (cannot be undone): "));
    assert_eq!(entries[1].archive, ".openrage/journal/000002.txt");
    assert!(entries[1].time > 0);
    // It is not the newest yet.
    let error = j.discard_newest().unwrap_err().to_string();
    assert_eq!(error, "change 3 (\"newer\") can be undone, so it is kept");

    assert_eq!(j.undo_last().unwrap().unwrap().description, "newer");
    let error = j.undo_last().unwrap_err().to_string();
    assert!(error.starts_with("change 2 is damaged and cannot be undone ("), "{error}");
    assert!(error.contains("nor can the changes before it") && error.contains("discard"), "{error}");
    assert!(s.join("mods/old.txt").exists());

    assert_eq!(j.discard_newest().unwrap().unwrap().id, 2);
    assert_eq!(j.undo_last().unwrap().unwrap().description, "older");
    assert!(!s.join("mods/old.txt").exists());
    assert!(j.discard_newest().unwrap().is_none());
}

#[test]
fn a_healthy_entry_is_never_discarded() {
    let s = Scratch::new("journal-discard-healthy");
    s.write("mods/.keep", b"");
    let j = journal(&s);
    j.write_file(false, "a.txt", b"a", "healthy").unwrap();
    assert!(!j.entries().unwrap()[0].discardable());
    assert!(j.discard_newest().is_err());
    assert_eq!(descriptions(&j), ["healthy"]);
}

#[test]
fn what_cannot_be_trusted_in_an_entry_makes_it_damaged() {
    let s = Scratch::new("journal-incomplete");
    let target = s.write("mods/a.txt", b"mine");
    let j = journal(&s);
    for text in [
        "",
        "kind=mystery\narchive=a.txt\n",
        "kind=created\n",
        "archive=a.txt\nkind=file\n",
        "archive=a.txt\nkind=file\nin_game=false\n",
        "archive=a.txt\nkind=file\nin_game=yes\nexisted=false\n",
        "archive=a.txt\nkind=edited\nold_len=4\n",
        "archive=a.txt\nkind=edited\nold_len=4\nnew_len=x\n",
    ] {
        s.write("mods/.openrage/journal/000001.txt", text.as_bytes());
        assert!(matches!(j.entries().unwrap()[0].kind, Kind::Damaged { .. }), "{text:?}");
        assert!(j.undo_last().is_err(), "{text:?}");
        assert_eq!(std::fs::read(&target).unwrap(), b"mine", "{text:?}");
    }
}

#[test]
fn an_entry_without_its_backup_cannot_be_undone_but_discarded() {
    let s = Scratch::new("journal-no-backup");
    let target = s.write("mods/a.txt", b"mine");
    let j = journal(&s);
    j.write_file(false, "old.txt", b"older", "older change").unwrap();
    s.write(
        "mods/.openrage/journal/000002.txt",
        b"archive=a.txt\ndescription=Edit\nkind=file\nexisted=true\ngroup=Pkg\n",
    );
    let entry = j.entries().unwrap().remove(0);
    // Still says which file stays changed and which package it belongs to.
    assert_eq!((entry.archive.as_str(), entry.group.as_deref()), ("a.txt", Some("Pkg")));
    assert_eq!(entry.description, "Edit (cannot be undone: backup missing)");
    assert!(matches!(entry.kind, Kind::Damaged { locked: false, .. }) && entry.discardable());
    let error = j.undo_last().unwrap_err().to_string();
    assert!(error.contains("its backup 000002.bin is missing, so a.txt stays as changed"), "{error}");
    assert!(j.undo_group("Pkg").is_err());

    assert_eq!(j.discard_newest().unwrap().unwrap().id, 2);
    assert_eq!(std::fs::read(target).unwrap(), b"mine", "nothing in the game is changed");
    assert_eq!(j.undo_last().unwrap().unwrap().description, "older change");
}

#[test]
fn an_entry_that_needs_no_backup_is_not_damaged_without_one() {
    let s = Scratch::new("journal-no-backup-needed");
    let j = journal(&s);
    j.write_file(false, "new.txt", b"new", "new file").unwrap();
    let entry = j.entries().unwrap().remove(0);
    assert!(matches!(entry.kind, Kind::FileWritten { existed: false, .. }) && !entry.discardable());
    assert!(j.undo_last().unwrap().is_some());
}

#[test]
fn discarding_removes_the_backup_too() {
    let s = Scratch::new("journal-discard-bin");
    let text = s.write("mods/.openrage/journal/000001.txt", b"broken");
    let bin = s.write("mods/.openrage/journal/000001.bin", b"old");
    journal(&s).discard_newest().unwrap().unwrap();
    assert!(!text.exists() && !bin.exists());
}

#[test]
fn a_planted_entry_can_be_discarded_and_older_changes_undone() {
    let s = Scratch::new("journal-discard-planted");
    s.write("mods/.keep", b"");
    let outside = s.write("outside.txt", b"mine");
    let j = journal(&s);
    j.write_file(false, "a.txt", b"a", "older").unwrap();
    s.write("mods/.openrage/journal/000002.txt", b"archive=../outside.txt\nkind=created\ndescription=planted\n");
    assert!(j.undo_last().is_err());
    assert_eq!(j.discard_newest().unwrap().unwrap().description, "planted");
    assert_eq!(std::fs::read(outside).unwrap(), b"mine");
    assert_eq!(j.undo_last().unwrap().unwrap().description, "older");
}

#[test]
fn a_package_is_not_uninstalled_past_a_newer_damaged_entry() {
    let s = Scratch::new("journal-group-damaged");
    s.write("mods/.keep", b"");
    let j = journal(&s);
    let pkg = Journal::new(&s.join("mods")).grouped(Some("Pkg"));
    pkg.write_file(false, "a.txt", b"a", "pkg a").unwrap();
    s.write("mods/.openrage/journal/000002.txt", b"broken");
    pkg.write_file(false, "b.txt", b"b", "pkg b").unwrap();
    let error = j.undo_group("Pkg").unwrap_err().to_string();
    assert!(error.starts_with("change 2 is damaged"), "{error}");
    assert!(s.join("mods/a.txt").exists() && s.join("mods/b.txt").exists());
    assert_eq!(j.entries().unwrap().len(), 3);
}

#[test]
fn a_package_installed_after_a_damaged_entry_can_be_uninstalled() {
    let s = Scratch::new("journal-group-after-damaged");
    s.write("mods/.openrage/journal/000001.txt", b"broken");
    let j = journal(&s);
    Journal::new(&s.join("mods")).grouped(Some("Pkg")).write_file(false, "a.txt", b"a", "pkg a").unwrap();
    assert_eq!(j.undo_group("Pkg").unwrap().len(), 1);
    assert_eq!(j.entries().unwrap().len(), 1);
}

/// Root ignores these permissions, so this test expects an ordinary user.
#[cfg(unix)]
#[test]
fn an_entry_that_may_not_be_read_is_not_discarded() {
    use std::os::unix::fs::PermissionsExt;
    let s = Scratch::new("journal-locked");
    s.write("mods/a.rpf", b"");
    let j = journal(&s);
    j.record_created("a.rpf", "fine").unwrap();
    let text = s.join("mods/.openrage/journal/000001.txt");
    std::fs::set_permissions(&text, std::fs::Permissions::from_mode(0o000)).unwrap();
    assert!(matches!(j.entries().unwrap()[0].kind, Kind::Damaged { locked: true, .. }));
    let error = j.discard_newest().unwrap_err().to_string();
    assert!(error.ends_with("make its file readable and try again"), "{error}");
    std::fs::set_permissions(&text, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(descriptions(&j), ["fine"]);
}

#[test]
fn an_entry_that_points_outside_is_not_undone() {
    let s = Scratch::new("journal-planted");
    let outside = s.write("outside.txt", b"mine");
    let absolute = outside.to_string_lossy().into_owned();
    for path in ["../outside.txt", absolute.as_str()] {
        for kind in [
            "kind=created",
            "kind=edited\nold_len=1\nnew_len=4",
            "kind=file\nexisted=true",
            "kind=file\nexisted=false",
            "kind=file\nin_game=true\nexisted=false",
        ] {
            s.write("mods/.openrage/journal/000001.txt", format!("archive={path}\n{kind}\n").as_bytes());
            s.write("mods/.openrage/journal/000001.bin", b"evil");
            let error = journal(&s).undo_last().unwrap_err().to_string();
            assert!(error.starts_with("change 1 names") && error.contains(": not undone"), "{error}");
            assert_eq!(std::fs::read(&outside).unwrap(), b"mine", "{path} {kind}");
        }
    }
}

#[test]
fn the_journal_folder_cannot_be_written_or_deleted_through_the_journal() {
    let s = Scratch::new("journal-own-folder");
    let kept = s.write("mods/.openrage/journal/keep", b"x");
    let j = journal(&s);
    for (in_game, rel) in [
        (false, ".openrage/journal/1.txt"),
        (false, "a/.OpenRAGE/x"),
        (false, ".openrage./journal/1.txt"),
        (true, "mods/.OpenRAGE/x"),
        (true, "mods\\.openrage \\journal\\1.txt"),
        // The names Windows may know the folder by.
        (false, "OPENRA~1/journal/1.txt"),
        (true, "mods\\openra~2.\\journal\\1.txt"),
        (false, "OP3F0A~1/journal/1.txt"),
    ] {
        let error = j.write_file(in_game, rel, b"evil", "planted").unwrap_err().to_string();
        assert!(error.ends_with("belongs to OpenRAGE"), "{rel}: {error}");
    }
    let error = j.delete_file(".openrage/journal/keep", "planted").unwrap_err().to_string();
    assert!(error.ends_with("belongs to OpenRAGE"), "{error}");
    assert_eq!(std::fs::read(kept).unwrap(), b"x");
    assert!(j.entries().unwrap().is_empty());
}

#[test]
fn names_that_only_resemble_a_short_name_of_the_journal_folder_are_written() {
    let s = Scratch::new("journal-short-names");
    let j = journal(&s);
    for rel in ["openra~a/x", "openra~/x", "openrage/x", "OPTION~1/x", "op3f0a/x", "xopenra~1/x"] {
        j.write_file(false, rel, b"x", "written").unwrap();
    }
    assert_eq!(j.entries().unwrap().len(), 6);
}

#[test]
fn a_journal_folder_that_cannot_be_listed_is_an_error_not_an_empty_history() {
    let s = Scratch::new("journal-unreadable");
    assert!(journal(&s).entries().unwrap().is_empty(), "no journal yet");
    // A file in its place cannot be listed, whoever runs the test.
    s.write("mods/.openrage/journal", b"x");
    let j = journal(&s);
    for error in [j.entries().unwrap_err(), j.undo_last().unwrap_err(), j.groups().unwrap_err()] {
        assert!(error.to_string().starts_with("reading "), "{error}");
    }
}

#[test]
fn a_write_that_fails_leaves_no_entry() {
    let s = Scratch::new("journal-failed-write");
    s.write("mods/folder/a.txt", b"a");
    let j = journal(&s);
    j.record_created("a.rpf", "earlier").unwrap();
    // A folder is refused before recording; a file in place of a parent folder fails after it.
    assert!(j.write_file(false, "folder", b"x", "onto a folder").is_err());
    assert!(j.write_file(false, "folder/a.txt/b.txt", b"x", "below a file").is_err());
    assert_eq!(descriptions(&j), ["earlier"]);
    assert_eq!(std::fs::read_dir(s.join("mods/.openrage/journal")).unwrap().count(), 1);
}

/// Root ignores these permissions, so this test expects an ordinary user.
#[cfg(unix)]
#[test]
fn a_failed_overwrite_or_removal_keeps_the_content_and_leaves_no_entry() {
    use std::os::unix::fs::PermissionsExt;
    let s = Scratch::new("journal-denied");
    let path = s.write("mods/d/a.txt", b"old");
    let j = journal(&s);
    let mode = |p: &std::path::Path, m| std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap();

    mode(&path, 0o444);
    assert!(j.write_file(false, "d/a.txt", b"new", "overwrite").is_err());
    mode(&path, 0o644);

    mode(&s.join("mods/d"), 0o555);
    assert!(j.delete_file("d/a.txt", "delete").is_err());
    mode(&s.join("mods/d"), 0o755);

    assert_eq!(std::fs::read(path).unwrap(), b"old");
    assert!(j.entries().unwrap().is_empty());
}

#[test]
fn game_entries_of_a_file_are_forgotten_case_insensitively() {
    let s = Scratch::new("journal-forget");
    s.write("mods/.keep", b"");
    s.write("pc/a.img", b"NEW!yy");
    let j = journal(&s);
    j.record_game_edit("pc/a.img", "edit 1", &Backup { old_len: 4, new_len: 6, region: b"old.".to_vec() }).unwrap();
    j.write_file(true, "pc/b.txt", b"b", "other file").unwrap();
    j.write_file(true, "PC/A.IMG.txt", b"x", "similar name").unwrap();
    j.record_created("pc/a.img", "a mods copy").unwrap();
    assert_eq!(j.forget_game_file("PC/A.img").unwrap(), 1);
    assert_eq!(descriptions(&j), ["a mods copy", "similar name", "other file"]);
    assert_eq!(j.forget_game_file("pc/none").unwrap(), 0);
}

fn archive() -> (Scratch, Arc<Rpf7>) {
    let s = Scratch::new("repack");
    let mut nested = ArchiveWriter::new();
    nested.add_file("deep/inner.txt", b"inner".to_vec()).unwrap();
    nested.add_file("keep.txt", b"keep".to_vec()).unwrap();
    let mut w = ArchiveWriter::new();
    w.add_file("data/a.txt", b"original".to_vec()).unwrap();
    w.add_file("data/b.txt", b"bee".to_vec()).unwrap();
    w.add_file("dlc.rpf", nested.build().unwrap()).unwrap();
    let path = s.write("a.rpf", &w.build().unwrap());
    let rpf = Arc::new(Rpf7::open(&path, None).unwrap());
    (s, rpf)
}

fn contents(s: &Scratch, bytes: &[u8], rel: &str) -> Option<Vec<u8>> {
    let path = s.write("out.rpf", bytes);
    let rpf = Rpf7::open(&path, None).unwrap();
    let mut dir = Rpf7::ROOT;
    for part in rel.split('/') {
        let id = rpf.find_child(dir, part)?;
        if rpf.entry(id).is_archive() {
            let inner = rpf.open_child(id).unwrap();
            let rest = rel.split_once(&format!("{part}/")).unwrap().1;
            let mut d = Rpf7::ROOT;
            let mut found = None;
            for p in rest.split('/') {
                let c = inner.find_child(d, p)?;
                found = Some(c);
                d = c;
            }
            return inner.read(found?).ok();
        }
        if !rpf.entry(id).is_dir() {
            return rpf.read(id).ok();
        }
        dir = id;
    }
    None
}

fn edits(list: &[(&str, Edit)]) -> BTreeMap<String, Edit> {
    list.iter().map(|(p, e)| ((*p).to_owned(), e.clone())).collect()
}

#[test]
fn an_archive_is_rebuilt_with_added_replaced_and_removed_files() {
    let (s, rpf) = archive();
    let out = repack(
        &rpf,
        &edits(&[
            ("data/a.txt", Edit::Set(b"changed".to_vec())),
            ("data/b.txt", Edit::Remove),
            ("new/c.txt", Edit::Set(b"cee".to_vec())),
        ]),
    )
    .unwrap();
    assert_eq!(contents(&s, &out, "data/a.txt").unwrap(), b"changed");
    assert!(contents(&s, &out, "data/b.txt").is_none());
    assert_eq!(contents(&s, &out, "new/c.txt").unwrap(), b"cee");
    assert_eq!(contents(&s, &out, "dlc.rpf/keep.txt").unwrap(), b"keep", "untouched entries are copied");
}

#[test]
fn edits_reach_into_nested_archives() {
    let (s, rpf) = archive();
    let out = repack(
        &rpf,
        &edits(&[
            ("dlc.rpf/deep/inner.txt", Edit::Set(b"changed".to_vec())),
            ("dlc.rpf/keep.txt", Edit::Remove),
            ("DLC.rpf/added.txt", Edit::Set(b"added".to_vec())),
        ]),
    )
    .unwrap();
    assert_eq!(contents(&s, &out, "dlc.rpf/deep/inner.txt").unwrap(), b"changed");
    assert!(contents(&s, &out, "dlc.rpf/keep.txt").is_none());
    assert_eq!(contents(&s, &out, "dlc.rpf/added.txt").unwrap(), b"added");
    assert_eq!(contents(&s, &out, "data/a.txt").unwrap(), b"original");
}

#[test]
fn removing_what_is_not_there_is_an_error() {
    let (_s, rpf) = archive();
    let error = repack(&rpf, &edits(&[("data/none.txt", Edit::Remove)])).unwrap_err().to_string();
    assert_eq!(error, "data/none.txt: no such entry to remove");
    let nested = repack(&rpf, &edits(&[("dlc.rpf/none.txt", Edit::Remove)])).unwrap_err();
    assert_eq!(nested.to_string(), "rebuilding dlc.rpf");
    assert_eq!(nested.root_cause().to_string(), "none.txt: no such entry to remove");
}

#[test]
fn streaming_gives_the_same_archive_and_its_length() {
    let (s, rpf) = archive();
    let list = edits(&[("data/a.txt", Edit::Set(b"streamed".to_vec()))]);
    let mut streamed = Vec::new();
    let written = repack_into(&rpf, &list, &mut streamed).unwrap();
    assert_eq!(written, streamed.len() as u64);
    assert_eq!(contents(&s, &streamed, "data/a.txt").unwrap(), b"streamed");
    assert_eq!(repack(&rpf, &list).unwrap().len(), streamed.len());
}

#[test]
fn no_edits_keep_every_file() {
    let (s, rpf) = archive();
    let out = repack(&rpf, &BTreeMap::new()).unwrap();
    assert_eq!(contents(&s, &out, "data/b.txt").unwrap(), b"bee");
    assert_eq!(contents(&s, &out, "dlc.rpf/deep/inner.txt").unwrap(), b"inner");
}

#[test]
fn a_folder_that_lost_its_last_file_stays() {
    let (s, rpf) = archive();
    let out = repack(&rpf, &edits(&[("data/a.txt", Edit::Remove), ("data/b.txt", Edit::Remove)])).unwrap();
    let rpf = Rpf7::open(&s.write("out.rpf", &out), None).unwrap();
    let data = rpf.find_child(Rpf7::ROOT, "data").expect("the folder is still there");
    assert!(rpf.entry(data).is_dir());
}

#[test]
fn a_created_folder_is_undone_as_far_as_it_is_empty() {
    let game = Scratch::new("journal-folder");
    let mods = game.join("mods");
    std::fs::create_dir_all(mods.join("There")).unwrap();
    let journal = Journal::new(&mods);
    journal.create_folder(false, "there/a/b/c", "Created folder a").unwrap();
    assert!(mods.join("There/a/b/c").is_dir(), "in the folder that is there");
    assert!(journal.create_folder(false, "there/a", "again").is_err());
    assert!(journal.create_folder(false, ".openrage/x", "own").is_err());
    journal.undo_last().unwrap().unwrap();
    assert!(mods.join("There").is_dir() && !mods.join("There/a").exists());

    journal.create_folder(true, "x64/new", "Created folder new").unwrap();
    game.write("x64/other.txt", b"later");
    let undone = journal.undo_last().unwrap().unwrap();
    assert!(undone.kind.in_game());
    assert!(!game.join("x64/new").exists() && game.join("x64/other.txt").is_file());
    assert!(journal.entries().unwrap().is_empty());
}

#[test]
fn a_move_is_undone_and_never_replaces_anything() {
    let game = Scratch::new("journal-move");
    game.write("mods/a/x.txt", b"x");
    game.write("other.txt", b"other");
    let journal = Journal::new(&game.join("mods"));
    journal.move_path((false, "A/X.txt"), (false, "a/X.TXT"), "case").unwrap();
    assert!(game.join("mods/a/X.TXT").is_file());
    journal.move_path((false, "a/X.TXT"), (true, "x64/y.txt"), "Moved").unwrap();
    assert_eq!(std::fs::read(game.join("x64/y.txt")).unwrap(), b"x");
    assert!(journal.move_path((true, "x64/y.txt"), (true, "other.txt"), "over").is_err());
    assert!(journal.move_path((true, "mods"), (true, "renamed"), "own").is_err());
    assert_eq!(journal.entries().unwrap().len(), 2, "refused moves are not recorded");
    journal.undo_last().unwrap().unwrap();
    journal.undo_last().unwrap().unwrap();
    assert!(game.join("mods/a/x.txt").is_file());
    assert!(!game.join("x64/y.txt").exists());
}

#[test]
fn a_deleted_folder_comes_back_with_its_empty_folders() {
    let game = Scratch::new("journal-tree");
    game.write("mods/a/b/x.txt", b"x");
    std::fs::create_dir_all(game.join("mods/a/empty")).unwrap();
    let mods = game.join("mods");
    let journal = Journal::new(&mods).one_step("Deleted a");
    assert_eq!(journal.delete_tree("a", "Deleted a").unwrap(), 1);
    assert!(!mods.join("a").exists());
    journal.undo_last().unwrap().unwrap();
    assert_eq!(std::fs::read(mods.join("a/b/x.txt")).unwrap(), b"x");
    assert!(mods.join("a/empty").is_dir());
}

#[test]
fn a_move_that_names_a_path_outside_the_game_is_never_undone() {
    let game = Scratch::new("journal-bad-move");
    for (n, from) in ["../out.txt", ".openrage/journal/000001.txt"].into_iter().enumerate() {
        let text = format!(
            "time=1\narchive=a.txt\ndescription=x\nkind=moved\nfrom={from}\nfrom_in_game=false\nin_game=false\n"
        );
        game.write(&format!("mods/.openrage/journal/{:06}.txt", n + 1), text.as_bytes());
    }
    game.write("mods/a.txt", b"a");
    let journal = Journal::new(&game.join("mods"));
    for _ in 0..2 {
        assert!(journal.undo_last().unwrap_err().to_string().contains("not a path inside the game"));
        journal.discard_newest().unwrap().unwrap();
    }
    assert!(game.join("mods/a.txt").is_file());
}
