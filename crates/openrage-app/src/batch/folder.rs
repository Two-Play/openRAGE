//! Extracting a folder of the game folder itself, not of an archive: its files are copied, with the mods folder
//! applied where asked for. Archives in it stay files, as archives in a folder of an archive do.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result};
use rage_rpf::vfs;

use super::{NodeProgress, Source, files};
use crate::extract::ExtractSummary;

/// What a folder holds, by the path below it.
#[derive(Default)]
pub(super) struct Contents {
    /// By the path in lower case, as the game compares names: the path as it is written, and the file (`None`: a
    /// folder).
    items: BTreeMap<String, (String, Option<PathBuf>)>,
    /// What is left out, and why.
    left_out: Vec<String>,
}

/// What the folder `dir` at `vpath` holds. Of the folders `written` that are extracted into, those in there are left
/// out.
pub(super) fn contents(source: &Source, vpath: &str, dir: &Path, written: &[&Path]) -> Contents {
    let mut found = Contents::default();
    let real = |path: &Path| fs::canonicalize(path).ok();
    let own = real(dir);
    let written: Vec<PathBuf> = written.iter().filter_map(|w| real(w)).filter(|w| Some(w) != own.as_ref()).collect();
    found.add(dir, "", &written);
    // (Red Dead Redemption 2's lml/replace mirrors the insides of archives, not the game folder.)
    if source.overlay
        && !rage_mods::overlay::is_rdr2(&source.game_dir)
        && let Some(mods) = rage_mods::mods_dir(&source.game_dir)
        && let Some(changed) = vfs::find_case_insensitive(&mods, vpath).filter(|p| p.is_dir() && p != dir)
    {
        found.add(&changed, "", &written);
    }
    found
}

impl Contents {
    /// Adds what is in `dir`, whose path in the folder is `parent`; a file added later takes the place of an earlier one.
    fn add(&mut self, dir: &Path, parent: &str, written: &[PathBuf]) {
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(e) => return self.left_out.push(format!("{}: {e}", dir.display())),
        };
        for entry in entries.flatten() {
            let (path, name) = (entry.path(), entry.file_name().to_string_lossy().into_owned());
            if name.eq_ignore_ascii_case(rage_mods::overlay::OPENRAGE_FOLDER) {
                continue;
            }
            let rel = if parent.is_empty() { name } else { format!("{parent}/{name}") };
            let known = self.items.get(&rel.to_lowercase());
            let folder = path.is_dir();
            if folder && fs::canonicalize(&path).is_ok_and(|path| written.contains(&path)) {
                continue;
            }
            if folder && fs::symlink_metadata(&path).is_ok_and(|m| m.is_symlink()) {
                // It may lead back to where it is.
                self.left_out.push(format!("{rel}: a link to a folder is not followed"));
                continue;
            }
            // In GTA VI's mods folder, a folder stands for the archive of its name: the archive stays as it is.
            if folder && known.is_some_and(|(_, file)| file.is_some()) {
                self.left_out.push(format!("{rel}: the changes to the files in this archive are not in the copy"));
                continue;
            }
            // The name as the game writes it.
            let shown = known.map_or_else(|| rel.clone(), |(shown, _)| shown.clone());
            self.items.insert(rel.to_lowercase(), (shown.clone(), (!folder).then(|| path.clone())));
            if folder {
                self.add(&path, &shown, written);
            }
        }
    }
}

/// Copies `contents` into the folder `name` below `stage`. Files that cannot be read are listed and left out.
pub(super) fn extract(
    contents: Contents,
    name: &str,
    stage: &Path,
    cancel: &AtomicBool,
    progress: NodeProgress,
) -> Result<ExtractSummary> {
    let safe = |rel: &str| vfs::safe_relative_path(rel).with_context(|| format!("unsafe name {rel}"));
    let target = stage.join(safe(name)?);
    fs::create_dir_all(&target)?;
    let mut done = ExtractSummary { target: target.clone(), failures: contents.left_out, ..Default::default() };
    for (rel, file) in contents.items.into_values() {
        if cancel.load(Ordering::Relaxed) {
            done.cancelled = true;
            break;
        }
        let copied = safe(&rel).map(|rel| target.join(rel)).and_then(|to| match file {
            Some(file) => files::copy(&file, &to).map(Some),
            None => Ok(fs::create_dir_all(to).map(|()| None)?),
        });
        match copied {
            Ok(Some(bytes)) => {
                done.files += 1;
                done.bytes += bytes;
                progress(&done, &rel);
            }
            Ok(None) => {}
            Err(e) => done.failures.push(format!("{rel}: {e:#}")),
        }
    }
    Ok(done)
}
