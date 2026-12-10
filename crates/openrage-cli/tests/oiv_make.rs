//! `openrage oiv export|pack` and `openrage dlc new --oiv`: packages that install again.
#![cfg(unix)]

mod common;

use common::{Sandbox, path_str, write};

#[test]
fn the_changes_of_the_mods_folder_become_a_package() {
    let s = Sandbox::with_game();
    write(&s.path("new.txt"), b"new file\n");
    s.run(&["put", &path_str(&s.path("new.txt")), "common.rpf/data/new.txt"]).success();
    s.run(&["rm", "common.rpf/data/config.xml"]).success();

    let listed = s.run(&["oiv", "export", "-o", "x.oiv", "--list"]).success();
    assert!(listed.stdout.contains("added") && listed.stdout.contains("common.rpf/data/new.txt"), "{}", listed.stdout);
    assert!(listed.stdout.contains("removed") && listed.stdout.contains("common.rpf/data/config.xml"));
    assert!(!s.path("x.oiv").exists());

    let err = s.run(&["oiv", "export", "-o", "x.oiv"]).failure();
    assert!(err.stderr.contains("the package needs an author"), "{}", err.stderr);
    let out = s.run(&["oiv", "export", "-o", "x.oiv", "--author", "Me", "--name", "My edits"]).success();
    assert!(out.stdout.contains("Written to x.oiv (2 changes, "), "{}", out.stdout);

    // The package describes the same changes when it is checked against the game.
    let info = s.run(&["oiv", "info", &path_str(&s.path("x.oiv"))]).success();
    assert!(info.stdout.starts_with("My edits 1.0 by Me"), "{}", info.stdout);
    assert!(info.stdout.contains("data\\new.txt") || info.stdout.contains("data/new.txt"), "{}", info.stdout);

    let err = s.run(&["oiv", "export", "-o", "y.oiv", "--author", "Me", "--only", "update/"]).failure();
    assert!(err.stderr.contains("no changes in the mods folder under the paths given"), "{}", err.stderr);
}

#[test]
fn a_folder_and_a_dlc_pack_become_packages_without_a_game() {
    let s = Sandbox::new();
    write(&s.path("mymod/update/update.rpf/common/data/x.meta"), b"<x/>");
    write(&s.path("about.txt"), b"Line one\nLine two\n");
    let out = s
        .run_without_game(&[
            "oiv",
            "pack",
            &path_str(&s.path("mymod")),
            "--author",
            "Me",
            "--description-file",
            "about.txt",
        ])
        .success();
    assert!(
        out.stdout.starts_with(&format!("Written to {} (1 files, ", path_str(&s.path("mymod.oiv")))),
        "{}",
        out.stdout
    );

    let out = s
        .run_without_game(&["dlc", "new", "mycars", "--oiv", &path_str(&s.path("mycars.oiv")), "--author", "Me"])
        .success();
    assert!(s.path("mycars.oiv").is_file());
    assert_eq!(out.lines()[1], "Installing the package puts the pack into the game and adds it to dlclist.xml.");
    let err = s.run_without_game(&["dlc", "new", "x", "--oiv", "x.oiv", "--out", "o"]).failure();
    assert!(err.stderr.contains("cannot be used with"), "{}", err.stderr);
}
