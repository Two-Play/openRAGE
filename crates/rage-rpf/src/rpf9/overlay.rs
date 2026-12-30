//! Loose files shown in place of an archive's own.
//!
//! GTA VI's archives are only read, so changed files are kept beside them: a
//! folder with the archive's name in the mods folder holds them by their paths
//! in the archive (`mods/data.rpf/data/example.#mt`). An archive opened with
//! [`super::Rpf9::with_overlay`] lists and reads those files in place of its
//! own, and those it does not have after its own, so everything that reads
//! archives sees them.
//!
//! Resources are kept in the form of [`super::loose`]; other files as they are.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::loose::{self, Trailer};
use super::{Entry, Kind};

/// Folders nested deeper than this below an archive's folder are not looked at.
const MAX_DEPTH: usize = 32;

/// One loose file.
#[derive(Debug)]
pub(super) struct File {
    pub path: PathBuf,
    /// Its path in the archive: the archive's own spelling for a file it has.
    pub name: String,
    /// The entry it stands for, as the archive has it.
    pub original: Option<Entry>,
    /// `None` for files that are no resources.
    pub trailer: Option<Trailer>,
}

/// The loose files of an archive.
#[derive(Debug, Default)]
pub(super) struct Files {
    pub files: Vec<File>,
    /// The number of a new file's entry, by its path in lower case.
    added: HashMap<String, usize>,
}

impl Files {
    /// The entry of a file the archive does not have.
    pub fn find_added(&self, path: &str) -> Option<usize> {
        self.added.get(&path.to_ascii_lowercase()).copied()
    }
}

/// The files below `dir` with their paths relative to it, in order. A folder
/// that `is_archive` says is an archive in there keeps its files to itself.
fn collect(
    dir: &Path,
    prefix: &str,
    depth: usize,
    is_archive: &dyn Fn(&str) -> bool,
    out: &mut Vec<(String, PathBuf)>,
) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let rel = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
        let path = entry.path();
        if !path.is_dir() {
            out.push((rel, path));
        } else if depth < MAX_DEPTH && !(rel.to_ascii_lowercase().ends_with(".rpf") && is_archive(&rel)) {
            collect(&path, &rel, depth + 1, is_archive, out);
        }
    }
}

/// Puts the loose files of `dir` into an archive's entries. `find` gives the
/// number of the archive's own entry with a path, `name` an entry's path.
pub(super) fn apply(
    dir: &Path,
    entries: &mut Vec<Entry>,
    find: &dyn Fn(&str) -> Option<usize>,
    name: &dyn Fn(&Entry) -> String,
    is_archive: &dyn Fn(usize) -> bool,
) -> Files {
    let mut found = Vec::new();
    collect(dir, "", 0, &|rel| find(rel).is_some_and(is_archive), &mut found);
    found.sort_unstable();
    let mut files = Files::default();
    for (rel, path) in found {
        let Ok(meta) = path.metadata() else { continue };
        let trailer = loose::read_trailer(&path);
        let size = trailer.as_ref().map_or(meta.len(), Trailer::data_len);
        let place = find(&rel);
        // An archive cannot be replaced: its files are read where it is.
        if place.is_some_and(is_archive) {
            continue;
        }
        let kind = Kind::Modded { file: files.files.len() as u32 };
        let original = place.map(|i| entries[i].clone());
        // New ones come last, also in a list that is sorted by offset.
        let offset = original.as_ref().map_or(u64::MAX, |e| e.offset);
        let entry = Entry { offset, stored: size, size, streams: 1, kind, head: [0; 16], head_len: 0 };
        let file_name = original.as_ref().map_or(rel, name);
        match place {
            Some(i) if matches!(entries[i].kind, Kind::Modded { .. }) => continue,
            Some(i) => entries[i] = entry,
            None => {
                if files.find_added(&file_name).is_some() {
                    continue;
                }
                files.added.insert(file_name.to_ascii_lowercase(), entries.len());
                entries.push(entry);
            }
        }
        files.files.push(File { path, name: file_name, original, trailer });
    }
    files
}

/// Where the loose files of an archive are and, once it was read, which there are.
#[derive(Debug)]
pub(super) struct Overlay {
    pub dir: PathBuf,
    pub files: std::sync::OnceLock<Arc<Files>>,
}

impl Overlay {
    pub fn new(dir: PathBuf) -> Self {
        Overlay { dir, files: std::sync::OnceLock::new() }
    }

    pub fn file(&self, entry: &Entry) -> Option<&File> {
        let Kind::Modded { file } = entry.kind else { return None };
        self.files.get()?.files.get(file as usize)
    }

    /// The folder of an archive inside, if there is one.
    pub fn child(&self, name: &str) -> Option<PathBuf> {
        crate::vfs::find_case_insensitive(&self.dir, name).filter(|p| p.is_dir())
    }
}
