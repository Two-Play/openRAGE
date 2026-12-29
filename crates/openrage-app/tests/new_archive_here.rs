//! New empty archives inside the archives and folders of a game.

use std::fs;
use std::path::PathBuf;

use openrage_app::install::{self, Op};
use openrage_app::journal::Journal;
use openrage_app::new_archive::{create_in_folder, empty_inside};
use rage_rpf::rpf8_editor::{Rpf8Editor, empty_archive};
use rage_rpf::vfs::Node;

fn game(name: &str, exe: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("openrage-new-here-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("x64")).unwrap();
    fs::write(dir.join(exe), b"").unwrap();
    dir
}

fn read(game: &std::path::Path, vpath: &str) -> Option<Vec<u8>> {
    match rage_mods::resolve(game, vpath, None).ok()?.0 {
        Node::Rpf8File(rpf, i) => rpf.read(&rpf.entries()?[i]).ok(),
        Node::ArchiveFile(archive, i) => archive.read(i).ok(),
        _ => None,
    }
}

/// Creates `archive`, puts a file into it, reads that back, and undoes both.
fn round_trip(game: &std::path::Path, archive: &str, overlay: &str) {
    let bytes = empty_inside(game, archive, None).unwrap();
    install::apply_at(game, None, archive, Op::Set(bytes), "New archive").unwrap();
    assert!(empty_inside(game, archive, None).is_err(), "it is there now");
    let file = format!("{archive}/a/b.txt");
    install::apply_at(game, None, &file, Op::Set(b"text".to_vec()), "Import").unwrap();
    assert_eq!(read(game, &file).as_deref(), Some(&b"text"[..]));
    let journal = Journal::new(&game.join(overlay));
    journal.undo_last().unwrap();
    assert_eq!(read(game, &file), None);
    assert!(rage_mods::resolve(game, archive, None).is_ok());
    journal.undo_last().unwrap();
    assert!(rage_mods::resolve(game, archive, None).is_err());
}

#[test]
fn an_empty_archive_in_an_archive_of_gta5_takes_files() {
    let game = game("gta5", "GTA5.exe");
    let mut w = rage_rpf::ArchiveWriter::new();
    w.add_file("data/x.txt", b"x".to_vec()).unwrap();
    fs::write(game.join("common.rpf"), w.build().unwrap()).unwrap();
    round_trip(&game, "common.rpf/data/new.rpf", "mods");
    fs::remove_dir_all(&game).unwrap();
}

#[test]
fn an_empty_archive_in_an_archive_of_rdr2_takes_files() {
    let game = game("rdr2", "RDR2.exe");
    let inner = game.join("inner.tmp");
    fs::write(&inner, empty_archive()).unwrap();
    let mut ed = Rpf8Editor::open(&inner, None, None).unwrap();
    ed.set("x64/i.ymt", b"i".to_vec()).unwrap();
    ed.commit(&mut |_| Ok(())).unwrap();
    let nested = fs::read(&inner).unwrap();
    fs::remove_file(&inner).unwrap();
    fs::write(game.join("update_1.rpf"), empty_archive()).unwrap();
    let mut ed = Rpf8Editor::open(&game.join("update_1.rpf"), None, None).unwrap();
    ed.set("x64/data/a.ymt", b"a".to_vec()).unwrap();
    ed.set("x64/inner.rpf", nested).unwrap();
    ed.commit(&mut |_| Ok(())).unwrap();
    // Beside the game's files in lml/replace, and in a nested archive copied there.
    round_trip(&game, "update_1.rpf/x64/data/new.rpf", "lml/replace");
    round_trip(&game, "update_1.rpf/x64/inner.rpf/x64/new.rpf", "lml/replace");
    assert!(create_in_folder(&game, &game.join("x64"), "new.rpf", "New").is_err());
    fs::remove_dir_all(&game).unwrap();
}

#[test]
fn gta4_gets_an_image_archive_that_takes_files() {
    let game = game("gta4", "GTAIV.exe");
    let made = create_in_folder(&game, &game.join("x64"), "new.img", "New").unwrap();
    assert_eq!(made.mods_path(), Some("x64/new.img"));
    assert!(create_in_folder(&game, &game.join("update/x64"), "new.img", "New").is_err(), "it is there now");
    install::apply_at(&game, None, "x64/new.img/a.txt", Op::Set(b"a".to_vec()), "Import").unwrap();
    match rage_mods::resolve(&game, "x64/new.img/a.txt", None).unwrap().0 {
        Node::Gta4File(archive, i) => assert_eq!(archive.read(i).unwrap(), b"a"),
        _ => panic!("no file of an image archive"),
    }
    let inside = empty_inside(&game, "x64/new.img/b.img", None).unwrap_err().to_string();
    assert!(inside.contains("no archives inside archives"), "{inside}");
    let journal = Journal::new(&game.join("update"));
    while journal.undo_last().unwrap().is_some() {}
    assert!(!made.path.exists());
    fs::remove_dir_all(&game).unwrap();
}

#[test]
fn other_games_and_names_that_are_taken_are_refused() {
    for exe in ["GTAIV.exe", "game_scarlett_master.exe"] {
        let game = game("other", exe);
        assert!(empty_inside(&game, "a.rpf/new.rpf", None).is_err(), "{exe}");
        assert!(create_in_folder(&game, &game.join("x64"), "new.rpf", "New").is_err(), "{exe}");
        assert!(!game.join("x64/new.rpf").exists());
        fs::remove_dir_all(&game).unwrap();
    }
    let gta5 = game("img", "GTA5.exe");
    assert!(empty_inside(&gta5, "a.rpf/new.img", None).is_err());
    fs::remove_dir_all(&gta5).unwrap();
    let game = game("taken", "GTA5.exe");
    fs::write(game.join("x64/there.rpf"), b"x").unwrap();
    assert!(create_in_folder(&game, &game.join("x64"), "There.rpf", "New").is_err());
    let made = create_in_folder(&game, &game.join("x64"), "new.rpf", "New").unwrap();
    assert_eq!(made.mods_path(), Some("x64/new.rpf"));
    assert!(game.join("mods/x64/new.rpf").is_file());
    fs::remove_dir_all(&game).unwrap();
}
