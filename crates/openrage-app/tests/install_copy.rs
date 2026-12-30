//! Copying whole files into the game or overlay folder (drops) and duplicating game files into the overlay
//! folder; every copy can be undone, the files of one copy at once. Only GTA V and RDR2 folders: for GTA IV
//! the write target is read from the user's settings.

mod common;

use common::Scratch;
use openrage_app::install::{LooseFile, LooseRoot, copy_loose, duplicate_to_overlay, is_archive_name, undo_last};
use openrage_app::journal::Journal;

fn gta5(name: &str) -> Scratch {
    let s = Scratch::new(name);
    s.write("game/GTA5.exe", b"");
    s.write("game/x64a.rpf", b"archive");
    s.write("game/x64/data/old.txt", b"old");
    s.write("game/readme.txt", b"readme");
    s
}

fn source(s: &Scratch, rel: &str, data: &[u8]) -> LooseFile {
    let path = s.write(&format!("drop/{rel}"), data);
    LooseFile { rel: rel.to_owned(), source: path }
}

fn read(s: &Scratch, rel: &str) -> Option<String> {
    std::fs::read_to_string(s.join(rel)).ok()
}

#[test]
fn files_copied_into_the_game_folder_are_undone_in_one_step() {
    let s = gta5("copy-game");
    let game = s.join("game");
    let files = [source(&s, "new.txt", b"new"), source(&s, "old.txt", b"changed"), source(&s, "sub/deep.txt", b"d")];
    assert_eq!(copy_loose(&game, LooseRoot::Game, "x64/data", &files, "Copied 3 files").unwrap(), 3);
    assert_eq!(read(&s, "game/x64/data/new.txt").as_deref(), Some("new"));
    assert_eq!(read(&s, "game/x64/data/old.txt").as_deref(), Some("changed"));
    assert_eq!(read(&s, "game/x64/data/sub/deep.txt").as_deref(), Some("d"));
    let entries = Journal::new(&game.join("mods")).entries().unwrap();
    assert_eq!(entries.len(), 3);
    assert!(entries.iter().all(|e| e.step && e.group.as_deref() == Some("Copied 3 files (change 1)")));

    let undone = undo_last(&game).unwrap().unwrap();
    assert_eq!(undone.description, "Copied 3 files");
    assert_eq!(read(&s, "game/x64/data/new.txt"), None);
    assert_eq!(read(&s, "game/x64/data/sub/deep.txt"), None);
    assert_eq!(read(&s, "game/x64/data/old.txt").as_deref(), Some("old"), "the replaced file is back");
    assert!(Journal::new(&game.join("mods")).entries().unwrap().is_empty());
}

#[test]
fn two_copies_are_two_steps_and_a_single_file_is_no_group() {
    let s = gta5("copy-steps");
    let game = s.join("game");
    copy_loose(&game, LooseRoot::Overlay, "x64", &[source(&s, "a.txt", b"a"), source(&s, "b.txt", b"b")], "first")
        .unwrap();
    copy_loose(&game, LooseRoot::Overlay, "x64", &[source(&s, "c.txt", b"c")], "second").unwrap();
    let newest = Journal::new(&game.join("mods")).entries().unwrap().remove(0);
    assert_eq!((newest.step, newest.group), (false, None));
    assert_eq!(read(&s, "game/mods/x64/c.txt").as_deref(), Some("c"));
    undo_last(&game).unwrap();
    assert!(read(&s, "game/mods/x64/a.txt").is_some(), "the first copy is a step of its own");
    undo_last(&game).unwrap();
    assert!(read(&s, "game/mods/x64/a.txt").is_none() && read(&s, "game/mods/x64/b.txt").is_none());
    assert!(undo_last(&game).unwrap().is_none());
}

