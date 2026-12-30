//! Finding files in every archive of the game, and archives kept open while
//! one model after the other is read.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::SystemTime;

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

/// The files whose lower-case virtual path is `wanted`, in the order the game reads them: what it prefers comes
/// last. Archives inside archives are only opened if they are `inside`.
pub(crate) fn find(game: &Path, inside: Wanted, wanted: Wanted) -> Vec<File> {
    let mut archives = by_preference(game, &rage_rpf::rpf8_keys::archives_under(game));
    archives.reverse();
    let found: Vec<Vec<File>> = archives
        .par_iter()
        .map(|path| {
            let mut out = Vec::new();
            let name = path.strip_prefix(game).unwrap_or(path).to_string_lossy().replace('\\', "/");
            if let Ok(rpf) = Rpf8::open_default(path) {
                walk(&Arc::new(rpf), &name, inside, wanted, &mut out);
            }
            out
        })
        .collect();
    found.into_iter().flatten().collect()
}

fn walk(rpf: &Arc<Rpf8>, at: &str, inside: Wanted, wanted: Wanted, out: &mut Vec<File>) {
    let Some(entries) = rpf.entries() else { return };
    for (i, entry) in entries.iter().enumerate() {
        let path = format!("{at}/{}", rpf.entry_name(i));
        let lower = path.to_ascii_lowercase();
        if entry.ext_id != 0 {
            if wanted(&lower) {
                out.push(File { rpf: Arc::clone(rpf), entry: i, path });
            }
        } else if inside(&lower)
            && let Ok(child) = rpf.open_child(entry)
        {
            walk(&Arc::new(child), &path, inside, wanted, out);
        }
    }
}

/// How many archives stay open at most.
const OPEN: usize = 256;

/// An archive as it was opened: the file as it was then, and the names known then.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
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

/// The archive a file of the game lies in, kept open, and the hash of the file.
pub(crate) fn archive_of(game: &Path, location: &Location) -> Option<(Arc<Rpf8>, u32)> {
    let (file, nested) = location.chain.split_last()?;
    let path = game.join(&location.archive);
    let info = std::fs::metadata(&path).ok()?;
    let names = rage_rpf::rpf8::default_names().map_or(0, |names| Arc::as_ptr(&names) as usize);
    let key = Key { written: info.modified().ok().map(|t| (t, info.len())), nested: nested.to_vec(), path, names };
    if let Some(known) = open_archives().get(&key) {
        return Some((Arc::clone(known), *file));
    }
    // Two threads may open the same one: nobody waits for the other's reading.
    let mut rpf = Rpf8::open_default(&key.path).ok()?;
    for hash in nested {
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
