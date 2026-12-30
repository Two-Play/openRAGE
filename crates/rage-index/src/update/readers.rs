//! Reading GTA V, GTA IV and RDR2 archives into batches.

use std::collections::HashSet;
use std::sync::Arc;

use rage_crypto::GtaVKeys;
use rage_rpf::{EntryKind, Gta4Archive, Gta4EntryKind, Rpf7, Rpf8, rpf8, vfs};

use super::{Batch, DiskArchive, Record, Span, push_new_folders, split_path};
use crate::EntryTag;
use crate::content::{content_for, is_indexable, is_metadata_gta5, metadata_gta5, without_numbers};

/// The text of an archive member that is indexed with it; its words go to
/// the dictionary. `Err` if it cannot be read.
fn member_text<D: AsRef<[u8]>, E>(
    kind: EntryTag,
    name: &str,
    dictionary: &mut HashSet<String>,
    read: impl FnOnce() -> Result<D, E>,
) -> Result<Option<String>, E> {
    if kind != EntryTag::File || !is_indexable(name) {
        return Ok(None);
    }
    let data = read()?;
    Ok(content_for(name, data.as_ref()).map(|(text, words)| {
        dictionary.extend(words);
        text
    }))
}

/// The text of a member of a GTA V archive: like [`member_text`], and of metadata its XML without the numbers.
fn rpf7_text<D: AsRef<[u8]>, E>(
    kind: EntryTag,
    name: &str,
    dictionary: &mut HashSet<String>,
    read: impl FnOnce() -> Result<D, E>,
) -> Result<Option<String>, E> {
    if !is_metadata_gta5(name) {
        return member_text(kind, name, dictionary, read);
    }
    let data = read()?;
    Ok(metadata_gta5(data.as_ref()).map(|(text, words)| {
        dictionary.extend(words);
        without_numbers(&text)
    }))
}

/// Where a GTA IV entry's stored bytes lie in its archive (these are not nested).
fn gta4_span(entry: &rage_rpf::Gta4Entry) -> Span {
    match entry.kind {
        Gta4EntryKind::Dir { .. } => None,
        Gta4EntryKind::File { offset, stored, .. } | Gta4EntryKind::Resource { offset, stored, .. } => {
            Some((offset, stored))
        }
    }
}

fn gta4_kind(e: &rage_rpf::Gta4Entry) -> EntryTag {
    if e.is_dir() {
        EntryTag::Dir
    } else if e.resource_type().is_some() {
        EntryTag::Resource
    } else {
        EntryTag::File
    }
}

/// Reads one GTA IV archive (`.img`, RPF2/RPF3) into a batch, with the key
/// registered by the application.
fn read_gta4_archive(archive: &DiskArchive, mut batch: Batch) -> Batch {
    let a = match Gta4Archive::open_default(&archive.path) {
        Ok(a) => a,
        Err(_) => {
            batch.errors += 1;
            return batch;
        }
    };
    vfs::walk_gta4(&a, Gta4Archive::ROOT, &archive.rel, &mut |id, path| {
        let e = a.entry(id);
        let kind = gta4_kind(e);
        let body = member_text(kind, &e.name, &mut batch.dictionary, || a.read(id)).unwrap_or_else(|_| {
            batch.errors += 1;
            None
        });
        batch.records.push(Record {
            vpath: path.to_owned(),
            name: e.name.clone(),
            kind,
            size: e.size(),
            span: gta4_span(e),
            body,
            hash: None,
        });
    });
    batch
}

/// Reads an RDR2 archive (RPF8) and the archives nested in it, with the keys
/// and file names the application registered (`rpf8::set_defaults`). Without
/// keys its entry table cannot be read: one read error.
fn read_rdr2_archive(archive: &DiskArchive, mut batch: Batch) -> Batch {
    match Rpf8::open_default(&archive.path) {
        Ok(rpf) => walk_rdr2(&rpf, &archive.rel, 0, &mut batch),
        Err(_) => batch.errors += 1,
    }
    batch
}

