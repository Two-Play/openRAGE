//! The program starts. On Windows the main thread has 1 MiB of stack unless the program asks for more, and a
//! debug build needs nearly twice that for the definitions of its commands alone (see `build.rs`). These tests
//! need no game and no settings, so they run on every system.

use std::process::{Command, Output};

fn openrage(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_openrage")).args(args).output().expect("the program runs")
}

#[test]
fn the_program_starts_and_names_its_version() {
    let out = openrage(&["--version"]);
    assert!(out.status.success(), "{}: {}", out.status, String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), concat!("openrage ", env!("CARGO_PKG_VERSION")));
}

#[test]
fn the_help_of_the_program_and_of_its_command_groups_is_printed() {
    for args in [&["--help"][..], &["plugin", "--help"], &["oiv", "--help"], &["archive", "--help"]] {
        let out = openrage(args);
        assert!(out.status.success(), "{args:?}: {}: {}", out.status, String::from_utf8_lossy(&out.stderr));
        assert!(String::from_utf8_lossy(&out.stdout).contains("Usage:"), "{args:?}");
    }
}

/// Without a game, and with one named in the environment: the table does not depend on it.
#[test]
fn the_file_types_of_one_game_are_listed() {
    for folder in [None, Some("no such folder")] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_openrage"));
        command.args(["formats", "gta6"]).env_remove("OPENRAGE_GAME_DIR");
        if let Some(folder) = folder {
            command.env("OPENRAGE_GAME_DIR", folder);
        }
        let out = command.output().expect("the program runs");
        assert!(out.status.success(), "{}: {}", out.status, String::from_utf8_lossy(&out.stderr));
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.lines().any(|l| l.contains(".#dr ") && l.contains("Model")), "{text}");
        assert!(text.lines().all(|l| l.starts_with("gta6")), "{text}");
    }
    assert!(!openrage(&["formats", "gta7"]).status.success(), "no such game");
}
