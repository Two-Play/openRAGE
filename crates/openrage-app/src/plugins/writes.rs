//! The steps of [`super::apply_writes`]: the writes sorted by archive, then
//! applied to the mods folder.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Result, bail};
use openrage_plugins::ModWrite;
use rage_crypto::GtaVKeys;

use crate::install::{self, Dest, Op};

/// Changes to files inside archives, by archive.
pub(super) type PerArchive = Vec<(String, Vec<(String, Op)>)>;

/// Loose files to write, relative to the mods folder.
pub(super) type Loose<'a> = Vec<(String, &'a [u8])>;

/// What every change of one run is recorded with.
pub(super) struct Run<'a> {
    pub game_dir: &'a Path,
    pub description: &'a str,
    pub group: &'a str,
}

/// Sorts the writes into changes inside archives (grouped by archive, in the
/// order they first appear) and loose files; refuses what plugins may not write.
pub(super) fn sort<'a>(game_dir: &Path, writes: &'a [ModWrite]) -> Result<(PerArchive, Loose<'a>)> {
    let mut per_archive: PerArchive = Vec::new();
    let mut loose: Loose = Vec::new();
    for w in writes {
        match install::split(game_dir, &w.vpath) {
            Some(t) if t.inner.is_empty() => bail!("{} is an archive; plugins change files inside it", w.vpath),
            Some(t) => add_to_archive(&mut per_archive, t.archive, t.inner, Op::Set(w.data.clone())),
            None => loose.push(loose_write(w)?),
        }
    }
    Ok((per_archive, loose))
}

fn add_to_archive(per_archive: &mut PerArchive, archive: String, inner: String, op: Op) {
    match per_archive.iter_mut().find(|(a, _)| a.eq_ignore_ascii_case(&archive)) {
        Some((_, ops)) => ops.push((inner, op)),
        None => per_archive.push((archive, vec![(inner, op)])),
    }
}

/// A loose file's path relative to the mods folder, with its content.
fn loose_write(w: &ModWrite) -> Result<(String, &[u8])> {
    let rel = w.vpath.strip_prefix("mods/").unwrap_or(&w.vpath);
    if rel.split('/').any(|seg| seg.to_ascii_lowercase().ends_with(".rpf")) {
        bail!("{}: no such archive in the game", w.vpath);
    }
    if super::is_executable(rel) {
        let ext = openrage_plugins::manifest::extension(rel);
        bail!("{}: plugins may not write .{ext} files", w.vpath);
    }
    Ok((rel.to_owned(), &w.data))
}

/// Applies the changes inside archives, one line per archive in `done`. Always to the overlay folder, whatever
/// the game's "write into the game files" setting says: the plugin interface promises that a plugin's changes
/// never go into the game's own files.
pub(super) fn to_archives(
    run: &Run,
    keys: Option<Arc<GtaVKeys>>,
    per_archive: &PerArchive,
    done: &mut Vec<String>,
) -> Result<()> {
    let folder = rage_mods::overlay::folder_name(run.game_dir);
    for (archive, ops) in per_archive {
        let group = Some(run.group);
        let keys = keys.clone();
        let applied =
            install::apply_grouped_to(run.game_dir, keys, archive, ops, run.description, group, Dest::Overlay)?;
        let copied = if applied.created { " (copied there first)" } else { "" };
        done.push(format!("{} file(s) in {folder}/{archive}{copied}", ops.len()));
    }
    Ok(())
}

/// Writes the loose files through the journal, one line per file in `done`.
pub(super) fn loose_files(run: &Run, loose: Loose, done: &mut Vec<String>) -> Result<()> {
    if loose.is_empty() {
        return Ok(());
    }
    let mods = install::mods_dir_or_create(run.game_dir)?;
    let journal = crate::journal::Journal::new(&mods).grouped(Some(run.group));
    let folder = rage_mods::overlay::folder_name(run.game_dir);
    for (rel, data) in loose {
        journal.write_file(false, &rel, data, run.description)?;
        done.push(format!("{folder}/{rel}"));
    }
    Ok(())
}
