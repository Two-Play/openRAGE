//! GTA VI, whose test archives only this crate can make; the other games are in `tests/transfer.rs`.

use std::fs;

use super::*;
use crate::gta6::install::tests::archive;

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn game(name: &str) -> Folder {
    let dir = std::env::temp_dir().join(format!("openrage-transfer-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("data.rpf"), archive(&[b"the first text", b"PSIN\x01\x02\x03\x04"])).unwrap();
    Folder(dir)
}

fn place(game_dir: &Path, dir: &str, into: PasteInto) -> Place {
    Place { game_dir: game_dir.to_owned(), keys: None, dir: dir.to_owned(), into }
}

const TEXT: &str = "data.rpf/txt/000000000100.txt";

#[test]
fn files_of_gta6_are_copied_out_and_its_archive_is_never_written() {
    let game = game("gta6");
    let dir = &game.0;
    let before = fs::read(dir.join("data.rpf")).unwrap();
    let clip = |vpath: &str| Clip::Game {
        source: Source { game_dir: dir.clone(), keys: None, overlay: true },
        vpaths: vec![vpath.to_owned()],
    };
    let mods = place(dir, "texts", PasteInto::Folder(LooseRoot::Overlay));
    assert_eq!(paste(&clip(TEXT), &mods, false, false, "Pasted").unwrap().files, 1);
    assert_eq!(fs::read(dir.join("mods/texts/000000000100.txt")).unwrap(), b"the first text");
    // A whole folder of the archive.
    let folder = place(dir, "all", PasteInto::Folder(LooseRoot::Overlay));
    paste(&clip("data.rpf/txt"), &folder, false, false, "Pasted").unwrap();
    assert!(dir.join("mods/all/txt/000000000100.txt").is_file());

    let cut = paste(&clip(TEXT), &place(dir, "x", PasteInto::Folder(LooseRoot::Overlay)), true, false, "Moved");
    assert!(cut.unwrap_err().to_string().contains("the game's own files cannot be taken out"));
    let here = paste(&clip(TEXT), &place(dir, "x", PasteInto::Folder(LooseRoot::Game)), false, false, "Pasted");
    assert!(here.unwrap_err().to_string().contains("the game folder is never changed"));
    let inside = place(dir, "data.rpf/psin", PasteInto::Archive(Dest::Game { keep_original: true }));
    assert!(paste(&clip(TEXT), &inside, false, false, "Pasted").is_err());

    crate::install::undo_last(dir).unwrap().unwrap();
    crate::install::undo_last(dir).unwrap().unwrap();
    assert!(!dir.join("mods/texts/000000000100.txt").exists());
    assert_eq!(fs::read(dir.join("data.rpf")).unwrap(), before);
}
