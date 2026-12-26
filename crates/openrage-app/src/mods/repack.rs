//! Rewriting an archive with edits, OpenIV style.
//!
//! Unchanged entries are copied byte for byte while writing (streamed, one
//! entry at a time); nested archives are rebuilt (in memory) only if an edit
//! reaches inside them.

use std::collections::BTreeMap;
use std::io::Write;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use rage_rpf::vfs;
use rage_rpf::{ArchiveWriter, EntryId, Rpf7};

#[derive(Debug, Clone)]
pub enum Edit {
    /// Put this file content at the path (replacing or adding). RSC7 files become resources.
    Set(Vec<u8>),
    Remove,
}

/// Edits by archive path (lower case), with paths relative to that archive.
type Edits = BTreeMap<String, BTreeMap<String, Edit>>;

fn writer_for(rpf: &Arc<Rpf7>, edits: &BTreeMap<String, Edit>) -> Result<ArchiveWriter> {
    let (nested, local) = group_edits(rpf, edits);
    let mut w = ArchiveWriter::new();
    copy_entries(rpf, &nested, &mut w)?;
    for (path, edit) in &local {
        apply_edit(&mut w, path, edit)?;
    }
    Ok(w)
}

/// Splits the edits into those that reach into a nested archive, grouped by
/// that archive, and those of this archive's own entries.
fn group_edits(rpf: &Rpf7, edits: &BTreeMap<String, Edit>) -> (Edits, BTreeMap<String, Edit>) {
    let mut nested: Edits = BTreeMap::new();
    let mut local: BTreeMap<String, Edit> = BTreeMap::new();
    for (path, edit) in edits {
        let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        match nested_archive(rpf, &segs) {
            Some((n, child)) => {
                nested
                    .entry(rpf.path_of(child).to_ascii_lowercase())
                    .or_default()
                    .insert(segs[n..].join("/"), edit.clone());
            }
            None => {
                local.insert(segs.join("/"), edit.clone());
            }
        }
    }
    (nested, local)
}

/// The first archive on the way to the last segment of `segs`, with the
/// number of segments up to and including it.
fn nested_archive(rpf: &Rpf7, segs: &[&str]) -> Option<(usize, EntryId)> {
    let mut dir = Rpf7::ROOT;
    for (i, seg) in segs.iter().enumerate().take(segs.len().saturating_sub(1)) {
        let child = rpf.find_child(dir, seg)?;
        if rpf.entry(child).is_archive() {
            return Some((i + 1, child));
        }
        dir = child;
    }
    None
}

/// Adds every file of `rpf` to `w`: copied unchanged, or rebuilt when edits
/// reach into it. Stops at the first archive that cannot be rebuilt.
fn copy_entries(rpf: &Arc<Rpf7>, nested: &Edits, w: &mut ArchiveWriter) -> Result<()> {
    let mut failure = None;
    vfs::walk(
        rpf,
        Rpf7::ROOT,
        "",
        false,
        &mut |a, id, path| {
            if failure.is_some() {
                return;
            }
            if a.entry(id).is_dir() {
                // Also empty ones: removing the last file of a folder keeps the folder.
                w.add_dir(path);
                return;
            }
            match nested.get(&path.to_ascii_lowercase()) {
                Some(inner) => {
                    if let Err(e) = rebuild_into(w, a, id, path, inner) {
                        failure = Some(e.context(format!("rebuilding {path}")));
                    }
                }
                None => w.add_copy(path, Arc::clone(rpf), id),
            }
        },
        &mut |_| {},
    );
    failure.map_or(Ok(()), Err)
}

/// Adds the nested archive `id` of `a` to `w`, rebuilt with `edits`.
fn rebuild_into(
    w: &mut ArchiveWriter,
    a: &Rpf7,
    id: EntryId,
    path: &str,
    edits: &BTreeMap<String, Edit>,
) -> Result<()> {
    let child = a.open_child(id)?;
    let bytes = repack(&Arc::new(child), edits)?;
    w.add_file(path, bytes)?;
    Ok(())
}

/// Applies one edit of this archive's own entries.
fn apply_edit(w: &mut ArchiveWriter, path: &str, edit: &Edit) -> Result<()> {
    match edit {
        Edit::Remove => {
            if w.remove(path) == 0 {
                bail!("{path}: no such entry to remove");
            }
        }
        Edit::Set(data) if data.starts_with(b"RSC7") => w.add_resource_file(path, data.clone())?,
        Edit::Set(data) => w.add_file(path, data.clone())?,
    }
    Ok(())
}

/// Rebuilds `rpf` with `edits` applied, in memory. Paths are relative to the
/// archive and may reach into nested archives (`levels/gta5/vehicles.rpf/adder.ytd`).
pub fn repack(rpf: &Arc<Rpf7>, edits: &BTreeMap<String, Edit>) -> Result<Vec<u8>> {
    Ok(writer_for(rpf, edits)?.build()?)
}

/// Like [`repack`], but streams the result to `out`. Returns the bytes written.
pub fn repack_into<W: Write>(rpf: &Arc<Rpf7>, edits: &BTreeMap<String, Edit>, out: &mut W) -> Result<u64> {
    writer_for(rpf, edits)?.write_to(out).context("writing archive")
}
