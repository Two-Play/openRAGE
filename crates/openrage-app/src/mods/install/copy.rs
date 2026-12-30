//! Copying whole files: files from outside into a folder of the game or of
//! the overlay folder (a drop), and a game file to the same path in the
//! overlay folder ("Duplicate to mods folder"). Every file is recorded in the
//! journal; the files of one copy are undone as one step.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use rage_rpf::vfs;

use super::{Op, apply_in, check_loose, ensure_in_mods, mods_dir_or_create, mods_dir_path, put_loose_in, split};
use crate::journal::{Journal, refuse_bookkeeping};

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
pub(crate) fn check_target(game_dir: &Path, root: LooseRoot, rel: &str) -> Result<()> {
    vfs::safe_relative_path(rel).with_context(|| format!("{rel}: not a valid path"))?;
    refuse_bookkeeping(rel)?;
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
    if crate::gta6::install::is_gta6(game_dir) {
        if root == LooseRoot::Game {
            bail!("GTA VI: the game folder is never changed; copy the files into the mods folder");
        }
        return copy_gta6(game_dir, dir, files, description);
    }
    let mods = mods_dir_or_create(game_dir)?;
    let journal = Journal::new(&mods);
    let journal = if files.len() > 1 {
        let name = journal.step_name(description);
        journal.one_step(&name)
    } else {
        journal
    };
    // One may be refused, so all are looked at before the first is written. Only what is converted is kept from that:
    // the others, which may be archives of gigabytes, are read one at a time when they are written.
    let look = |f: &LooseFile| {
        let path = join(dir, &f.rel);
        // (lml/replace of Red Dead Redemption 2 does not mirror the game folder.)
        let mirrored = root == LooseRoot::Game || !rage_mods::overlay::is_rdr2(game_dir);
        let seen = if mirrored { path.clone() } else { join(rage_mods::overlay::folder_name(game_dir), &path) };
        Ok((path, crate::reimport::converted(game_dir, None, &seen, &f.source)?.1))
    };
    let contents = files.iter().map(look).collect::<Result<Vec<_>>>()?;
    for (f, (path, converted)) in files.iter().zip(contents) {
        let data = converted.map_or_else(|| crate::reimport::read_disk(&f.source), Ok)?;
        journal.write_file(root == LooseRoot::Game, &path, &data, description)?;
    }
    Ok(files.len())
}

/// Copies files into GTA VI's mods folder, where a folder stands for an archive:
/// each is checked like one put into the archive itself.
fn copy_gta6(game_dir: &Path, dir: &str, files: &[LooseFile], description: &str) -> Result<usize> {
    let mut written = Vec::new();
    for f in files {
        written.push(crate::reimport::read_file(game_dir, None, &join(dir, &f.rel), &f.source)?);
    }
    write_gta6(game_dir, written, description, None)
}

/// Puts files into GTA VI's mods folder by their paths in the game, as one
/// step, or as part of `group`. Returns how many.
pub(crate) fn write_gta6(
    game_dir: &Path,
    files: Vec<(String, Vec<u8>)>,
    description: &str,
    group: Option<&str>,
) -> Result<usize> {
    let count = files.len();
    let journal = Journal::new(&mods_dir_path(game_dir));
    let journal = match group {
        Some(group) => journal.grouped(Some(group)),
        None if count > 1 => {
            let name = journal.step_name(description);
            journal.one_step(&name)
        }
        None => journal,
    };
    let mut archives: Vec<(String, Vec<(String, Op)>)> = Vec::new();
    let mut loose = Vec::new();
    for (path, data) in files {
        match split(game_dir, &path) {
            Some(t) => match archives.iter_mut().find(|(a, _)| a.eq_ignore_ascii_case(&t.archive)) {
                Some((_, ops)) => ops.push((t.inner, Op::Set(data))),
                None => archives.push((t.archive, vec![(t.inner, Op::Set(data))])),
            },
            None if path.split('/').any(|s| s.to_ascii_lowercase().ends_with(".rpf")) => {
                bail!("{path}: the game has no such archive")
            }
            None => loose.push((path, data)),
        }
    }
    // Everything is checked before the first file is written.
    for (archive, ops) in &archives {
        crate::gta6::install::check(game_dir, archive, ops)?;
    }
    for (path, _) in &loose {
        check_loose(game_dir, path)?;
    }
    let write = || -> Result<()> {
        for (archive, ops) in &archives {
            apply_in(game_dir, None, archive, ops, description, &journal)?;
        }
        for (path, data) in &loose {
            put_loose_in(game_dir, path, data, description, &journal)?;
        }
        Ok(())
    };
    write().context("not every file could be written; Undo takes back those that were")?;
    Ok(count)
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
    crate::gta6::install::refuse_archive(game_dir, rel)?;
    let mods = mods_dir_or_create(game_dir)?;
    let (path, _, created) = ensure_in_mods(game_dir, &mods, rel, &Journal::new(&mods))?;
    Ok((path, created))
}
