//! Collects what RDR2's archives do not say themselves: the file names behind
//! their hashes and which dictionary holds which texture. Both come from
//! reading the whole game once and are cached; the explorer does it on first
//! use, `openrage rdr2-names` on request.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, bail};
use rage_rpf::rpf8::{Rdr2Keys, Rpf8};
use rage_rpf::rpf8_keys::archives_under;
use rage_rpf::rpf8_names::{NameIndex, build, entry_hashes};

use super::files::of_the_game;
use super::{TextureIndex, build_texture_index, forget_texture_index};

/// Where the collection stands: archive files done and in total.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    /// Reading the entry tables; no count.
    Tables,
    Names {
        done: usize,
        total: usize,
    },
    Textures {
        done: usize,
        total: usize,
    },
}

/// What a collection found.
#[derive(Clone, Copy, Debug)]
pub struct Collected {
    /// Entry names known.
    pub names: usize,
    /// Different entry names (hashes) in the archives; 0 when the names were
    /// not collected again.
    pub entries: usize,
    pub textures: usize,
    pub dictionaries: usize,
}

/// What to collect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parts {
    /// Names and texture index, again.
    All,
    /// Only the caches that are missing (or of an older format).
    Missing,
}

/// The cache files of a game folder.
#[derive(Clone, Debug)]
pub struct Caches {
    pub names: PathBuf,
    pub textures: PathBuf,
}

impl Caches {
    pub fn of(game: &Path) -> Option<Self> {
        Some(Self { names: crate::paths::rdr2_names(game)?, textures: TextureIndex::default_path(game)? })
    }

    /// Whether one of them is not there, or of an older format.
    pub fn missing(&self) -> bool {
        self.names_missing() || self.textures_missing()
    }

    /// Whether the names are not there, or of an older format.
    pub fn names_missing(&self) -> bool {
        !matches!(NameIndex::load(&self.names), Ok(Some(_)))
    }

    /// Whether the texture index is not there, or of an older format.
    pub fn textures_missing(&self) -> bool {
        !matches!(TextureIndex::load(&self.textures), Ok(Some(_)))
    }
}

/// Held while a game is collected: stopping and resuming, or a window and the
/// making of pictures, must not read it twice at once.
pub fn collecting() -> std::sync::MutexGuard<'static, ()> {
    static COLLECTING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    COLLECTING.lock().unwrap_or_else(|e| e.into_inner())
}

/// Reads every archive of the game and stores names and texture index in
/// `caches` (with [`Parts::Missing`] only those not there); names collected or
/// imported before are kept.
///
/// `None` when `stop` was set: what was not finished is not stored, a part that
/// was finished is.
pub fn collect(
    game: &Path,
    keys: &Arc<Rdr2Keys>,
    caches: &Caches,
    parts: Parts,
    stop: &AtomicBool,
    progress: impl Fn(Progress) + Sync,
) -> Result<Option<Collected>> {
    let files = archives_under(game);
    if files.is_empty() {
        bail!("no .rpf archives under {}", game.display());
    }
    let (names, entries) = if parts == Parts::All || caches.names_missing() {
        match collect_names(&files, keys, caches, stop, &progress)? {
            Some(found) => found,
            None => return Ok(None),
        }
    } else {
        (NameIndex::load(&caches.names)?.map_or(0, |i| i.trusted_count()), 0)
    };
    let textures = if parts == Parts::All || caches.textures_missing() {
        // Wrong keys open nothing: an empty result must not be cached.
        if !files.iter().any(|f| Rpf8::open_with_keys(f, Some(keys.clone())).is_ok_and(|r| r.entries().is_some())) {
            bail!("no archive under {} can be read with these keys", game.display());
        }
        // Of the game alone: what a mod replaces is read from its folder as long as it is there.
        let textures = build_texture_index(game, &of_the_game(game), keys, stop, |done, total| {
            progress(Progress::Textures { done, total })
        });
        if stop.load(Ordering::Relaxed) {
            return Ok(None);
        }
        textures.save(&caches.textures).with_context(|| format!("cannot write {}", caches.textures.display()))?;
        forget_texture_index(game);
        textures
    } else {
        TextureIndex::load(&caches.textures)?.unwrap_or_default()
    };
    Ok(Some(Collected { names, entries, textures: textures.textures.len(), dictionaries: textures.dictionaries.len() }))
}

