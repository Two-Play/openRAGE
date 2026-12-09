//! Moving files to the trash: every path is tried, failures keep their reason, and links are
//! handed on themselves. A fake trash stands in for the system's.

mod common;

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use common::Scratch;
use openrage_app::trash::{Bin, move_all};

/// Remembers what it was given; fails for names starting with `bad`.
#[derive(Default)]
struct FakeBin(Mutex<Vec<PathBuf>>);

impl Bin for FakeBin {
    fn put(&self, path: &Path) -> Result<(), String> {
        if path.file_name().is_some_and(|n| n.to_string_lossy().starts_with("bad")) {
            return Err("no trash here".into());
        }
        self.0.lock().unwrap().push(path.to_path_buf());
        Ok(())
    }
}

#[test]
fn every_path_is_tried_and_failures_are_reported_with_their_reason() {
    let s = Scratch::new("trash-each");
    let dir = s.path().to_path_buf();
    for name in ["a", "bad", "c"] {
        std::fs::write(dir.join(name), b"x").unwrap();
    }
    let bin = FakeBin::default();
    let paths: Vec<PathBuf> = ["a", "bad", "gone", "c"].iter().map(|n| dir.join(n)).collect();
    let outcome = move_all(&bin, &paths);
    assert_eq!(outcome.moved, 2);
    assert_eq!(*bin.0.lock().unwrap(), [dir.join("a"), dir.join("c")]);
    assert_eq!(outcome.failed.len(), 2);
    assert_eq!(outcome.failed[0], (dir.join("bad"), "no trash here".to_owned()));
    assert_eq!(outcome.failed[1].0, dir.join("gone"), "a path that is not there is not handed on");
    assert!(dir.join("bad").exists(), "a failure never deletes the file another way");
}

#[cfg(unix)]
#[cfg(unix)]
#[test]
fn a_symlink_is_handed_on_itself_even_when_its_target_is_gone() {
    let s = Scratch::new("trash-link");
    let dir = s.path().to_path_buf();
    std::os::unix::fs::symlink(dir.join("nowhere"), dir.join("link")).unwrap();
    let bin = FakeBin::default();
    let outcome = move_all(&bin, &[dir.join("link")]);
    assert_eq!(outcome.moved, 1);
    assert_eq!(*bin.0.lock().unwrap(), [dir.join("link")]);
}
