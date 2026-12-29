//! New folders and renames directly on disk, in the game folder or its overlay folder, recorded for undo.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use rage_mods::overlay::folder_name;
use rage_rpf::vfs;

use crate::journal::Journal;
use crate::mods::install::mods_dir_or_create;

/// Where a path is for the journal: in the game folder itself (`true`) or its overlay folder, and the path there.
fn place(game_dir: &Path, path: &Path) -> Result<(bool, String)> {
    let mods = rage_mods::mods_dir(game_dir);
    let (in_game, rel) = match mods.as_deref().and_then(|m| path.strip_prefix(m).ok()) {
        Some(rel) => (false, rel),
        None => (true, path.strip_prefix(game_dir).with_context(|| format!("{} is outside the game", path.display()))?),
    };
    Ok((in_game, rel.to_string_lossy().replace('\\', "/")))
}

/// Whether `rel` in the game folder is the overlay folder or one it is in. The journal is in there, so changes
/// of this folder itself cannot be recorded in it.
fn holds_overlay(game_dir: &Path, rel: &str) -> bool {
    let overlay = folder_name(game_dir).to_ascii_lowercase();
    let rel = rel.to_ascii_lowercase();
    overlay == rel || overlay.strip_prefix(&rel).is_some_and(|rest| rest.starts_with('/'))
}

/// Creates the folder `rel` (which may have several levels) in the folder `dir` of the game.
pub fn create_folder(game_dir: &Path, dir: &Path, rel: &str, description: &str) -> Result<()> {
    let (in_game, path) = place(game_dir, &dir.join(rel))?;
    if in_game && holds_overlay(game_dir, &path) {
        if vfs::find_case_insensitive(game_dir, &path).is_some() {
            bail!("{rel} is there already");
        }
        return fs::create_dir_all(dir.join(rel)).with_context(|| format!("creating {rel}"));
    }
    let journal = Journal::new(&mods_dir_or_create(game_dir)?);
    journal.create_folder(in_game, &path, description).map(|_| ())
}

/// Renames the file or folder at `path` within its folder; never replaces another one (only the case of the name
/// may change).
pub fn rename(game_dir: &Path, path: &Path, name: &str, description: &str) -> Result<()> {
    let to = path.parent().with_context(|| format!("{} cannot be renamed", path.display()))?.join(name);
    let (in_game, from) = if rage_mods::mods_dir(game_dir).as_deref() == Some(path) {
        (true, folder_name(game_dir).to_owned())
    } else {
        place(game_dir, path)?
    };
    if in_game && holds_overlay(game_dir, &from) {
        let same = path.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(name));
        if !same && path.parent().is_some_and(|dir| vfs::find_case_insensitive(dir, name).is_some()) {
            bail!("{name} is there already");
        }
        return fs::rename(path, &to).with_context(|| format!("renaming to {name}"));
    }
    let (_, target) = place(game_dir, &to)?;
    let journal = Journal::new(&mods_dir_or_create(game_dir)?);
    journal.move_path((in_game, &from), (in_game, &target), description)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("openrage-disk-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("x64")).unwrap();
        fs::write(dir.join("GTA5.exe"), b"").unwrap();
        fs::write(dir.join("x64/a.txt"), b"a").unwrap();
        dir
    }

    #[test]
    fn new_folders_and_renames_in_the_game_and_in_mods_can_be_undone() {
        let game = game("undo");
        create_folder(&game, &game.join("x64"), "b/c", "New").unwrap();
        rename(&game, &game.join("x64/a.txt"), "z.txt", "Rename").unwrap();
        create_folder(&game, &game.join("mods"), "d", "New in mods").unwrap();
        rename(&game, &game.join("mods/d"), "e", "Rename in mods").unwrap();
        assert!(game.join("x64/b/c").is_dir() && game.join("x64/z.txt").is_file() && game.join("mods/e").is_dir());
        assert!(rename(&game, &game.join("x64/z.txt"), "B", "Over").is_err());
        let journal = Journal::new(&game.join("mods"));
        for _ in 0..4 {
            journal.undo_last().unwrap();
        }
        assert!(game.join("x64/a.txt").is_file());
        assert!(!game.join("x64/b").exists() && !game.join("mods/d").exists() && !game.join("mods/e").exists());
        fs::remove_dir_all(&game).unwrap();
    }

    #[test]
    fn the_overlay_folder_itself_is_renamed_without_the_journal_in_it() {
        let game = game("overlay");
        create_folder(&game, &game, "Mods", "New").unwrap();
        assert!(create_folder(&game, &game, "mods", "New").is_err());
        assert!(rename(&game, &game.join("Mods"), "X64", "Over").is_err());
        rename(&game, &game.join("Mods"), "mods.off", "Off").unwrap();
        assert!(game.join("mods.off").is_dir() && !game.join("mods").exists());
        fs::remove_dir_all(&game).unwrap();
    }
}
