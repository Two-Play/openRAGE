//! Defragmenting archives in the overlay folder, and undoing it.

mod common;

use std::path::Path;

use common::{Scratch, write_img};
use openrage_app::defragment::{defragment, overlay_archive};
use openrage_app::install::{self, Op};
use openrage_app::journal::Journal;
use rage_rpf::ArchiveWriter;

/// Bytes that do not compress.
fn noise(n: u32, seed: u32) -> Vec<u8> {
    let mut x = seed.wrapping_mul(2_654_435_761) | 1;
    let step = |_| {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        (x >> 11) as u8
    };
    (0..n).map(step).collect()
}

/// A made-up GTA V folder with one archive, changed three times in the mods folder.
fn edited_game(name: &str) -> Scratch {
    let game = Scratch::new(name);
    let mut w = ArchiveWriter::new();
    w.add_file("a.dat", noise(30_000, 1)).unwrap();
    w.add_file("dir/b.dat", noise(900, 2)).unwrap();
    game.write("x64a.rpf", &w.build().unwrap());
    game.write("GTA5.exe", b"");
    for size in [20_000, 10_000, 500] {
        set(game.path(), "x64a.rpf", "a.dat", noise(size, size));
    }
    game
}

fn set(game: &Path, archive: &str, inner: &str, data: Vec<u8>) {
    install::apply(game, None, archive, &[(inner.to_owned(), Op::Set(data))], "changed").unwrap();
}

fn read(game: &Path, vpath: &str) -> Vec<u8> {
    use rage_rpf::vfs::Node;
    match rage_mods::resolve(game, vpath, None).unwrap().0 {
        Node::ArchiveFile(rpf, id) => rpf.read(id).unwrap(),
        Node::Gta4File(a, id) => a.read(id).unwrap(),
        _ => panic!("{vpath} is not in an archive"),
    }
}

/// Everything beside the archive and OpenRAGE's own folder, which should be nothing.
fn leftovers(folder: &Path, archive: &str) -> Vec<String> {
    let names = std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap());
    names.filter(|n| n != archive && n != ".openrage").collect()
}

#[test]
fn an_archive_gets_smaller_and_every_step_can_be_undone() {
    let game = edited_game("defragment");
    let path = game.join("mods/x64a.rpf");
    let before = std::fs::read(&path).unwrap();
    let done = defragment(game.path(), None, "X64A.rpf", None).unwrap();
    assert_eq!((done.rel.as_str(), done.old_len), ("x64a.rpf", before.len() as u64));
    assert_eq!(done.new_len, std::fs::metadata(&path).unwrap().len());
    assert!(done.saved() > 50_000, "{done:?}");
    assert_eq!(read(game.path(), "x64a.rpf/a.dat"), noise(500, 500));
    assert_eq!(read(game.path(), "x64a.rpf/dir/b.dat"), noise(900, 2));
    assert!(leftovers(&game.join("mods"), "x64a.rpf").is_empty());
    // Edited after, the kept old archive stays as it is.
    set(game.path(), "x64a.rpf", "a.dat", noise(700, 700));
    install::undo_last(game.path()).unwrap();
    let undone = install::undo_last(game.path()).unwrap().unwrap();
    assert_eq!(undone.description, "Defragmented x64a.rpf");
    assert_eq!(std::fs::read(&path).unwrap(), before);
    install::undo_last(game.path()).unwrap();
    assert_eq!(read(game.path(), "x64a.rpf/a.dat"), noise(10_000, 10_000));
}

#[test]
fn an_archive_with_nothing_to_save_is_left_alone() {
    let game = edited_game("defragment-twice");
    defragment(game.path(), None, "mods/x64a.rpf", None).unwrap();
    let changes = Journal::new(&game.join("mods")).entries().unwrap().len();
    assert_eq!(defragment(game.path(), None, "x64a.rpf", None).unwrap().saved(), 0);
    assert_eq!(Journal::new(&game.join("mods")).entries().unwrap().len(), changes);
}

#[test]
fn only_archives_in_the_overlay_folder_are_written() {
    let game = edited_game("defragment-others");
    game.write("x64b.rpf", &ArchiveWriter::new().build().unwrap());
    for vpath in ["x64b.rpf", "x64a.rpf/a.dat", "../x64a.rpf", "", "mods", ".openrage/x.rpf"] {
        assert!(overlay_archive(game.path(), vpath).is_none(), "{vpath}");
        assert!(defragment(game.path(), None, vpath, None).is_err(), "{vpath}");
    }
    assert!(!game.join("mods/x64b.rpf").exists(), "nothing is copied for it");
}

#[cfg(unix)]
#[test]
fn a_link_to_another_file_is_left_as_it_is() {
    let game = edited_game("defragment-link");
    let elsewhere = game.join("elsewhere.rpf");
    std::fs::rename(game.join("mods/x64a.rpf"), &elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, game.join("mods/x64a.rpf")).unwrap();
    let before = std::fs::read(&elsewhere).unwrap();
    let error = format!("{:#}", defragment(game.path(), None, "x64a.rpf", None).unwrap_err());
    assert!(error.contains("is a link to another file"), "{error}");
    assert_eq!(std::fs::read(&elsewhere).unwrap(), before);
    assert!(leftovers(&game.join("mods"), "x64a.rpf").is_empty());
}

#[test]
fn a_gta_iv_image_archive_gets_smaller() {
    let game = Scratch::new("defragment-img");
    game.write("GTAIV.exe", b"");
    write_img(&game, "pc/a.img", &[("one.dat", &noise(9000, 1)), ("two.dat", &noise(100, 2))]);
    set(game.path(), "pc/a.img", "one.dat", noise(50, 3));
    let done = defragment(game.path(), None, "pc/a.img", None).unwrap();
    // Five blocks of the replaced file and the one of the file `write_img` starts with.
    assert_eq!((done.rel.as_str(), done.saved()), ("pc/a.img", 6 * 2048));
    assert_eq!(read(game.path(), "pc/a.img/one.dat"), noise(50, 3));
    assert_eq!(read(game.path(), "pc/a.img/two.dat"), noise(100, 2));
}

#[test]
fn a_large_file_is_put_back_without_a_copy() {
    let s = Scratch::new("swap-large");
    let path = s.write("mods/a.rpf", b"start");
    // Mostly a hole: takes no space on disk.
    std::fs::OpenOptions::new().write(true).open(&path).unwrap().set_len(65 << 20).unwrap();
    let written = s.write("mods/new", b"small");
    let journal = Journal::new(&s.join("mods"));
    journal.swap_file("a.rpf", &written, "swapped").unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"small");
    journal.undo_last().unwrap().unwrap();
    assert_eq!(std::fs::metadata(&path).unwrap().len(), 65 << 20);
    assert!(leftovers(&s.join("mods"), "a.rpf").is_empty());
    assert!(journal.entries().unwrap().is_empty());
}
