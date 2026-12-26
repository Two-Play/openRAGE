//! The edges of writing into the mods folder: loose files, new archives, kept originals, and operations that fail.
//! Only for GTA V and RDR2 folders: for GTA IV the target is read from the user's settings.

mod common;

use std::path::Path;

use common::Scratch;
use openrage_app::install::{
    Dest, Op, WriteTarget, apply, apply_at, apply_step, can_write_in_game, create_archive, differs_from_original,
    first_copy, originals, put_loose, remove_loose, restore_original, set_write_target, split, undo_last, write_target,
};
use openrage_app::journal::{Journal, Kind};
use rage_rpf::ArchiveWriter;
use rage_rpf::vfs::Node;

fn fake_game(name: &str) -> Scratch {
    let game = Scratch::new(name);
    let mut nested = ArchiveWriter::new();
    nested.add_file("inner.txt", b"inner".to_vec()).unwrap();
    nested.add_file("deep/more.txt", b"more".to_vec()).unwrap();
    let mut w = ArchiveWriter::new();
    w.add_file("data/a.txt", b"original".to_vec()).unwrap();
    w.add_file("dlc.rpf", nested.build().unwrap()).unwrap();
    game.write("update/Update.rpf", &w.build().unwrap());
    game.write("GTA5.exe", b"");
    game.write("Readme.TXT", b"readme");
    game
}

fn read(root: &Path, vpath: &str) -> Option<Vec<u8>> {
    match rage_mods::resolve(root, vpath, None).ok()?.0 {
        Node::ArchiveFile(rpf, id) => rpf.read(id).ok(),
        Node::PlainFile(p) => std::fs::read(p).ok(),
        _ => None,
    }
}

fn error_of<T>(result: anyhow::Result<T>) -> String {
    result.err().expect("an error").to_string()
}

#[test]
fn a_virtual_path_is_split_at_the_first_archive_that_exists() {
    let game = fake_game("split");
    let target = split(game.path(), "UPDATE\\update.rpf\\dlc.rpf/inner.txt").unwrap();
    assert_eq!((target.archive.as_str(), target.inner.as_str()), ("UPDATE/update.rpf", "dlc.rpf/inner.txt"));
    let in_mods = split(game.path(), "mods/update/update.rpf/data/a.txt").unwrap();
    assert_eq!((in_mods.archive.as_str(), in_mods.inner.as_str()), ("update/update.rpf", "data/a.txt"));
    assert_eq!(split(game.path(), "update/update.rpf").unwrap().inner, "");
    assert!(split(game.path(), "update/other.rpf/a.txt").is_none(), "no such archive");
    assert!(split(game.path(), "Readme.TXT").is_none());
    assert!(split(game.path(), "").is_none());
}

#[test]
fn a_path_outside_every_archive_cannot_be_applied_to_one() {
    let game = fake_game("apply-outside");
    let result = apply_at(game.path(), None, "Readme.TXT", Op::Remove, "x");
    assert_eq!(error_of(result), "Readme.TXT is not inside an archive");
    let missing = apply(game.path(), None, "update/none.rpf", &[("a".into(), Op::CreateDir)], "x");
    assert_eq!(error_of(missing), "update/none.rpf not found in the game folder");
    assert!(!game.join("mods/update/none.rpf").exists());
}

#[test]
fn removing_what_is_not_there_is_an_error_and_changes_nothing() {
    let game = fake_game("remove-missing");
    let ops = [("data/a.txt".to_owned(), Op::Set(b"x".to_vec())), ("data/none.txt".to_owned(), Op::Remove)];
    let error = error_of(apply(game.path(), None, "update/Update.rpf", &ops, "x"));
    assert_eq!(error, "data/none.txt: no such entry");
    assert_eq!(read(game.path(), "update/Update.rpf/data/a.txt").unwrap(), b"original");
    assert!(Journal::new(&game.join("mods")).entries().unwrap().iter().all(|e| e.kind == Kind::Created));
}

