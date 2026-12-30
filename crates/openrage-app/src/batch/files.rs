//! File-system helpers of a batch extraction: free names, walking the staging folder, moving into place.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

/// `name` with a number before its extension: `a.ytd`, 2 → `a (2).ytd`.
pub fn numbered(name: &str, n: usize) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!("{stem} ({n}).{ext}"),
        _ => format!("{name} ({n})"),
    }
}

/// `name`, or the first numbered form of it that is not in `claimed` yet
/// (compared without case, as Windows does); the result is claimed.
pub fn unique_name(name: &str, claimed: &mut HashSet<String>) -> String {
    let mut free = name.to_owned();
    let mut n = 1;
    while !claimed.insert(free.to_lowercase()) {
        n += 1;
        free = numbered(name, n);
    }
    free
}

/// `path`, or the first numbered form of it that does not exist yet.
pub(super) fn free_path(path: PathBuf) -> PathBuf {
    let Some(name) = path.file_name().and_then(|n| n.to_str()).map(str::to_owned) else { return path };
    let mut free = path.clone();
    let mut n = 1;
    while free.exists() {
        n += 1;
        free = path.with_file_name(numbered(&name, n));
    }
    free
}

/// The names in `dir`, sorted.
pub(super) fn children(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .map(|rd| rd.flatten().filter_map(|e| e.file_name().into_string().ok()).collect())
        .unwrap_or_default();
    names.sort();
    names
}

/// Every file below `dir`, sorted.
pub(super) fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(d) = pending.pop() {
        for name in children(&d) {
            let path = d.join(name);
            if path.is_dir() { pending.push(path) } else { found.push(path) }
        }
    }
    found.sort();
    found
}

/// `path` relative to `base`, with forward slashes.
pub(super) fn relative(base: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(base).unwrap_or(path);
    rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
}

/// Copies the contents of a file: a read-only file of the game must not become one that cannot be converted, moved
/// or replaced here.
pub(super) fn copy(from: &Path, to: &Path) -> Result<u64> {
    let copied = fs::File::open(from).and_then(|mut from| io::copy(&mut from, &mut fs::File::create(to)?));
    copied.with_context(|| format!("copying {}", from.display()))
}

/// Moves `src` to `dest`. A folder is merged into an existing one; a file replaces an existing file.
pub(super) fn move_merge(src: &Path, dest: &Path) -> io::Result<()> {
    if !src.is_dir() {
        return fs::rename(src, dest);
    }
    fs::create_dir_all(dest)?;
    for name in children(src) {
        move_merge(&src.join(&name), &dest.join(&name))?;
    }
    fs::remove_dir(src)
}
