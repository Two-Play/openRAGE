//! GTA VI's archives are only read: every way to write them is refused before anything is copied.

mod common;

use common::Scratch;
use openrage_app::install::{self, Dest, Op};

fn game() -> Scratch {
    let game = Scratch::new("gta6-read-only");
    let mut archive = vec![0u8; 64];
    archive[..4].copy_from_slice(b"9FPR");
    archive[4..8].copy_from_slice(&64u32.to_le_bytes());
    game.write("common.rpf", &archive);
    game
}

#[test]
fn changes_to_archives_are_refused_and_create_nothing() {
    let game = game();
    let dir = game.path();
    let ops = [("a.txt".to_owned(), Op::Set(b"x".to_vec()))];
    let in_game = Dest::Game { keep_original: true };
    let errors = [
        install::apply(dir, None, "common.rpf", &ops, "test").map(|_| ()),
        install::apply_to(dir, None, "COMMON.rpf", &ops, "test", in_game).map(|_| ()),
        install::apply_at(dir, None, "common.rpf/a.txt", Op::Remove, "test").map(|_| ()),
        install::duplicate_to_overlay(dir, "common.rpf").map(|_| ()),
        install::create_archive(dir, "new.rpf", "test", None).map(|_| ()),
    ];
    for error in errors {
        let message = error.unwrap_err().to_string();
        assert!(message.contains("GTA VI"), "{message}");
    }
    assert_eq!(std::fs::read_dir(dir).unwrap().count(), 1, "nothing was created");
}
