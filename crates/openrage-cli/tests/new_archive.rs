//! `openrage archive new|pack`: new archives inside and outside the game folder.
#![cfg(unix)]

mod common;

use common::{Sandbox, path_str, write};

#[test]
fn a_new_archive_outside_the_game_needs_no_game_and_is_not_replaced_unasked() {
    let s = Sandbox::new();
    let file = s.path("out/new.rpf");
    let out = s.run_without_game(&["archive", "new", &path_str(&file)]).success();
    assert!(out.lines()[0].starts_with(&format!("Written to {} (empty, ", path_str(&file))), "{}", out.stdout);
    assert_eq!(out.lines().len(), 1);
    let err = s.run_without_game(&["archive", "new", &path_str(&file)]).failure();
    assert!(err.stderr.contains("already exists"), "{}", err.stderr);
    s.run_without_game(&["archive", "new", "--force", &path_str(&file)]).success();
}

#[test]
fn in_the_game_folder_it_goes_into_the_mods_folder_and_can_be_undone() {
    let s = Sandbox::with_game();
    let asked = s.game.join("update/x64/dlcpacks/mine/dlc.rpf");
    let out = s.run(&["archive", "new", &path_str(&asked)]).success();
    let written = s.game.join("mods/update/x64/dlcpacks/mine/dlc.rpf");
    assert!(written.is_file() && !asked.exists());
    assert_eq!(
        out.lines()[1],
        "It is in the mods folder as update/x64/dlcpacks/mine/dlc.rpf. Undo with `openrage undo`."
    );
    let history = s.run(&["history"]).success();
    assert!(history.stdout.contains("Created archive dlc.rpf"), "{}", history.stdout);
    s.run(&["undo"]).success();
    assert!(!written.exists());
}

#[test]
fn a_folder_is_packed_next_to_itself_and_can_be_listed() {
    let s = Sandbox::with_game();
    write(&s.path("mypack/content.xml"), b"<x/>");
    write(&s.path("mypack/data/a.meta"), b"meta");
    std::fs::create_dir_all(s.path("mypack/empty")).unwrap();
    let out = s.run(&["archive", "pack", &path_str(&s.path("mypack"))]).success();
    let file = s.path("mypack.rpf");
    assert!(
        out.lines()[0].starts_with(&format!("Written to {} (2 files, 2 folders, ", path_str(&file))),
        "{}",
        out.stdout
    );

    // Put into the game's mods folder, it can be browsed like any archive.
    let into_game = s.game.join("mods/mypack.rpf");
    s.run(&["archive", "pack", &path_str(&s.path("mypack")), "-o", &path_str(&into_game)]).success();
    let listing = s.run(&["ls", "mods/mypack.rpf", "-r"]).success();
    for name in ["content.xml", "data/a.meta", "empty"] {
        assert!(listing.stdout.contains(name), "{name} missing in {}", listing.stdout);
    }
}

#[test]
fn a_folder_named_like_an_archive_needs_an_explicit_name() {
    let s = Sandbox::new();
    write(&s.path("x.rpf/a.txt"), b"a");
    let err = s.run_without_game(&["archive", "pack", &path_str(&s.path("x.rpf"))]).failure();
    assert!(err.stderr.contains("already ends in .rpf; give the archive's name with --out"), "{}", err.stderr);
}
