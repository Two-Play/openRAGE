//! Copying whole files: files from outside into a folder of the game or of
//! the overlay folder (a drop), and a game file to the same path in the
//! overlay folder ("Duplicate to mods folder"). Every file is recorded in the
//! journal; the files of one copy are undone as one step.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use rage_rpf::vfs;

use super::{ensure_in_mods, mods_dir_or_create, refuse_rpf9};
use crate::journal::Journal;

/// Which folder a loose copy goes into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LooseRoot {
    /// The game folder itself.
    Game,
    /// The overlay folder (`mods`, GTA IV: `update`, RDR2: `lml/replace`).
    Overlay,
}

/// One file to copy: its path below the target folder and the file it is copied from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LooseFile {
    /// `/`-separated path below the target folder (`a.txt`, `folder/sub/b.txt`).
    pub rel: String,
    pub source: PathBuf,
}

/// Whether a file name is a top-level game archive (which is never replaced).
pub fn is_archive_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".rpf") || lower.ends_with(".img")
}

fn join(dir: &str, rel: &str) -> String {
    let dir = dir.trim_matches('/');
    if dir.is_empty() { rel.trim_matches('/').to_owned() } else { format!("{dir}/{}", rel.trim_matches('/')) }
}

/// Refuses paths OpenRAGE must not write: unsafe ones, its own journal folder,
/// and (in the game folder) the game's archives.
fn check_target(game_dir: &Path, root: LooseRoot, rel: &str) -> Result<()> {
    vfs::safe_relative_path(rel).with_context(|| format!("{rel}: not a valid path"))?;
    if rel.split('/').any(|s| s.eq_ignore_ascii_case(rage_mods::overlay::OPENRAGE_FOLDER)) {
        bail!("{rel}: the {} folder belongs to OpenRAGE", rage_mods::overlay::OPENRAGE_FOLDER);
    }
    let replaces_archive = root == LooseRoot::Game
        && is_archive_name(rel)
        && vfs::find_case_insensitive(game_dir, rel).is_some_and(|p| p.is_file());
    if replaces_archive {
        bail!("{rel} is one of the game's archives; they are never replaced");
    }
    Ok(())
}

/// Copies `files` into the folder `dir` (relative to the game folder, or to
/// the overlay folder) and records each in the journal. Several files are
/// recorded as one step, so one Undo removes them all. Everything is checked
/// before the first file is written. Returns the number of files copied.
pub fn copy_loose(
    game_dir: &Path,
    root: LooseRoot,
    dir: &str,
    files: &[LooseFile],
    description: &str,
) -> Result<usize> {
    if files.is_empty() {
        bail!("nothing to copy");
    }
    for f in files {
        check_target(game_dir, root, &join(dir, &f.rel))?;
        if !f.source.is_file() {
            bail!("{} is not a file", f.source.display());
        }
    }
    let mods = mods_dir_or_create(game_dir)?;
    let journal = Journal::new(&mods);
    let journal = if files.len() > 1 {
        let name = journal.step_name(description);
        journal.one_step(&name)
    } else {
        journal
    };
    for f in files {
        let data = fs::read(&f.source).with_context(|| format!("reading {}", f.source.display()))?;
        journal.write_file(root == LooseRoot::Game, &join(dir, &f.rel), &data, description)?;
    }
    Ok(files.len())
}

/// Copies a game file — a loose file or a whole top-level archive — to the
/// same path in the overlay folder, so the game loads the copy. Returns the
/// copy and whether it was made now (false: the overlay folder has it already).
pub fn duplicate_to_overlay(game_dir: &Path, rel: &str) -> Result<(PathBuf, bool)> {
    if rage_mods::overlay::is_rdr2(game_dir) {
        bail!("{rel}: Red Dead Redemption 2 loads only single files of its archives from lml/replace");
    }
    let rel = rel.trim_matches('/');
    let folder = rage_mods::overlay::folder_name(game_dir);
    if rel.split('/').next().is_some_and(|s| s.eq_ignore_ascii_case(folder)) {
        bail!("{rel} is already in the {folder} folder");
    }
    vfs::safe_relative_path(rel).with_context(|| format!("{rel}: not a valid path"))?;
    refuse_rpf9(game_dir, rel)?;
    let mods = mods_dir_or_create(game_dir)?;
    let (path, _, created) = ensure_in_mods(game_dir, &mods, rel, &Journal::new(&mods))?;
    Ok((path, created))
}
