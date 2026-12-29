//! What copied items consist of: the files and folders below them, wherever they are, and reading them in the
//! form Extract saves them.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use rage_crypto::GtaVKeys;
use rage_mods::overlay::{self, OPENRAGE_FOLDER};
use rage_rpf::rpf8::Rpf8;
use rage_rpf::vfs::{self, Node};
use rage_rpf::{EntryId, Gta4Archive, Gta4EntryId, RawEntry, Rpf7, Rpf9, RpfError};

use crate::batch::Source;
use crate::install::is_archive_name;

/// Where the content of a file is.
#[derive(Clone)]
pub(super) enum Content {
    Disk(PathBuf),
    Rpf7(Arc<Rpf7>, EntryId),
    Rpf8(Arc<Rpf8>, usize),
    Rpf9(Arc<Rpf9>, usize),
    Gta4(Arc<Gta4Archive>, Gta4EntryId),
}

impl Content {
    /// The file as Extract saves it: a resource with the header that says how to read it.
    pub(super) fn read(&self) -> Result<Vec<u8>> {
        Ok(match self {
            Self::Disk(path) => fs::read(path).with_context(|| format!("reading {}", path.display()))?,
            Self::Rpf7(rpf, id) => rpf.read(*id)?,
            Self::Rpf8(rpf, i) => {
                let entry = &rpf.entries().context("the archive's entry table is not readable")?[*i];
                if entry.is_resource { rpf.resource_file(entry)? } else { rpf.read(entry)? }
            }
            Self::Rpf9(rpf, i) => crate::rpf9::file(rpf, *i)?,
            Self::Gta4(a, id) => a.read(*id)?,
        })
    }

    /// A script of GTA V as it is stored: scripts are encrypted by their name, and can only be moved like that.
    pub(super) fn stored_script(&self) -> Option<Result<RawEntry>> {
        let Self::Rpf7(rpf, id) = self else { return None };
        let is_script = rpf.entry(*id).name.to_ascii_lowercase().ends_with(".ysc");
        is_script.then(|| Ok(rpf.read_raw_entry(*id)?))
    }

    /// The file as an archive of GTA V, its table read; `None` if it is something else.
    pub(super) fn gta5_archive(&self, keys: Option<Arc<GtaVKeys>>) -> Option<Result<Rpf7, RpfError>> {
        match self {
            Self::Rpf7(rpf, id) => rpf.entry(*id).is_archive().then(|| rpf.open_child(*id)),
            Self::Disk(path) => is_archive_name(&path.to_string_lossy()).then(|| Rpf7::open(path, keys)),
            _ => None,
        }
    }

    /// Whether only the hash of the file's name is known.
    pub(super) fn is_unnamed(&self) -> bool {
        match self {
            Self::Rpf8(rpf, i) => rpf.entry_name(*i).to_ascii_lowercase().starts_with("hash/"),
            _ => false,
        }
    }
}

/// A file or folder of the copy.
#[derive(Clone)]
pub(super) struct Piece {
    /// Its path from the folder the copied item is in, `/`-separated (`folder/sub/a.txt`).
    pub(super) rel: String,
    pub(super) size: u64,
    /// `None` for a folder.
    pub(super) content: Option<Content>,
}

/// The pieces by their paths in lower case.
#[derive(Default, Clone)]
pub(super) struct Pieces(pub(super) BTreeMap<String, Piece>);

impl Pieces {
    fn add(&mut self, rel: String, size: u64, content: Option<Content>) {
        self.0.insert(rel.to_ascii_lowercase(), Piece { rel, size, content });
    }

    /// Takes the pieces of `other`, which stand in front of the own ones.
    fn cover_with(&mut self, other: Pieces) {
        self.0.extend(other.0);
    }

    pub(super) fn files(&self) -> impl Iterator<Item = (&Piece, &Content)> {
        self.0.values().filter_map(|p| Some((p, p.content.as_ref()?)))
    }

    /// Every folder in lower case, also those that only the paths of files name.
    pub(super) fn folders(&self) -> BTreeSet<String> {
        let mut out: BTreeSet<String> =
            self.0.iter().filter(|(_, p)| p.content.is_none()).map(|(k, _)| k.clone()).collect();
        for key in self.0.keys() {
            out.extend(key.match_indices('/').map(|(at, _)| key[..at].to_owned()));
        }
        out
    }

    /// The folders with nothing in them.
    pub(super) fn empty_folders(&self) -> impl Iterator<Item = &Piece> {
        self.0.iter().filter(|(key, p)| p.content.is_none() && !self.has_below(key)).map(|(_, p)| p)
    }

    fn has_below(&self, key: &str) -> bool {
        let prefix = format!("{key}/");
        self.0.range(prefix.clone()..).next().is_some_and(|(k, _)| k.starts_with(&prefix))
    }
}