#[test]
fn operations_inside_a_nested_archive_rebuild_it() {
    let game = fake_game("nested-ops");
    let ops = [
        ("dlc.rpf/inner.txt".to_owned(), Op::Set(b"changed".to_vec())),
        ("dlc.rpf/deep/more.txt".to_owned(), Op::Remove),
        ("dlc.rpf/new".to_owned(), Op::CreateDir),
        ("dlc.rpf/inner.txt.bak".to_owned(), Op::Set(b"copy".to_vec())),
        ("dlc.rpf/deep".to_owned(), Op::Rename("dlc.rpf/shallow".to_owned())),
    ];
    apply(game.path(), None, "update/Update.rpf", &ops, "nested").unwrap();
    let at = |p: &str| read(game.path(), &format!("update/Update.rpf/dlc.rpf/{p}"));
    assert_eq!(at("inner.txt").unwrap(), b"changed");
    assert_eq!(at("inner.txt.bak").unwrap(), b"copy");
    assert!(at("deep/more.txt").is_none() && at("shallow/more.txt").is_none());
    assert!(matches!(
        rage_mods::resolve(game.path(), "update/Update.rpf/dlc.rpf/new", None).unwrap().0,
        Node::ArchiveDir(..)
    ));
    let leftovers = game.join("mods/.openrage/tmp").read_dir().map_or(0, |entries| entries.count());
    assert_eq!(leftovers, 0, "no temporary files stay");
}

#[test]
fn a_nested_entry_cannot_be_moved_out_of_its_archive() {
    let game = fake_game("nested-move");
    let ops = [("dlc.rpf/inner.txt".to_owned(), Op::Rename("data/inner.txt".to_owned()))];
    let error = error_of(apply(game.path(), None, "update/Update.rpf", &ops, "x"));
    assert_eq!(error, "cannot move dlc.rpf/inner.txt out of dlc.rpf");
    assert_eq!(read(game.path(), "update/Update.rpf/dlc.rpf/inner.txt").unwrap(), b"inner");
}

#[test]
fn a_failing_operation_in_a_nested_archive_names_it() {
    let game = fake_game("nested-fail");
    let ops = [("dlc.rpf/none.txt".to_owned(), Op::Remove)];
    let error = apply(game.path(), None, "update/Update.rpf", &ops, "x").err().unwrap();
    assert_eq!(error.to_string(), "editing dlc.rpf");
    assert_eq!(error.root_cause().to_string(), "none.txt: no such entry");
}

#[test]
fn a_loose_file_keeps_the_games_casing_and_loses_a_mods_prefix() {
    let game = fake_game("loose-put");
    let path = put_loose(game.path(), "/mods/readme.txt", b"new", "put").unwrap();
    assert_eq!(path, game.join("mods/Readme.TXT"));
    assert_eq!(std::fs::read(&path).unwrap(), b"new");
    assert_eq!(std::fs::read(game.join("Readme.TXT")).unwrap(), b"readme", "the game's own file stays");
    let fresh = put_loose(game.path(), "config/New.ini", b"x", "new").unwrap();
    assert_eq!(fresh, game.join("mods/config/New.ini"));
    assert_eq!(error_of(put_loose(game.path(), "../escape.txt", b"x", "x")), "../escape.txt: not a valid path");
    assert!(!game.path().parent().unwrap().join("escape.txt").exists());
}

#[test]
fn a_loose_file_is_removed_from_the_mods_folder_only() {
    let game = fake_game("loose-remove");
    assert_eq!(error_of(remove_loose(game.path(), "Readme.TXT", "x")), "there is no overlay folder");
    put_loose(game.path(), "Readme.TXT", b"changed", "put").unwrap();
    assert_eq!(
        error_of(remove_loose(game.path(), "GTA5.exe", "x")),
        "GTA5.exe is not in the mods folder; game files themselves are never deleted"
    );
    remove_loose(game.path(), "mods/readme.txt", "remove").unwrap();
    assert!(!game.join("mods/Readme.TXT").exists());
    undo_last(game.path()).unwrap().unwrap();
    let restored = std::fs::read(game.join("mods/Readme.TXT")).unwrap();
    assert_eq!(restored, b"changed", "restored under the spelling it had, not the one it was removed with");
    let names: Vec<_> = std::fs::read_dir(game.join("mods")).unwrap().flatten().map(|e| e.file_name()).collect();
    assert!(names.iter().any(|n| n == "Readme.TXT") && !names.iter().any(|n| n == "readme.txt"));
}

