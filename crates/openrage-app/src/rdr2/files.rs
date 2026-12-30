//! Finding files in every archive of the game, and archives kept open while
//! one model after the other is read.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::SystemTime;

use rage_mods::ModFile;
use rage_rpf::Rpf8;
use rayon::prelude::*;

use super::{Location, by_preference};

/// A file in one of the game's archives.
pub(crate) struct File {
    pub rpf: Arc<Rpf8>,
    /// Its index in the archive.
    pub entry: usize,
    /// Its virtual path.
    pub path: String,
}

impl File {
    /// A metadata file as XML.
    pub fn xml(&self) -> Option<String> {
        crate::metadata::whole_from_rpf8(&self.rpf, self.entry).ok()
    }

    /// Its bytes.
    pub fn read(&self) -> Option<Vec<u8>> {
        self.rpf.read(self.rpf.entries()?.get(self.entry)?).ok()
    }

    pub fn resource(&self) -> Option<rage_resource::Resource> {
        self.rpf.read_resource(self.rpf.entries()?.get(self.entry)?).ok()
    }
}

type Wanted<'a> = &'a (dyn Fn(&str) -> bool + Sync);

/// The archives of a game folder without those in its mods folder.
pub(crate) fn of_the_game(game: &Path) -> Vec<PathBuf> {
    let mut archives = rage_rpf::rpf8_keys::archives_under(game);
    if let Some(mods) = rage_mods::mods_dir(game) {
        archives.retain(|path| !path.starts_with(&mods));
    }
    archives
}

/// An archive the mods folder has for one inside an archive of the game.
struct Replacement {
    /// The hash of its path in the game's archive.
    hash: u32,
    file: ModFile,
}

/// The archives the mods folder has for those inside `archive` (its path in the game folder).
fn replacements(game: &Path, archive: &str) -> Vec<Replacement> {
    let folder = rage_mods::overlay_path(game, archive).filter(|folder| folder.is_dir());
    if folder.is_none() {
        return Vec::new();
    }
    let of = |file: ModFile| {
        let inner = file.rel.get(archive.len()..)?.strip_prefix('/')?;
        let here = file.is_archive && file.rel[..archive.len()].eq_ignore_ascii_case(archive);
        here.then(|| Replacement { hash: rage_rpf::rpf8::path_hash(inner, 'y').0, file: file.clone() })
    };
    rage_mods::scan(game).into_iter().filter_map(of).collect()
}

/// The files whose lower-case virtual path is `wanted`, in the order the game reads them: what it prefers comes
/// last. Archives inside archives are only opened if they are `inside`; one that a mod replaces is read from the mods
/// folder, under its path in the game.
pub(crate) fn find(game: &Path, inside: Wanted, wanted: Wanted) -> Vec<File> {
    let mut archives = by_preference(game, &of_the_game(game));
    archives.reverse();
    let found: Vec<Vec<File>> = archives
        .par_iter()
        .map(|path| {
            let mut out = Vec::new();
            let name = path.strip_prefix(game).unwrap_or(path).to_string_lossy().replace('\\', "/");
            if let Ok(rpf) = Rpf8::open_default(path) {
                let mut replaced = replacements(game, &name);
                walk(&Arc::new(rpf), &name, &mut replaced, inside, wanted, &mut out);
                // Those the game's archive does not have.
                for Replacement { file, .. } in replaced {
                    if inside(&file.rel.to_ascii_lowercase())
                        && let Ok(added) = Rpf8::open_default(&file.path)
                    {
                        walk(&Arc::new(added), &file.rel, &mut Vec::new(), inside, wanted, &mut out);
                    }
                }
            }
            out
        })
        .collect();
    found.into_iter().flatten().collect()
}

/// Adds what is `wanted` in `rpf` and the archives in it. Those of `replaced` are read instead of the ones in `rpf`,
/// and taken from the list.
fn walk(
    rpf: &Arc<Rpf8>,
    at: &str,
    replaced: &mut Vec<Replacement>,
    inside: Wanted,
    wanted: Wanted,
    out: &mut Vec<File>,
) {
    let Some(entries) = rpf.entries() else { return };
    for (i, entry) in entries.iter().enumerate() {
        let mut path = format!("{at}/{}", rpf.entry_name(i));
        if entry.ext_id != 0 {
            if wanted(&path.to_ascii_lowercase()) {
                out.push(File { rpf: Arc::clone(rpf), entry: i, path });
            }
            continue;
        }
        let instead = replaced.iter().position(|r| r.hash == entry.hash).map(|at| replaced.remove(at).file);
        if let Some(file) = &instead {
            path.clone_from(&file.rel);
        }
        if inside(&path.to_ascii_lowercase())
            && let Ok(child) = instead.map_or_else(|| rpf.open_child(entry), |file| Rpf8::open_default(&file.path))
        {
            walk(&Arc::new(child), &path, &mut Vec::new(), inside, wanted, out);
        }
    }
}

/// How many archives stay open at most.
const OPEN: usize = 256;

/// An archive as it was opened: the file as it was then, and the names known then.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Key {
    path: PathBuf,
    nested: Vec<u32>,
    written: Option<(SystemTime, u64)>,
    names: usize,
}

type Open = HashMap<Key, Arc<Rpf8>>;

fn open_archives() -> MutexGuard<'static, Open> {
    static ARCHIVES: OnceLock<Mutex<Open>> = OnceLock::new();
    ARCHIVES.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// When a file was written, and its size.
pub(crate) fn written(path: &Path) -> Option<(SystemTime, u64)> {
    let info = std::fs::metadata(path).ok()?;
    Some((info.modified().ok()?, info.len()))
}

/// The archive a file of the game lies in: the one of the mods folder if a mod replaces it.
pub(crate) fn key(game: &Path, location: &Location) -> Option<Key> {
    let (_, nested) = location.chain.split_last()?;
    let mut place = (game.join(&location.archive), nested);
    if let Some((first, rest)) = nested.split_first()
        && let Some(instead) = replacements(game, &location.archive).into_iter().find(|r| r.hash == *first)
    {
        place = (instead.file.path, rest);
    }
    let names = rage_rpf::rpf8::default_names().map_or(0, |names| Arc::as_ptr(&names) as usize);
    Some(Key { written: Some(written(&place.0)?), nested: place.1.to_vec(), path: place.0, names })
}

/// The archive a file of the game lies in, kept open, and the hash of the file.
pub(crate) fn archive_of(game: &Path, location: &Location) -> Option<(Arc<Rpf8>, u32)> {
    let file = location.chain.last()?;
    let key = key(game, location)?;
    if let Some(known) = open_archives().get(&key) {
        return Some((Arc::clone(known), *file));
    }
    // Two threads may open the same one: nobody waits for the other's reading.
    let mut rpf = Rpf8::open_default(&key.path).ok()?;
    for hash in &key.nested {
        let entry = rpf.entries()?.iter().find(|e| e.hash == *hash && e.ext_id == 0)?.clone();
        rpf = rpf.open_child(&entry).ok()?;
    }
    let rpf = Arc::new(rpf);
    let mut open = open_archives();
    if open.len() >= OPEN {
        open.clear();
    }
    open.insert(key, Arc::clone(&rpf));
    Some((rpf, *file))
}

#[cfg(test)]
mod tests;