/// `path` split into its folder and its last part.
pub(super) fn split_name(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

/// The item at `vpath` of a game with everything below it; `None` if there is nothing.
/// Nested archives are files.
pub(super) fn of_game(source: &Source, vpath: &str) -> Result<Option<Pieces>> {
    let vpath = vpath.trim_matches('/');
    let (parent, name) = split_name(vpath);
    let mut out = Pieces::default();
    match source.resolve(parent) {
        Ok(node) => below_node(node, name, &mut out)?,
        Err(e) if is_missing(&e) => return Ok(None),
        Err(e) => return Err(e),
    }
    if let Some(path) = in_overlay(source, vpath) {
        out.cover_with(of_disk(&path));
    }
    Ok((!out.0.is_empty()).then_some(out))
}

fn is_missing(e: &anyhow::Error) -> bool {
    e.chain().any(|e| matches!(e.downcast_ref(), Some(rage_rpf::RpfError::NotFound(_))))
}

/// The item of the overlay folder shown for `vpath`. GTA VI's archives show theirs themselves.
fn in_overlay(source: &Source, vpath: &str) -> Option<PathBuf> {
    if !source.overlay || overlay::gta6_split(&source.game_dir, vpath).is_some() {
        return None;
    }
    let path = overlay::overlay_path(&source.game_dir, vpath)?;
    path.symlink_metadata().is_ok().then_some(path)
}

/// A file or folder on disk with everything below it.
pub(super) fn of_disk(path: &Path) -> Pieces {
    let mut out = Pieces::default();
    if let Some(name) = path.file_name() {
        walk_disk(path, name.to_string_lossy().into_owned(), &mut out);
    }
    out
}

/// Adds what is at `path`; links to folders are not followed.
fn walk_disk(path: &Path, rel: String, out: &mut Pieces) {
    if split_name(&rel).1.eq_ignore_ascii_case(OPENRAGE_FOLDER) {
        return;
    }
    let Ok(meta) = fs::symlink_metadata(path) else { return };
    if !meta.is_dir() {
        if let Ok(meta) = fs::metadata(path).map(|m| m.is_file().then_some(m))
            && let Some(meta) = meta
        {
            out.add(rel, meta.len(), Some(Content::Disk(path.to_owned())));
        }
        return;
    }
    for entry in fs::read_dir(path).into_iter().flatten().flatten() {
        walk_disk(&entry.path(), format!("{rel}/{}", entry.file_name().to_string_lossy()), out);
    }
    out.add(rel, 0, None);
}

/// Adds the item `name` of the folder `node`.
fn below_node(node: Node, name: &str, out: &mut Pieces) -> Result<()> {
    match node {
        Node::Dir(dir) => {
            if let Some(path) = vfs::match_case_insensitive(&dir, name) {
                out.cover_with(of_disk(&path));
            }
        }
        Node::ArchiveDir(rpf, dir) => {
            if let Some(id) = rpf.find_child(dir, name) {
                walk_rpf7(&rpf, id, rpf.entry(id).name.clone(), out);
            }
        }
        Node::Gta4Dir(a, dir) => {
            if let Some(id) = a.find_child(dir, name) {
                walk_gta4(&a, id, a.entry(id).name.clone(), out);
            }
        }
        Node::Rpf8Dir(rpf, dir) => {
            let entries = rpf.entries().context("the archive's entry table is not readable")?;
            for (i, entry) in entries.iter().enumerate() {
                if let Some(rel) = below(&rpf.entry_name(i), &dir, name) {
                    out.add(rel, entry.size(), Some(Content::Rpf8(Arc::clone(&rpf), i)));
                }
            }
        }
        Node::Rpf9Dir(rpf, dir) => {
            for (i, entry) in rpf.entries()?.iter().enumerate() {
                if let Some(rel) = below(&rpf.entry_name(entry), &dir, name) {
                    out.add(rel, entry.size, Some(Content::Rpf9(Arc::clone(&rpf), i)));
                }
            }
        }
        _ => bail!("{name}: its folder is a file"),
    }
    Ok(())
}

/// The path from the folder `dir` of the entry `path`, if it is the item `name` in there or below it.
fn below(path: &str, dir: &str, name: &str) -> Option<String> {
    let starts = |text: &str, start: &str| text.get(..start.len()).is_some_and(|s| s.eq_ignore_ascii_case(start));
    let rest =
        if dir.is_empty() { path } else { path.get(dir.len()..).filter(|_| starts(path, dir))?.strip_prefix('/')? };
    let after = rest.get(name.len()..).filter(|_| starts(rest, name))?;
    (after.is_empty() || after.starts_with('/')).then(|| rest.to_owned())
}

fn walk_rpf7(rpf: &Arc<Rpf7>, id: EntryId, rel: String, out: &mut Pieces) {
    let entry = rpf.entry(id);
    if !entry.is_dir() {
        return out.add(rel, entry.size(), Some(Content::Rpf7(Arc::clone(rpf), id)));
    }
    for child in rpf.children(id) {
        walk_rpf7(rpf, child, format!("{rel}/{}", rpf.entry(child).name), out);
    }
    out.add(rel, 0, None);
}

fn walk_gta4(a: &Arc<Gta4Archive>, id: Gta4EntryId, rel: String, out: &mut Pieces) {
    let entry = a.entry(id);
    if !entry.is_dir() {
        return out.add(rel, entry.size(), Some(Content::Gta4(Arc::clone(a), id)));
    }
    for child in a.children(id) {
        walk_gta4(a, child, format!("{rel}/{}", a.entry(child).name), out);
    }
    out.add(rel, 0, None);
}
