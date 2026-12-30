//! A plugin's changes go into the overlay folder even for a game whose own changes are written into its files.

mod common;

use common::{Scratch, write_img};
use openrage_app::install::{WriteTarget, set_write_target, write_target};
use openrage_app::plugins::apply_writes;
use openrage_plugins::ModWrite;
use rage_rpf::ArchiveWriter;
use rage_rpf::vfs::Node;

fn write(vpath: &str, data: &[u8]) -> ModWrite {
    ModWrite { vpath: vpath.into(), data: data.to_vec() }
}

fn read(game: &Scratch, vpath: &str) -> Option<Vec<u8>> {
    match rage_mods::resolve(game.path(), vpath, None).ok()?.0 {
        Node::ArchiveFile(rpf, id) => rpf.read(id).ok(),
        _ => None,
    }
}

#[test]
fn a_plugin_never_changes_the_games_own_files() {
    let config = Scratch::new("plugin-in-game-config");
    // SAFETY: the only test in this binary; nothing else reads the environment concurrently.
    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
    unsafe { std::env::set_var("OPENRAGE_CONFIG_DIR", config.path()) };
    let game = Scratch::new("plugin-in-game");
    game.write("GTA5.exe", b"");
    let mut w = ArchiveWriter::new();
    w.add_file("data/a.txt", b"original".to_vec()).unwrap();
    let before = w.build().unwrap();
    game.write("common.rpf", &before);
    set_write_target(game.path(), WriteTarget::Game).unwrap();
    assert_eq!(write_target(game.path()), WriteTarget::Game);

    let writes = [write("common.rpf/data/a.txt", b"changed"), write("config/notes.txt", b"notes")];
    let done = apply_writes(game.path(), None, &writes, "Plugin run", "Plugin run (now)").unwrap();

    assert_eq!(done, ["1 file(s) in mods/common.rpf (copied there first)", "mods/config/notes.txt"]);
    assert_eq!(std::fs::read(game.join("common.rpf")).unwrap(), before, "the game's archive is untouched");
    assert_eq!(read(&game, "mods/common.rpf/data/a.txt").as_deref(), Some(b"changed".as_slice()));
    assert_eq!(std::fs::read(game.join("mods/config/notes.txt")).unwrap(), b"notes");
    assert!(!game.join("config").exists());

    // GTA IV: the same for an image archive, whose overlay folder is `update`.
    let four = Scratch::new("plugin-in-game-gta4");
    four.write("GTAIV.exe", b"");
    let img = write_img(&four, "pc/a.img", &[("x.txt", b"original")]);
    let before = std::fs::read(&img).unwrap();
    set_write_target(four.path(), WriteTarget::Game).unwrap();
    assert_eq!(write_target(four.path()), WriteTarget::Game);

    let done = apply_writes(four.path(), None, &[write("pc/a.img/x.txt", b"changed")], "Run", "Run (now)").unwrap();

    assert_eq!(done, ["1 file(s) in update/pc/a.img (copied there first)"]);
    assert_eq!(std::fs::read(&img).unwrap(), before, "the game's archive is untouched");
    assert_ne!(std::fs::read(four.join("update/pc/a.img")).unwrap(), before);
}