#[test]
fn the_game_archives_and_the_journal_folder_are_never_written_and_nothing_is_half_done() {
    let s = gta5("copy-refused");
    let game = s.join("game");
    let files = [source(&s, "fine.txt", b"x"), source(&s, "X64A.RPF", b"evil")];
    let error = copy_loose(&game, LooseRoot::Game, "", &files, "d").unwrap_err().to_string();
    assert_eq!(error, "X64A.RPF is one of the game's archives; they are never replaced");
    assert_eq!(read(&s, "game/x64a.rpf").as_deref(), Some("archive"));
    assert!(read(&s, "game/fine.txt").is_none(), "nothing is copied when one file is refused");
    // In the overlay folder an archive copy is what mods are made of.
    copy_loose(&game, LooseRoot::Overlay, "", &files[1..], "d").unwrap();
    assert_eq!(read(&s, "game/mods/X64A.RPF").as_deref(), Some("evil"));
    let journal = [source(&s, "a.txt", b"x")];
    let error = copy_loose(&game, LooseRoot::Overlay, ".openrage/journal", &journal, "d").unwrap_err().to_string();
    assert_eq!(error, ".openrage/journal/a.txt: the .openrage folder belongs to OpenRAGE");
    let short = copy_loose(&game, LooseRoot::Overlay, "OPENRA~1/journal", &journal, "d").unwrap_err().to_string();
    assert!(short.ends_with("belongs to OpenRAGE"), "{short}");
    let error = copy_loose(&game, LooseRoot::Game, "../outside", &journal, "d").unwrap_err().to_string();
    assert_eq!(error, "../outside/a.txt: not a valid path");
    assert_eq!(copy_loose(&game, LooseRoot::Game, "", &[], "d").unwrap_err().to_string(), "nothing to copy");
    let missing = [LooseFile { rel: "m.txt".into(), source: s.join("drop/missing.txt") }];
    assert!(copy_loose(&game, LooseRoot::Game, "", &missing, "d").unwrap_err().to_string().ends_with("is not a file"));
    assert!(is_archive_name("a.IMG") && is_archive_name("b.rpf") && !is_archive_name("c.ytd"));
}

#[test]
fn rdr2_files_copied_into_its_game_folder_can_be_undone() {
    let s = Scratch::new("copy-rdr2");
    s.write("game/RDR2.exe", b"");
    std::fs::create_dir_all(s.join("game/lml/replace")).unwrap();
    let game = s.join("game");
    copy_loose(&game, LooseRoot::Game, "lml", &[source(&s, "stream.txt", b"s")], "Copied stream.txt").unwrap();
    assert_eq!(read(&s, "game/lml/stream.txt").as_deref(), Some("s"));
    assert!(read(&s, "lml/stream.txt").is_none(), "not next to the game folder");
    undo_last(&game).unwrap();
    assert!(read(&s, "game/lml/stream.txt").is_none());
}

#[test]
fn a_loose_game_file_or_archive_is_duplicated_into_the_mods_folder_once() {
    let s = gta5("duplicate");
    let game = s.join("game");
    let (path, created) = duplicate_to_overlay(&game, "readme.txt").unwrap();
    assert_eq!((path, created), (game.join("mods/readme.txt"), true));
    assert_eq!(read(&s, "game/mods/readme.txt").as_deref(), Some("readme"));
    let (path, created) = duplicate_to_overlay(&game, "/X64A.rpf").unwrap();
    assert_eq!((path, created), (game.join("mods/x64a.rpf"), true), "the game's casing is kept");
    assert!(!duplicate_to_overlay(&game, "x64a.rpf").unwrap().1, "already there");
    let newest = Journal::new(&game.join("mods")).entries().unwrap().remove(0);
    assert_eq!(newest.description, "Copied x64a.rpf into the mods folder");
    undo_last(&game).unwrap();
    assert!(read(&s, "game/mods/x64a.rpf").is_none());
    undo_last(&game).unwrap();
    assert!(read(&s, "game/mods/readme.txt").is_none());
    assert_eq!(read(&s, "game/readme.txt").as_deref(), Some("readme"), "the game file stays");
}

#[test]
fn duplicating_refuses_what_has_no_copy_in_the_overlay_folder() {
    let s = gta5("duplicate-refused");
    let game = s.join("game");
    assert_eq!(
        duplicate_to_overlay(&game, "mods/a.txt").unwrap_err().to_string(),
        "mods/a.txt is already in the mods folder"
    );
    assert_eq!(
        duplicate_to_overlay(&game, "none.txt").unwrap_err().to_string(),
        "none.txt not found in the game folder"
    );
    assert_eq!(duplicate_to_overlay(&game, "../x").unwrap_err().to_string(), "../x: not a valid path");
    let rdr2 = Scratch::new("duplicate-rdr2");
    rdr2.write("game/RDR2.exe", b"");
    let error = duplicate_to_overlay(&rdr2.join("game"), "a.rpf").unwrap_err().to_string();
    assert_eq!(error, "a.rpf: Red Dead Redemption 2 loads only single files of its archives from lml/replace");
}
