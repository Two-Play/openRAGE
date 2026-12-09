//! Moving files and folders on disk to the system's trash ("Move to trash" in the file list).
//!
//! Nothing here deletes permanently: when the system has no trash, moving fails and says why.

use std::path::{Path, PathBuf};

/// Where a file on disk is, seen from the open game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// The game's own files (outside the mods folder).
    Game,
    /// The mods folder (`mods`, GTA IV's `update`, RDR2's `lml/replace`).
    Mods,
    /// Somewhere else.
    Other,
}

/// Where `path` is. Only the path's text counts: symlinks are not followed.
pub fn classify(path: &Path, game_dir: Option<&Path>, mods_dir: Option<&Path>) -> Place {
    if mods_dir.is_some_and(|m| path.starts_with(m)) {
        Place::Mods
    } else if game_dir.is_some_and(|g| path.starts_with(g)) {
        Place::Game
    } else {
        Place::Other
    }
}

/// Whether any of `paths` is one of the game's own files (the dialog warns more strongly then).
pub fn touches_game(paths: &[PathBuf], game_dir: Option<&Path>, mods_dir: Option<&Path>) -> bool {
    paths.iter().any(|p| classify(p, game_dir, mods_dir) == Place::Game)
}

/// The system's trash, or a stand-in in tests.
pub trait Bin: Send + Sync {
    /// Moves `path` (a symlink itself, not what it points to) to the trash.
    fn put(&self, path: &Path) -> Result<(), String>;
}

/// The trash of the desktop (freedesktop.org trash, the Windows Recycle Bin, the macOS Trash).
pub struct SystemTrash;

impl Bin for SystemTrash {
    fn put(&self, path: &Path) -> Result<(), String> {
        // The crate resolves the parent folder only; the item itself is moved as it is.
        trash::delete(path).map_err(|e| e.to_string())
    }
}

/// What moving to the trash did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub moved: usize,
    /// Paths that stayed where they were, with the reason.
    pub failed: Vec<(PathBuf, String)>,
}

/// Moves each of `paths` to `bin`, one by one, so one failure does not keep the others.
pub fn move_all(bin: &dyn Bin, paths: &[PathBuf]) -> Outcome {
    let mut outcome = Outcome::default();
    for path in paths {
        let result = match path.symlink_metadata() {
            Ok(_) => bin.put(path),
            Err(e) => Err(e.to_string()),
        };
        match result {
            Ok(()) => outcome.moved += 1,
            Err(e) => outcome.failed.push((path.clone(), e)),
        }
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn the_mods_folder_inside_the_game_folder_counts_as_mods() {
        let game = Path::new("/games/gta");
        let mods = Path::new("/games/gta/mods");
        let place = |p: &str| classify(Path::new(p), Some(game), Some(mods));
        assert_eq!(place("/games/gta/mods/x64/a.rpf"), Place::Mods);
        assert_eq!(place("/games/gta/mods"), Place::Mods);
        assert_eq!(place("/games/gta/x64/a.rpf"), Place::Game);
        assert_eq!(place("/games/gta/modsx/a.rpf"), Place::Game, "only whole folder names count");
        assert_eq!(place("/elsewhere/a.rpf"), Place::Other);
        assert_eq!(classify(Path::new("/games/gta/a"), Some(game), None), Place::Game);
        assert_eq!(classify(Path::new("/games/gta/a"), None, None), Place::Other);
    }

    #[test]
    fn only_game_files_outside_the_mods_folder_ask_for_the_strong_warning() {
        let game = Some(Path::new("/g"));
        let mods = Some(Path::new("/g/mods"));
        let mods_only = [PathBuf::from("/g/mods/a"), PathBuf::from("/other/b")];
        assert!(!touches_game(&mods_only, game, mods));
        assert!(touches_game(&[PathBuf::from("/g/mods/a"), PathBuf::from("/g/b")], game, mods));
    }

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

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("openrage-trash-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn every_path_is_tried_and_failures_are_reported_with_their_reason() {
        let dir = scratch("each");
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
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_is_handed_on_itself_even_when_its_target_is_gone() {
        let dir = scratch("link");
        std::os::unix::fs::symlink(dir.join("nowhere"), dir.join("link")).unwrap();
        let bin = FakeBin::default();
        let outcome = move_all(&bin, &[dir.join("link")]);
        assert_eq!(outcome.moved, 1);
        assert_eq!(*bin.0.lock().unwrap(), [dir.join("link")]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
