//! Collects what RDR2's archives do not say themselves: the file names behind
//! their hashes and which dictionary holds which texture. Both come from
//! reading the whole game once and are cached; the explorer does it on first
//! use, `openrage rdr2-names` on request.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::Duration;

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

/// How many archives the texture index that is being built has read, and of how many.
static TEXTURES_AT: Mutex<Option<(usize, usize)>> = Mutex::new(None);

fn lock<T>(mutex: &'static Mutex<T>) -> MutexGuard<'static, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Waits until this caller is the only one that works on a part (a window and the making of pictures must not read
/// the game twice at once); `None` when stopped before that.
fn turn(part: &'static Mutex<()>, stop: &AtomicBool, waiting: impl Fn()) -> Option<MutexGuard<'static, ()>> {
    while !stop.load(Ordering::Relaxed) {
        match part.try_lock() {
            Ok(turn) => return Some(turn),
            Err(TryLockError::Poisoned(e)) => return Some(e.into_inner()),
            Err(TryLockError::WouldBlock) => waiting(),
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    None
}

/// Reads every archive of the game and stores texture index and names in `caches` (with [`Parts::Missing`] only
/// those not there); names collected or imported before are kept. The textures come first: they take a tenth of the
/// time, and models wait for them, not for the names.
///
/// `None` when `stop` was set: what was not finished is not stored, a part that was finished is.
pub fn collect(
    game: &Path,
    keys: &Arc<Rdr2Keys>,
    caches: &Caches,
    parts: Parts,
    stop: &AtomicBool,
    progress: impl Fn(Progress) + Sync,
) -> Result<Option<Collected>> {
    let Some(textures) = collect_textures(game, keys, caches, parts, stop, &progress)? else { return Ok(None) };
    static NAMES: Mutex<()> = Mutex::new(());
    let Some(_only_one) = turn(&NAMES, stop, || {}) else { return Ok(None) };
    let (names, entries) = if parts == Parts::All || caches.names_missing() {
        match collect_names(&archives_under(game), keys, caches, stop, &progress)? {
            Some(found) => found,
            None => return Ok(None),
        }
    } else {
        (NameIndex::load(&caches.names)?.map_or(0, |i| i.trusted_count()), 0)
    };
    Ok(Some(Collected { names, entries, textures: textures.textures.len(), dictionaries: textures.dictionaries.len() }))
}

/// The texture index of [`collect`] alone: all that models need. Waits for a collection of it that runs already and
/// reports how far that one is.
pub fn collect_textures(
    game: &Path,
    keys: &Arc<Rdr2Keys>,
    caches: &Caches,
    parts: Parts,
    stop: &AtomicBool,
    progress: &(impl Fn(Progress) + Sync),
) -> Result<Option<TextureIndex>> {
    static TEXTURES: Mutex<()> = Mutex::new(());
    let waiting = || {
        if let Some((done, total)) = *lock(&TEXTURES_AT) {
            progress(Progress::Textures { done, total });
        }
    };
    let Some(_only_one) = turn(&TEXTURES, stop, waiting) else { return Ok(None) };
    if parts == Parts::Missing
        && let Ok(Some(there)) = TextureIndex::load(&caches.textures)
    {
        return Ok(Some(there));
    }
    let files = archives_under(game);
    if files.is_empty() {
        bail!("no .rpf archives under {}", game.display());
    }
    // Wrong keys open nothing: an empty result must not be cached.
    if !files.iter().any(|f| Rpf8::open_with_keys(f, Some(keys.clone())).is_ok_and(|r| r.entries().is_some())) {
        bail!("no archive under {} can be read with these keys", game.display());
    }
    let at = |done, total| {
        *lock(&TEXTURES_AT) = Some((done, total));
        progress(Progress::Textures { done, total });
    };
    // Of the game alone: what a mod replaces is read from its folder as long as it is there.
    let of_the_game = of_the_game(game);
    at(0, of_the_game.len());
    let textures = build_texture_index(game, &of_the_game, keys, stop, at);
    *lock(&TEXTURES_AT) = None;
    if stop.load(Ordering::Relaxed) {
        return Ok(None);
    }
    textures.save(&caches.textures).with_context(|| format!("cannot write {}", caches.textures.display()))?;
    forget_texture_index(game);
    Ok(Some(textures))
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
        // Nothing is left of writing them: they are put in place when they are whole.
        assert_eq!(std::fs::read_dir(caches.names.parent().unwrap()).unwrap().count(), 2);
        assert_eq!(found.entries, 2);
        let names = NameIndex::load(&caches.names).unwrap().unwrap();
        assert!(names.names.values().any(|n| n == "data/scr_net_camp.meta"), "{:?}", names.names);
    }

    #[test]
    fn every_file_of_a_big_archive_is_searched() {
        let game = game_with_names("many");
        let mut editor = Rpf8Editor::open(&game.0.join("a.rpf"), None, None).unwrap();
        for i in 0..200 {
            editor.set(&format!("data/{i}.meta"), b"\0data/scr_net_camp.meta\0".to_vec()).unwrap();
        }
        editor.commit(&mut |_| Ok(())).unwrap();
        let caches = game.caches();
        collect(&game.0, &keys(), &caches, Parts::All, &go(), |_| {}).unwrap().expect("not stopped");
        let names = NameIndex::load(&caches.names).unwrap().unwrap();
        let (hash, _) = names.names.iter().find(|(_, n)| *n == "data/scr_net_camp.meta").unwrap();
        assert_eq!(names.files[hash], 201);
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
    fn the_textures_do_not_wait_for_the_names() {
        let game = game_with_names("order");
        let caches = game.caches();
        let stop = go();
        // Stopped as soon as the names' turn comes: the textures are there already, and stay.
        let found = collect(&game.0, &keys(), &caches, Parts::All, &stop, |p| {
            if !matches!(p, Progress::Textures { .. }) {
                assert!(!caches.textures_missing());
                stop.store(true, Ordering::Relaxed);
            }
        });
        assert!(found.unwrap().is_none());
        assert!(!caches.textures_missing() && caches.names_missing());
    }

    #[test]
    fn who_waits_for_the_textures_can_stop_and_hears_how_far_they_are() {
        static PART: Mutex<()> = Mutex::new(());
        let busy = lock(&PART);
        let stop = go();
        let heard = AtomicBool::new(false);
        let waiting = || {
            heard.store(true, Ordering::Relaxed);
            stop.store(true, Ordering::Relaxed);
        };
        std::thread::scope(|s| assert!(s.spawn(|| turn(&PART, &stop, waiting).is_none()).join().unwrap()));
        assert!(heard.into_inner());
        drop(busy);
        assert!(turn(&PART, &go(), || panic!("nobody is before it")).is_some());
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
