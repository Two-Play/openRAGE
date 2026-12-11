//! Collects what RDR2's archives do not say themselves: the file names behind
//! their hashes and which dictionary holds which texture. Both come from
//! reading the whole game once and are cached; the explorer does it on first
//! use, `openrage rdr2-names` on request.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use rage_rpf::rpf8::Rdr2Keys;
use rage_rpf::rpf8_keys::archives_under;
use rage_rpf::rpf8_names::{NameIndex, build, entry_hashes};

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
    /// Different entry names (hashes) in the archives.
    pub entries: usize,
    pub textures: usize,
    pub dictionaries: usize,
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
        !matches!(NameIndex::load(&self.names), Ok(Some(_)))
            || !matches!(TextureIndex::load(&self.textures), Ok(Some(_)))
    }
}

/// Reads every archive of the game and stores names and texture index in
/// `caches`; names collected or imported before are kept.
pub fn collect(
    game: &Path,
    keys: &Arc<Rdr2Keys>,
    caches: &Caches,
    progress: impl Fn(Progress) + Sync,
) -> Result<Collected> {
    let files = archives_under(game);
    if files.is_empty() {
        bail!("no .rpf archives under {}", game.display());
    }
    progress(Progress::Tables);
    let wanted = entry_hashes(&files, keys);
    // Wrong keys open nothing: an empty result must not be cached.
    if wanted.is_empty() {
        bail!("no archive under {} can be read with these keys", game.display());
    }
    let mut index = NameIndex::load(&caches.names)?.unwrap_or_default();
    let found = build(&files, keys, &wanted, |done, total| progress(Progress::Names { done, total }));
    for (h, n) in found.names {
        let count = found.files.get(&h).copied().unwrap_or(1);
        index.files.entry(h).or_insert(count);
        index.names.entry(h).or_insert(n);
    }
    index.save(&caches.names).with_context(|| format!("cannot write {}", caches.names.display()))?;
    let textures = build_texture_index(game, &files, keys, |done, total| progress(Progress::Textures { done, total }));
    textures.save(&caches.textures).with_context(|| format!("cannot write {}", caches.textures.display()))?;
    forget_texture_index(game);
    Ok(Collected {
        names: index.trusted_count(),
        entries: wanted.len(),
        textures: textures.textures.len(),
        dictionaries: textures.dictionaries.len(),
    })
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
        let game = Folder::new("names");
        let archive = game.0.join("a.rpf");
        std::fs::write(&archive, empty_archive()).unwrap();
        let mut editor = Rpf8Editor::open(&archive, None, None).unwrap();
        editor.set("data/scr_net_camp.meta", b"<camp/>".to_vec()).unwrap();
        editor.set("data/list.meta", b"\0data/scr_net_camp.meta\0".to_vec()).unwrap();
        editor.commit(&mut |_| Ok(())).unwrap();
        let caches = game.caches();
        assert!(caches.missing());

        let found = collect(&game.0, &keys(), &caches, |_| {}).unwrap();

        assert!(!caches.missing());
        assert_eq!(found.entries, 2);
        let names = NameIndex::load(&caches.names).unwrap().unwrap();
        assert!(names.names.values().any(|n| n == "data/scr_net_camp.meta"), "{:?}", names.names);
    }

    #[test]
    fn a_folder_without_archives_caches_nothing() {
        let game = Folder::new("empty");
        let caches = game.caches();
        assert!(collect(&game.0, &keys(), &caches, |_| {}).is_err());
        assert!(!caches.names.exists() && !caches.textures.exists());
    }
}