fn walk_rdr2(rpf: &Rpf8, prefix: &str, depth: u8, batch: &mut Batch) {
    let Some(entries) = rpf.entries() else {
        batch.errors += 1;
        return;
    };
    // RPF8 has no folders of its own: they come from the entries' paths.
    let mut dirs: HashSet<String> = HashSet::new();
    for (i, e) in entries.iter().enumerate() {
        let name = rpf.entry_name(i);
        let (vpath, parts, base) = split_path(prefix, &name);
        push_new_folders(batch, &mut dirs, prefix, parts);
        if e.ext_id == 0 {
            push_rdr2_archive(rpf, e, (vpath, base), depth, batch);
            continue;
        }
        push_rdr2_file(rpf, e, (vpath, base), batch);
    }
}

/// A nested archive and, below it, its entries. `path` is its virtual path and its name.
fn push_rdr2_archive(rpf: &Rpf8, e: &rpf8::Entry, path: (String, String), depth: u8, batch: &mut Batch) {
    let (vpath, base) = path;
    batch.records.push(Record {
        vpath: vpath.clone(),
        name: base,
        kind: EntryTag::Archive,
        size: e.size(),
        span: Some(rpf.file_span(e)),
        body: None,
        hash: None,
    });
    match rpf.open_child(e) {
        Ok(child) if depth < rage_rpf::MAX_NESTING => walk_rdr2(&child, &vpath, depth + 1, batch),
        _ => batch.errors += 1,
    }
}

/// A file, with its text if it is indexed. `path` is its virtual path and its name.
fn push_rdr2_file(rpf: &Rpf8, e: &rpf8::Entry, path: (String, String), batch: &mut Batch) {
    let (vpath, base) = path;
    let kind = if e.is_resource { EntryTag::Resource } else { EntryTag::File };
    let body = member_text(kind, &base, &mut batch.dictionary, || rpf.read(e)).unwrap_or_else(|_| {
        batch.errors += 1;
        None
    });
    batch.records.push(Record {
        vpath,
        name: base,
        kind,
        size: e.size(),
        span: Some(rpf.file_span(e)),
        body,
        hash: None,
    });
}

fn rpf7_kind(e: &rage_rpf::Entry) -> EntryTag {
    match e.kind {
        EntryKind::Directory { .. } => EntryTag::Dir,
        EntryKind::Binary { .. } if e.is_archive() => EntryTag::Archive,
        EntryKind::Binary { .. } => EntryTag::File,
        EntryKind::Resource { .. } => EntryTag::Resource,
    }
}

/// Reads an archive that is not a GTA VI one into a batch.
pub(super) fn read_other_archive(archive: &DiskArchive, keys: Option<Arc<GtaVKeys>>) -> Batch {
    let mut batch = archive.batch();
    if archive.gta4 {
        return read_gta4_archive(archive, batch);
    }
    if archive.rdr2 {
        return read_rdr2_archive(archive, batch);
    }
    let rpf = match Rpf7::open(&archive.path, keys) {
        Ok(r) => r,
        Err(_) => {
            batch.errors += 1;
            return batch;
        }
    };
    let errors = std::cell::Cell::new(0usize);
    vfs::walk(
        &rpf,
        Rpf7::ROOT,
        &archive.rel,
        true,
        &mut |a, id, path| {
            let e = a.entry(id);
            let kind = rpf7_kind(e);
            let body = rpf7_text(kind, &e.name, &mut batch.dictionary, || a.read(id)).unwrap_or_else(|_| {
                errors.set(errors.get() + 1);
                None
            });
            batch.records.push(Record {
                vpath: path.to_owned(),
                name: e.name.clone(),
                kind,
                size: e.size(),
                span: a.file_span(id),
                body,
                hash: None,
            });
        },
        &mut |_| errors.set(errors.get() + 1),
    );
    batch.errors += errors.get();
    batch
}
