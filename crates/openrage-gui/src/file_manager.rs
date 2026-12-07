//! Opening a folder in the system's file manager, or a file with its program.

use std::path::Path;
use std::process::Command;

/// The program that shows a folder: Explorer, Finder, or whatever the desktop has set up.
const PROGRAM: &str = if cfg!(target_os = "windows") {
    "explorer"
} else if cfg!(target_os = "macos") {
    "open"
} else {
    "xdg-open"
};

/// The command that shows `dir` in the file manager.
pub(crate) fn command(dir: &Path) -> Command {
    let mut command = Command::new(PROGRAM);
    command.arg(dir);
    command
}

/// Shows `dir` in the file manager; the error names the folder.
pub(crate) fn open(dir: &Path) -> Result<(), String> {
    if !dir.is_dir() {
        return Err(format!("{} is not a folder", dir.display()));
    }
    command(dir).spawn().map(|_| ()).map_err(|e| format!("Cannot open {}: {e}", dir.display()))
}

/// Opens `file` with the program the system has for it; the error names the file.
pub(crate) fn open_file(file: &Path) -> Result<(), String> {
    if !file.is_file() {
        return Err(format!("{} does not exist", file.display()));
    }
    command(file).spawn().map(|_| ()).map_err(|e| format!("Cannot open {}: {e}", file.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_is_the_only_argument() {
        let c = command(Path::new("/games/GTA V"));
        assert_eq!(c.get_program(), PROGRAM);
        assert_eq!(c.get_args().collect::<Vec<_>>(), ["/games/GTA V"]);
    }

    #[test]
    fn something_that_is_not_a_folder_is_not_opened() {
        let missing = Path::new(env!("CARGO_MANIFEST_DIR")).join("no-such-folder-here");
        assert_eq!(open(&missing), Err(format!("{} is not a folder", missing.display())));
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        assert!(open(&file).is_err());
    }

    #[test]
    fn a_missing_file_is_not_opened() {
        let missing = Path::new(env!("CARGO_MANIFEST_DIR")).join("no-such.log");
        assert_eq!(open_file(&missing), Err(format!("{} does not exist", missing.display())));
        assert!(open_file(Path::new(env!("CARGO_MANIFEST_DIR"))).is_err());
    }
}