#[test]
fn rdr2_takes_no_loose_files_and_no_new_archives() {
    let game = Scratch::new("rdr2-loose");
    game.write("RDR2.exe", b"");
    assert!(error_of(put_loose(game.path(), "a.txt", b"x", "x")).contains("only files inside the game's archives"));
    assert_eq!(
        error_of(create_archive(game.path(), "x.rpf", "x", None)),
        "x.rpf: new top-level archives are not loaded for RDR2"
    );
}

#[test]
fn a_new_archive_is_empty_recorded_and_refused_when_it_exists() {
    let game = fake_game("create");
    let path = create_archive(game.path(), "x64/dlcpacks/pack/dlc.rpf", "create", Some("Pack")).unwrap();
    assert_eq!(path, game.join("mods/x64/dlcpacks/pack/dlc.rpf"));
    assert!(matches!(
        rage_mods::resolve(game.path(), "x64/dlcpacks/pack/dlc.rpf", None).unwrap().0,
        Node::ArchiveDir(..)
    ));
    let entries = Journal::new(&game.join("mods")).entries().unwrap();
    assert_eq!((entries[0].kind.clone(), entries[0].group.as_deref()), (Kind::Created, Some("Pack")));
    let again = error_of(create_archive(game.path(), "x64/dlcpacks/pack/dlc.rpf", "again", None));
    assert!(again.ends_with("dlc.rpf already exists"), "{again}");
    assert_eq!(error_of(create_archive(game.path(), "../x.rpf", "x", None)), "../x.rpf: not a valid path");
    undo_last(game.path()).unwrap();
    assert!(!path.exists());
    let bare = Scratch::new("create-none");
    assert!(undo_last(bare.path()).unwrap().is_none(), "no mods folder, nothing to undo");
}

#[test]
fn writing_into_the_game_is_offered_except_for_gta_vi() {
    let game = fake_game("target");
    assert_eq!(write_target(game.path()), WriteTarget::Overlay, "the mods folder unless chosen");
    assert!(can_write_in_game(game.path()));
    let gta6 = Scratch::new("target-gta6");
    gta6.write("game_scarlett_master.exe", b"");
    assert!(!can_write_in_game(gta6.path()));
    assert_eq!(
        error_of(set_write_target(gta6.path(), WriteTarget::Game)),
        "GTA VI archives are read-only: changes cannot be written into its game folder"
    );
}

#[test]
fn the_first_change_to_a_game_archive_copies_it_once() {
    let game = fake_game("first-copy");
    let size = std::fs::metadata(game.join("update/Update.rpf")).unwrap().len();
    let copy = first_copy(game.path(), "update/update.rpf", Dest::Overlay).expect("a copy into the mods folder");
    assert_eq!((copy.rel.as_str(), copy.size, copy.to_overlay), ("update/Update.rpf", size, true));
    assert_eq!(copy.partial, game.join("mods/update/Update.rpf.openrage-tmp"));
    let kept = first_copy(game.path(), "update/Update.rpf", Dest::Game { keep_original: true }).expect("the original");
    assert!(!kept.to_overlay);
    assert_eq!(kept.partial, game.join("mods/.openrage/originals/update/Update.openrage-tmp"));
    assert_eq!(first_copy(game.path(), "update/Update.rpf", Dest::Game { keep_original: false }), None);
    assert_eq!(first_copy(game.path(), "update/other.rpf", Dest::Overlay), None, "no such archive");

    apply(game.path(), None, "update/Update.rpf", &[("data/b.txt".into(), Op::Set(b"b".to_vec()))], "b").unwrap();
    assert!(game.join("mods/update/Update.rpf").is_file());
    assert!(!copy.partial.exists(), "the partial copy was renamed when complete");
    assert_eq!(first_copy(game.path(), "update/Update.rpf", Dest::Overlay), None, "copied already");
}

