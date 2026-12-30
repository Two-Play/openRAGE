//! Folders in the archives of Red Dead Redemption 2: new, renamed and deleted.

use std::fs;
use std::path::{Path, PathBuf};

use openrage_app::install::{self, Op};
use openrage_app::journal::Journal;
use rage_rpf::rpf8_editor::{Rpf8Editor, empty_archive};
use rage_rpf::vfs::Node;

fn archive(at: &Path, files: &[(&str, Vec<u8>)]) {
    fs::write(at, empty_archive()).unwrap();
    let mut ed = Rpf8Editor::open(at, None, None).unwrap();
    for (path, data) in files {
        ed.set(path, data.clone()).unwrap();
    }
    ed.commit(&mut |_| Ok(())).unwrap();
}

fn game(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("openrage-rdr2-folders-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("RDR2.exe"), b"").unwrap();
    let inner = dir.join("inner.tmp");
    archive(&inner, &[("a/one.ymt", b"1".to_vec()), ("a/b/two.ymt", b"2".to_vec()), ("c/three.ymt", b"3".to_vec())]);
    let nested = fs::read(&inner).unwrap();
    fs::remove_file(&inner).unwrap();
    archive(&dir.join("update_1.rpf"), &[("x64/data/top.ymt", b"top".to_vec()), ("x64/inner.rpf", nested)]);
    dir
}

fn apply(game: &Path, vpath: &str, op: Op) -> anyhow::Result<()> {
    install::apply_at(game, None, vpath, op, "change").map(|_| ())
}

fn is_dir(game: &Path, vpath: &str) -> bool {
    matches!(rage_mods::resolve(game, vpath, None), Ok((Node::Rpf8Dir(..), _)))
}

fn read(game: &Path, vpath: &str) -> Option<Vec<u8>> {
    match rage_mods::resolve(game, vpath, None).ok()?.0 {
        Node::Rpf8File(rpf, i) => rpf.read(&rpf.entries()?[i]).ok(),
        Node::PlainFile(path) => fs::read(path).ok(),
        _ => None,
    }
}

#[test]
fn a_new_folder_beside_the_games_files_can_be_filled_renamed_and_deleted() {
    let game = game("added");
    apply(&game, "update_1.rpf/x64/new/deep", Op::CreateDir).unwrap();
    assert!(is_dir(&game, "update_1.rpf/x64/new/deep"));
    apply(&game, "update_1.rpf/x64/new/deep/f.ymt", Op::Set(b"f".to_vec())).unwrap();
    apply(&game, "update_1.rpf/x64/new", Op::Rename("x64/other".into())).unwrap();
    assert_eq!(read(&game, "update_1.rpf/x64/other/deep/f.ymt").as_deref(), Some(&b"f"[..]));
    assert!(!is_dir(&game, "update_1.rpf/x64/new"));
    apply(&game, "update_1.rpf/x64/other", Op::Remove).unwrap();
    assert!(!is_dir(&game, "update_1.rpf/x64/other"));
    let journal = Journal::new(&game.join("lml/replace"));
    while !journal.entries().unwrap().is_empty() {
        journal.undo_last().unwrap();
    }
    assert!(!is_dir(&game, "update_1.rpf/x64/new"));
    fs::remove_dir_all(&game).unwrap();
}

#[test]
fn the_games_own_folders_stay_as_they_are() {
    let game = game("own");
    for op in [Op::Rename("x64/other".into()), Op::Remove, Op::CreateDir] {
        assert!(apply(&game, "update_1.rpf/x64/data", op).is_err());
    }
    // Also with a replaced file in it, and as the target of a rename.
    apply(&game, "update_1.rpf/x64/data/top.ymt", Op::Set(b"TOP".to_vec())).unwrap();
    assert!(apply(&game, "update_1.rpf/x64/data", Op::Rename("x64/other".into())).is_err());
    apply(&game, "update_1.rpf/x64/new", Op::CreateDir).unwrap();
    assert!(apply(&game, "update_1.rpf/x64/new", Op::Rename("x64/data".into())).is_err());
    fs::remove_dir_all(&game).unwrap();
}

#[test]
fn folders_of_a_nested_archive_can_be_renamed_and_deleted() {
    let game = game("nested");
    let inner = "update_1.rpf/x64/inner.rpf";
    assert!(apply(&game, &format!("{inner}/a"), Op::Rename("x64/inner.rpf/c".into())).is_err(), "c is there");
    apply(&game, &format!("{inner}/a"), Op::Rename("x64/inner.rpf/z".into())).unwrap();
    assert_eq!(read(&game, &format!("{inner}/z/b/two.ymt")).as_deref(), Some(&b"2"[..]));
    assert!(!is_dir(&game, &format!("{inner}/a")));
    apply(&game, &format!("{inner}/z"), Op::Remove).unwrap();
    assert!(!is_dir(&game, &format!("{inner}/z")));
    assert_eq!(read(&game, &format!("{inner}/c/three.ymt")).as_deref(), Some(&b"3"[..]));
    let empty = apply(&game, &format!("{inner}/empty"), Op::CreateDir).unwrap_err();
    assert!(empty.to_string().contains("cannot hold an empty folder"), "{empty}");
    fs::remove_dir_all(&game).unwrap();
}
