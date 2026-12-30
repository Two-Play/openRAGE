//! Defragmenting: writing an archive in the overlay folder anew without the space its edits left behind.
//!
//! Editing appends and never cleans up, so an archive that is changed often grows, up to the limit of its
//! format. The archive written anew is compared with the old one entry by entry before it takes its place
//! ([`rage_rpf::Compactor`]). The old one goes into the journal, so this is undone like every other change;
//! its disk space is only free once that entry is gone.
//!
//! Only archives in the overlay folder: the game's own files have no such space, unless the user chose to
//! change them in place, and those stay as they are.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use rage_crypto::GtaVKeys;
use rage_rpf::Compactor;

use crate::journal::{Journal, is_bookkeeping};

/// What became of an archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Defragmented {
    /// Its path relative to the overlay folder.
    pub rel: String,
    pub old_len: u64,
    /// Its length now: the old one if there was nothing to save, and nothing was written then.
    pub new_len: u64,
}

impl Defragmented {
    pub fn saved(&self) -> u64 {
        self.old_len - self.new_len
    }
}

/// The archive at `vpath` in the overlay folder, if it is there: the file and its path relative to that folder.
pub fn overlay_archive(game_dir: &Path, vpath: &str) -> Option<(PathBuf, String)> {
    let vpath = vpath.replace('\\', "/");
    let folder = rage_mods::overlay::folder_name(game_dir);
    let vpath = match vpath.get(..folder.len()) {
        Some(head) if head.eq_ignore_ascii_case(folder) => vpath[folder.len()..].trim_start_matches('/'),
        _ => vpath.trim_matches('/'),
    };
    if !crate::install::is_archive_name(vpath) || is_bookkeeping(vpath) {
        return None;
    }
    rage_rpf::vfs::safe_relative_path(vpath)?;
    let mods = rage_mods::mods_dir(game_dir)?;
    // RDR2: also by its own path in the folder, for archives that stand for none of the game's.
    let path = rage_mods::overlay::overlay_path(game_dir, vpath)
        .filter(|p| p.is_file())
        .or_else(|| rage_rpf::vfs::find_case_insensitive(&mods, vpath).filter(|p| p.is_file()))?;
    let rel = path.strip_prefix(&mods).ok()?.to_string_lossy().replace('\\', "/");
    Some((path, rel))
}

/// Defragments the archive at `vpath` in the overlay folder, recorded for undo (under `group`, e.g. a package).
/// An archive that would not get smaller is left alone.
pub fn defragment(
    game_dir: &Path,
    keys: Option<Arc<GtaVKeys>>,
    vpath: &str,
    group: Option<&str>,
) -> Result<Defragmented> {
    let folder = rage_mods::overlay::folder_name(game_dir);
    let Some((path, rel)) = overlay_archive(game_dir, vpath) else {
        bail!("{vpath} is not an archive in the {folder} folder; the game's own archives are left as they are");
    };
    let gta4_key = rage_rpf::gta4::default_key();
    let plan = Compactor::open(&path, keys, gta4_key.as_deref()).with_context(|| format!("reading {rel}"))?;
    let (old_len, new_len) = (plan.old_len(), plan.new_len());
    if new_len >= old_len {
        return Ok(Defragmented { rel, old_len, new_len: old_len });
    }
    let mods = rage_mods::mods_dir(game_dir).with_context(|| format!("no {folder} folder"))?;
    let written = Written::beside(&path);
    plan.write(&written.0).with_context(|| format!("writing {rel} anew"))?;
    let description = format!("Defragmented {rel}");
    Journal::new(&mods).grouped(group).swap_file(&rel, &written.0, &description)?;
    Ok(Defragmented { rel, old_len, new_len })
}

/// The file the archive is written to; removed again unless it took the archive's place.
struct Written(PathBuf);

impl Written {
    fn beside(path: &Path) -> Self {
        let mut name = path.file_name().unwrap_or_default().to_owned();
        name.push(format!(".{}.openrage-tmp", std::process::id()));
        Self(path.with_file_name(name))
    }
}

impl Drop for Written {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