#[test]
fn kept_originals_are_listed_compared_and_put_back() {
    let game = fake_game("originals");
    assert!(originals(game.path()).unwrap().is_empty(), "no mods folder");
    assert!(!differs_from_original(game.path(), "pc/a.dat"));
    game.write("pc/a.dat", b"changed");
    game.write("pc/same.dat", &vec![7u8; (1 << 20) + 5]);
    game.write("mods/.openrage/originals/pc/a.dat", b"original");
    game.write("mods/.openrage/originals/pc/same.dat", &vec![7u8; (1 << 20) + 5]);
    game.write("mods/.openrage/originals/pc/half.dat.openrage-tmp", b"partial");
    assert_eq!(originals(game.path()).unwrap(), ["pc/a.dat", "pc/same.dat"]);
    assert!(differs_from_original(game.path(), "pc/a.dat"));
    assert!(!differs_from_original(game.path(), "pc/same.dat"));
    assert!(
        differs_from_original(game.path(), "pc/never-kept.dat"),
        "without a kept original there is nothing to match"
    );

    let restored = restore_original(game.path(), "/PC/A.dat").unwrap();
    assert_eq!(restored, game.join("pc/a.dat"));
    assert_eq!(std::fs::read(&restored).unwrap(), b"original");
    assert_eq!(originals(game.path()).unwrap(), ["pc/same.dat"], "the restored original is no longer kept");
}

#[test]
fn a_file_of_another_size_or_content_differs() {
    let game = fake_game("originals-differ");
    game.write("mods/.openrage/originals/a.dat", &vec![1u8; (1 << 20) + 10]);
    game.write("a.dat", &vec![1u8; (1 << 20) + 11]);
    assert!(differs_from_original(game.path(), "a.dat"), "another length");
    let mut other = vec![1u8; (1 << 20) + 10];
    *other.last_mut().unwrap() = 2;
    game.write("a.dat", &other);
    assert!(differs_from_original(game.path(), "a.dat"), "another last byte");
    other[(1 << 20) + 9] = 1;
    game.write("a.dat", &other);
    assert!(!differs_from_original(game.path(), "a.dat"));
}

#[test]
fn restoring_needs_a_kept_original() {
    let game = fake_game("restore-none");
    assert_eq!(error_of(restore_original(game.path(), "pc/a.dat")), "no originals are kept for this game");
    game.write("mods/.keep", b"");
    assert_eq!(error_of(restore_original(game.path(), "pc/a.dat")), "no original of pc/a.dat is kept");
}

#[test]
fn changes_to_two_archives_are_one_step_or_none() {
    let g = fake_game("two-archives");
    let other = std::fs::read(g.join("update/Update.rpf")).unwrap();
    g.write("x64b.rpf", &other);
    let set = |archive: &str| (format!("{archive}/new.txt"), Op::Set(b"new".to_vec()));
    let dest = Dest::chosen(g.path());
    let step = |changes| apply_step(g.path(), None, changes, "both", dest);
    let there = || ["update/update.rpf", "x64b.rpf"].map(|a| read(g.path(), &format!("{a}/new.txt")).is_some());
    assert_eq!(step(vec![set("update/update.rpf"), set("x64b.rpf")]).unwrap().len(), 2);
    assert_eq!(there(), [true, true]);
    undo_last(g.path()).unwrap();
    assert_eq!(there(), [false, false]);
    // The second fails: the first is taken back.
    let missing = ("x64b.rpf/nothing.txt".to_owned(), Op::Remove);
    assert!(step(vec![set("update/update.rpf"), missing]).is_err());
    assert_eq!(there(), [false, false]);
}