/// Collects and stores the names: (names known, entry names in the archives),
/// `None` when stopped.
fn collect_names(
    files: &[PathBuf],
    keys: &Arc<Rdr2Keys>,
    caches: &Caches,
    stop: &AtomicBool,
    progress: &(impl Fn(Progress) + Sync),
) -> Result<Option<(usize, usize)>> {
    progress(Progress::Tables);
    let wanted = entry_hashes(files, keys, stop);
    if stop.load(Ordering::Relaxed) {
        return Ok(None);
    }
    // Wrong keys open nothing: an empty result must not be cached.
    if wanted.is_empty() {
        bail!("no archive can be read with these keys");
    }
    let found = build(files, keys, &wanted, stop, |done, total| progress(Progress::Names { done, total }));
    if stop.load(Ordering::Relaxed) {
        return Ok(None);
    }
    let mut index = NameIndex::load(&caches.names)?.unwrap_or_default();
    for (h, n) in found.names {
        let count = found.files.get(&h).copied().unwrap_or(1);
        index.files.entry(h).or_insert(count);
        index.names.entry(h).or_insert(n);
    }
    index.save(&caches.names).with_context(|| format!("cannot write {}", caches.names.display()))?;
    Ok(Some((index.trusted_count(), wanted.len())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rage_rpf::rpf8_editor::{Rpf8Editor, empty_archive};

    fn keys() -> Arc<Rdr2Keys> {
        // The test archives are not encrypted: tables of zeros do.
        let context = rage_tfit2::Context::from_bytes(&vec![0; rage_tfit2::CONTEXT_LEN]).unwrap();
        Arc::new(Rdr2Keys { context, iv: [0; 16], keys: Default::default() })
    }

    /// A stop flag that is never set.
    fn go() -> AtomicBool {
        AtomicBool::new(false)
    }

    /// A game folder with one archive holding a named file.
    fn game_with_names(name: &str) -> Folder {
        let game = Folder::new(name);
        let archive = game.0.join("a.rpf");
        std::fs::write(&archive, empty_archive()).unwrap();
        let mut editor = Rpf8Editor::open(&archive, None, None).unwrap();
        editor.set("data/scr_net_camp.meta", b"<camp/>".to_vec()).unwrap();
        editor.set("data/list.meta", b"\0data/scr_net_camp.meta\0".to_vec()).unwrap();
        editor.commit(&mut |_| Ok(())).unwrap();
        game
    }

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
            let dir = target.join(format!("openrage-collect-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Folder(dir)
        }

        fn caches(&self) -> Caches {
            Caches { names: self.0.join("cache/names.tsv"), textures: self.0.join("cache/textures.tsv") }
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn names_of_the_archives_are_found_and_cached() {
        let game = game_with_names("names");
        let caches = game.caches();
        assert!(caches.missing());

        let found = collect(&game.0, &keys(), &caches, Parts::All, &go(), |_| {}).unwrap().expect("not stopped");

        assert!(!caches.missing());
        assert_eq!(found.entries, 2);
        let names = NameIndex::load(&caches.names).unwrap().unwrap();
        assert!(names.names.values().any(|n| n == "data/scr_net_camp.meta"), "{:?}", names.names);
    }

    #[test]
    fn a_folder_without_archives_caches_nothing() {
        let game = Folder::new("empty");
        let caches = game.caches();
        assert!(collect(&game.0, &keys(), &caches, Parts::All, &go(), |_| {}).is_err());
        assert!(!caches.names.exists() && !caches.textures.exists());
    }

    #[test]
    fn a_stopped_collection_stores_nothing() {
        let game = game_with_names("stopped");
        let caches = game.caches();
        let stop = AtomicBool::new(true);
        assert!(collect(&game.0, &keys(), &caches, Parts::All, &stop, |_| {}).unwrap().is_none());
        assert!(!caches.names.exists() && !caches.textures.exists());
    }

    #[test]
    fn only_the_missing_cache_is_built_again() {
        let game = game_with_names("missing");
        let caches = game.caches();
        collect(&game.0, &keys(), &caches, Parts::All, &go(), |_| {}).unwrap().expect("not stopped");
        std::fs::remove_file(&caches.textures).unwrap();
        assert!(!caches.names_missing() && caches.textures_missing());

        let steps = std::sync::Mutex::new(Vec::new());
        let found = collect(&game.0, &keys(), &caches, Parts::Missing, &go(), |p| steps.lock().unwrap().push(p))
            .unwrap()
            .expect("not stopped");

        assert!(!caches.missing());
        // The names were kept, not collected again.
        assert_eq!(found.entries, 0);
        assert_eq!(found.names, NameIndex::load(&caches.names).unwrap().unwrap().trusted_count());
        assert!(steps.lock().unwrap().iter().all(|p| matches!(p, Progress::Textures { .. })));
    }
}
