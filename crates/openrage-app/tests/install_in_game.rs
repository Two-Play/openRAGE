//! Changing a game archive in place on request (`apply_to` with `WriteTarget::Game`), for a game whose
//! changes otherwise go into the mods folder.

mod common;

use common::Scratch;
use openrage_app::install::{Op, WriteTarget, apply_to, originals, undo_last};
use rage_rpf::ArchiveWriter;
use rage_rpf::vfs::Node;

fn archive() -> Vec<u8> {
    let mut nested = ArchiveWriter::new();
    nested.add_file("inner.txt", b"inner".to_vec()).unwrap();
    let mut w = ArchiveWriter::new();
    w.add_file("data/a.txt", b"original".to_vec()).unwrap();
    w.add_file("dlc.rpf", nested.build().unwrap()).unwrap();
    w.build().unwrap()
}

fn read(game: &Scratch, vpath: &str) -> Option<Vec<u8>> {
    match rage_mods::resolve(game.path(), vpath, None).ok()?.0 {
        Node::ArchiveFile(rpf, id) => rpf.read(id).ok(),
        _ => None,
    }
}

fn set(path: &str, data: &[u8]) -> (String, Op) {
    (path.to_owned(), Op::Set(data.to_vec()))
}

#[test]
fn a_game_archive_is_changed_in_place_and_undone() {
    let game = Scratch::new("in-game-rpf7");
    let config = Scratch::new("in-game-rpf7-config");
    // SAFETY: the only test in this binary; nothing else reads the environment concurrently.
    unsafe { std::env::set_var("XDG_CONFIG_HOME", config.path()) };
    game.write("GTA5.exe", b"");
    let before = archive();
    game.write("common.rpf", &before);
    game.write("x64a.rpf", &before);

    let ops = [set("data/a.txt", b"changed"), set("data/new.txt", b"new"), set("dlc.rpf/inner.txt", b"deep")];
    let applied = apply_to(game.path(), None, "common.rpf", &ops, "drop", WriteTarget::Game).unwrap();
    assert_eq!(applied.path, game.join("common.rpf"));
    assert!(!applied.created);
    assert!(!game.join("mods/common.rpf").exists(), "no copy in the mods folder");
    assert_eq!(read(&game, "common.rpf/data/a.txt").as_deref(), Some(b"changed".as_slice()));
    assert_eq!(read(&game, "common.rpf/data/new.txt").as_deref(), Some(b"new".as_slice()));
    assert_eq!(read(&game, "common.rpf/dlc.rpf/inner.txt").as_deref(), Some(b"deep".as_slice()));
    assert_eq!(originals(game.path()).unwrap(), ["common.rpf"], "the original was kept");
    assert_eq!(std::fs::read(game.join("mods/.openrage/originals/common.rpf")).unwrap(), before);

    assert!(undo_last(game.path()).unwrap().is_some());
    assert_eq!(read(&game, "common.rpf/data/a.txt").as_deref(), Some(b"original".as_slice()));
    assert_eq!(read(&game, "common.rpf/data/new.txt"), None);
    assert_eq!(read(&game, "common.rpf/dlc.rpf/inner.txt").as_deref(), Some(b"inner".as_slice()));

    // With the copies turned off the archive is still changed and undone, but nothing is kept.
    std::fs::create_dir_all(config.join("openrage")).unwrap();
    std::fs::write(config.join("openrage/settings.conf"), "keep_originals=false\n").unwrap();
    apply_to(game.path(), None, "x64a.rpf", &[set("data/a.txt", b"other")], "drop", WriteTarget::Game).unwrap();
    assert_eq!(read(&game, "x64a.rpf/data/a.txt").as_deref(), Some(b"other".as_slice()));
    assert_eq!(originals(game.path()).unwrap(), ["common.rpf"], "no copy of x64a.rpf");
    assert!(undo_last(game.path()).unwrap().is_some());
    assert_eq!(std::fs::read(game.join("x64a.rpf")).unwrap(), before, "undo brought the archive back");

    // A copy of the archive in the mods folder is what the game loads: the change is refused.
    game.write("mods/x64a.rpf", &before);
    let refused = apply_to(game.path(), None, "x64a.rpf", &[set("data/a.txt", b"x")], "drop", WriteTarget::Game);
    let Err(e) = refused else { panic!("the change was not refused") };
    assert!(e.to_string().contains("mods/x64a.rpf replaces this file"), "{e}");
}
