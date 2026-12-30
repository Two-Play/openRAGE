//! Red Dead Redemption 2 helpers that need both archives and formats: the
//! texture index.
//!
//! RDR2 models mostly use textures from shared dictionaries elsewhere in the
//! game (`nbx_ground_paving14_ab` lives with other ground textures, not next
//! to the building). The index maps every texture name to the dictionary that
//! holds it. Locations are the archive file plus the chain of entry hashes
//! down to the dictionary, so they work for unnamed files too. It is built
//! once (a few minutes) and cached next to the file names.

pub mod collect;
pub(crate) mod files;
pub(crate) mod finish;
pub(crate) mod guns;
pub mod install;
pub mod light_check;
pub mod metadata;
pub mod metaped;
pub mod model_xml;
pub(crate) mod same_xml;
pub mod textures;
pub mod tint;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use rage_formats::ytd::TextureDictionary;
use rage_rpf::Rpf8;
use rage_rpf::rpf8::{Entry, Rdr2Keys};

const HEADER: &str = "openrage-rdr2-textures 2";

/// Where a texture dictionary is: archive file (relative to the game folder)
/// and the hashes of the entries leading to it (nested archives, then the dictionary).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Location {
    pub archive: String,
    pub chain: Vec<u32>,
}

/// Texture name (lower case) → dictionary.
#[derive(Default)]
pub struct TextureIndex {
    pub textures: HashMap<String, usize>,
    pub dictionaries: Vec<Location>,
    /// Name and dictionary by the hash of the name (built on first use).
    by_hash: OnceLock<HashMap<u32, (String, usize)>>,
}

impl TextureIndex {
    /// Where the index for a game folder is cached.
    pub fn default_path(game: &Path) -> Option<PathBuf> {
        crate::paths::game_cache(game, "rdr2-textures", "tsv")
    }

    /// Text form: `D\t<archive>\t<hash>/<hash>…` lines for dictionaries, then
    /// `T\t<name>\t<dictionary index>` lines.
    pub fn to_text(&self) -> String {
        let mut out = format!("{HEADER}\n");
        for d in &self.dictionaries {
            let chain: Vec<String> = d.chain.iter().map(|h| format!("{h:08x}")).collect();
            out.push_str(&format!("D\t{}\t{}\n", d.archive, chain.join("/")));
        }
        let mut names: Vec<(&String, &usize)> = self.textures.iter().collect();
        names.sort();
        for (n, d) in names {
            out.push_str(&format!("T\t{n}\t{d}\n"));
        }
        out
    }

    pub fn from_text(text: &str) -> Option<TextureIndex> {
        let mut lines = text.lines();
        if lines.next()? != HEADER {
            return None;
        }
        let mut index = TextureIndex::default();
        for l in lines {
            let mut f = l.split('\t');
            match (f.next(), f.next(), f.next()) {
                (Some("D"), Some(archive), Some(chain)) => index.dictionaries.push(Location {
                    archive: archive.to_owned(),
                    chain: chain.split('/').filter_map(|h| u32::from_str_radix(h, 16).ok()).collect(),
                }),
                (Some("T"), Some(name), Some(d)) => {
                    if let Ok(d) = d.parse::<usize>() {
                        index.textures.insert(name.to_owned(), d);
                    }
                }
                _ => {}
            }
        }
        Some(index)
    }

    pub fn load(path: &Path) -> std::io::Result<Option<TextureIndex>> {
        match std::fs::read_to_string(path) {
            Ok(t) => Ok(TextureIndex::from_text(&t)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        rage_core::io::write_whole(path, self.to_text().as_bytes())
    }

    /// The dictionary that holds a texture.
    pub fn find(&self, texture: &str) -> Option<&Location> {
        self.dictionaries.get(*self.textures.get(&texture.to_ascii_lowercase())?)
    }

    /// The first (by name) of the textures whose names start and end so.
    pub fn first_like(&self, start: &str, end: &str) -> Option<&str> {
        let names = self.textures.keys().filter(|n| n.starts_with(start) && n.ends_with(end));
        names.min().map(String::as_str)
    }

    /// The dictionary that holds the texture whose name has this hash
    /// (metadata often stores texture names as hashes).
    pub fn find_hash(&self, hash: u32) -> Option<&Location> {
        self.dictionaries.get(self.hashed().get(&hash)?.1)
    }

    /// The (lower case) name of the texture whose name has this hash.
    pub fn name_of(&self, hash: u32) -> Option<&str> {
        Some(self.hashed().get(&hash)?.0.as_str())
    }

    fn hashed(&self) -> &HashMap<u32, (String, usize)> {
        self.by_hash
            .get_or_init(|| self.textures.iter().map(|(n, d)| (rage_core::hash::joaat(n), (n.clone(), *d))).collect())
    }
}

/// Names of the textures in a dictionary resource, without decoding them.
fn texture_names(res: &rage_resource::Resource) -> Vec<String> {
    let (Ok(list), Ok(count)) =
        (res.u64(rage_resource::Resource::ROOT + 0x30), res.u16(rage_resource::Resource::ROOT + 0x38))
    else {
        return Vec::new();
    };
    (0..count.min(4096) as u64)
        .filter_map(|i| {
            let tex = res.u64(list + i * 8).ok()?;
            res.string(res.u64(tex + 0x28).ok()?).ok()
        })
        .filter(|n| !n.is_empty())
        .collect()
}

/// The archives of a game folder, the ones whose files the game prefers first: patch packs and updates (newest
/// first), the game's own, then the DLC packs, which add to it.
fn by_preference(game: &Path, files: &[PathBuf]) -> Vec<PathBuf> {
    let rank = |file: &PathBuf| {
        let path = file.strip_prefix(game).unwrap_or(file).to_string_lossy().replace('\\', "/").to_ascii_lowercase();
        let pack = path.strip_prefix("x64/dlcpacks/");
        match pack {
            Some(pack) if pack.starts_with("patchpack") => 0,
            Some(_) => 3,
            None if path.starts_with("update_") => 1,
            None => 2,
        }
    };
    let mut files = files.to_vec();
    files.sort();
    files.reverse();
    // Among the rest the order says nothing: it stays that of the names.
    files.sort_by_key(|f| rank(f));
    let patches = files.partition_point(|f| rank(f) < 2);
    files[patches..].sort_by(|a, b| (rank(a), a).cmp(&(rank(b), b)));
    files
}

/// Reads every texture dictionary in the game and records which holds which
/// texture; of several that hold one of its name, the one the game prefers. Once `stop` is set it returns early, with what it found so far: the
/// caller must not keep it.
pub fn build_texture_index(
    game: &Path,
    files: &[PathBuf],
    keys: &Arc<Rdr2Keys>,
    stop: &AtomicBool,
    progress: impl Fn(usize, usize) + Sync,
) -> TextureIndex {
    use rayon::prelude::*;
    use std::sync::atomic::AtomicUsize;
    type Found = Vec<(Location, Vec<String>)>;
    struct Walk<'a> {
        archive: &'a str,
        stop: &'a AtomicBool,
    }
    // (Side by side also inside an archive, half of the game lies in seven of them; the order stays.)
    fn walk(r: &Rpf8, w: &Walk, chain: &[u32]) -> Found {
        let found = |e: &Entry| {
            if w.stop.load(Ordering::Relaxed) {
                return Found::new();
            }
            let chain = [chain, &[e.hash]].concat();
            if e.ext_id == 0 {
                return r.open_child(e).map(|child| walk(&child, w, &chain)).unwrap_or_default();
            }
            let names = match e.ext_id == 5 && e.is_resource {
                true => r.read_system(e).map(|res| texture_names(&res)).unwrap_or_default(),
                false => Vec::new(),
            };
            let at = |names| (Location { archive: w.archive.to_owned(), chain }, names);
            Some(names).filter(|names| !names.is_empty()).map(at).into_iter().collect()
        };
        r.entries().unwrap_or_default().par_iter().flat_map_iter(found).collect()
    }
    let files = by_preference(game, files);
    let done = AtomicUsize::new(0);
    let found: Found = files
        .par_iter()
        .map(|p| {
            let mut out = Found::new();
            let rel = p.strip_prefix(game).unwrap_or(p).to_string_lossy().replace('\\', "/");
            if !stop.load(Ordering::Relaxed)
                && let Ok(r) = Rpf8::open_with_keys(p, Some(keys.clone()))
            {
                out = walk(&r, &Walk { archive: &rel, stop }, &[]);
            }
            progress(done.fetch_add(1, Ordering::Relaxed) + 1, files.len());
            out
        })
        .flatten()
        .collect();
    let mut index = TextureIndex::default();
    for (loc, names) in found {
        let d = index.dictionaries.len();
        index.dictionaries.push(loc);
        for n in names {
            index.textures.entry(n.to_ascii_lowercase()).or_insert(d);
        }
    }
    index
}

/// Opens the dictionary at a location (keys and names as registered for the game).
pub fn open_dictionary(game: &Path, loc: &Location) -> Option<TextureDictionary> {
    let (rpf, hash) = files::archive_of(game, loc)?;
    let e = rpf.entries()?.iter().find(|e| e.hash == hash && e.ext_id == 5)?;
    rage_formats::ytd::parse_rdr2(&rpf.read_resource(e).ok()?).ok()
}

/// Collects the names and the texture index if one is not there yet, for who lists the game's assets right after
/// opening it.
pub fn collect_missing(game: &Path) -> anyhow::Result<()> {
    use anyhow::Context;
    let keys = load_keys()?.context("no RDR2 keys")?;
    if let Some(caches) = collect::Caches::of(game).filter(collect::Caches::missing) {
        let go_on = AtomicBool::new(false);
        let found = collect::collect(game, &keys, &caches, collect::Parts::Missing, &go_on, report_step);
        crate::progress::clear();
        found?;
    }
    Ok(())
}

/// Reports a step of the collection to [`crate::progress`].
fn report_step(step: collect::Progress) {
    let (label, done, total) = match step {
        collect::Progress::Tables => ("Collecting file names (once)", 0, 0),
        collect::Progress::Names { done, total } => ("Collecting file names (once)", done, total),
        collect::Progress::Textures { done, total } => ("Indexing textures (once)", done, total),
    };
    crate::progress::set(label, done as u64, total as u64);
}

/// Makes the game ready to have its models read: builds the texture index and the peds' index if one is not there
/// yet, and reports to [`crate::progress`] meanwhile. `stop` ends it early.
pub fn finish_indexes(game: &Path, stop: &AtomicBool) -> anyhow::Result<()> {
    use anyhow::Context;
    let keys = load_keys()?.context("no RDR2 keys")?;
    if let Some(caches) = collect::Caches::of(game) {
        let found = collect::collect_textures(game, &keys, &caches, collect::Parts::Missing, stop, &report_step);
        crate::progress::clear();
        if found?.is_none() {
            return Ok(());
        }
    }
    let label = "Indexing the peds' models (once)";
    metaped::index(game, |done, total| crate::progress::set(label, done as u64, total as u64));
    crate::progress::clear();
    Ok(())
}

/// What the pictures of the models depend on besides the models: the texture index and the peds' index. `None`
/// while one of them is not there.
pub fn index_stamp(game: &Path) -> Option<String> {
    let of = |path: Option<PathBuf>| std::fs::read(path?).ok().map(|text| rage_core::hash::jenkins_bytes(&text));
    let (textures, peds) = (of(TextureIndex::default_path(game))?, of(metaped::AssetIndex::default_path(game))?);
    Some(format!("{textures:08x}-{peds:08x}"))
}

/// The texture index of a game folder, loaded once (None until it was built).
pub fn texture_index(game: &Path) -> Option<Arc<TextureIndex>> {
    let mut map = texture_cache().lock().ok()?;
    map.entry(game.to_path_buf())
        .or_insert_with(|| {
            TextureIndex::default_path(game).and_then(|p| TextureIndex::load(&p).ok().flatten()).map(Arc::new)
        })
        .clone()
}

type TextureCache = Mutex<HashMap<PathBuf, Option<Arc<TextureIndex>>>>;

fn texture_cache() -> &'static TextureCache {
    static CACHE: OnceLock<TextureCache> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// Drops the loaded texture index of a game, after it was built again.
pub fn forget_texture_index(game: &Path) {
    if let Ok(mut map) = texture_cache().lock() {
        map.remove(game);
    }
}

/// Makes the file names found in the game known to metadata: archetype and
/// model names in `.ymap`/`.ytyp` are hashes of exactly these names.
pub fn register_names(index: &rage_rpf::rpf8_names::NameIndex) {
    let names: Vec<String> = index
        .names
        .keys()
        .filter(|h| index.trusted(**h))
        .filter_map(|h| index.names.get(h))
        .map(|n| {
            let base = n.rsplit('/').next().unwrap_or(n);
            base.split('.').next().unwrap_or(base).to_owned()
        })
        .collect();
    rage_formats::names::register(names);
}

/// The words to know in metadata from a plain list of names (one per line; a
/// `name=note` line gives `name`, `//` lines are comments). A path gives its
/// file name with and without extension, not the path itself.
pub fn words_in(text: &str) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    let mut add = |w: &str| {
        let ok = (3..=128).contains(&w.len()) && w.bytes().all(|b| b.is_ascii_graphic()) && !w.starts_with("//");
        if ok && seen.insert(w.to_owned()) {
            out.push(w.to_owned());
        }
    };
    for line in text.lines() {
        let word = line.split('=').next().unwrap_or("").trim();
        let base = word.rsplit(['/', '\\']).next().unwrap_or(word);
        if base.len() == word.len() {
            add(word);
        }
        add(base);
        if let Some((stem, _)) = base.rsplit_once('.') {
            add(stem);
        }
    }
    out
}

/// Saves the words of a name list next to the archive names; adds to those
/// already there. Returns how many words are stored now.
pub fn save_words(game_dir: &Path, text: &str) -> anyhow::Result<usize> {
    use anyhow::Context;
    let path = crate::paths::rdr2_words(game_dir).context("no cache folder")?;
    let mut all = load_words(game_dir);
    let known: std::collections::HashSet<String> = all.iter().cloned().collect();
    all.extend(words_in(text).into_iter().filter(|w| !known.contains(w)));
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("txt.tmp");
    std::fs::write(&tmp, all.join("\n")).with_context(|| format!("cannot write {}", tmp.display()))?;
    std::fs::rename(&tmp, &path).with_context(|| format!("cannot write {}", path.display()))?;
    Ok(all.len())
}

/// The words saved by [`save_words`].
pub fn load_words(game_dir: &Path) -> Vec<String> {
    crate::paths::rdr2_words(game_dir)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|t| t.lines().map(str::to_owned).filter(|l| !l.is_empty()).collect())
        .unwrap_or_default()
}

/// The RDR2 game folder a file or folder lies in.
pub fn game_folder(path: &Path) -> Option<PathBuf> {
    path.ancestors()
        .find(|d| crate::detect::game_of(d, &["rdr2"]) == Some(rage_core::game::Game::Rdr2))
        .map(Path::to_path_buf)
}

/// The archive keys saved by `openrage rdr2-keys`; `None` before that.
pub fn load_keys() -> anyhow::Result<Option<Arc<Rdr2Keys>>> {
    use anyhow::Context;
    use rage_rpf::rpf8_keys::KeyStore;
    let Some(path) = crate::paths::rdr2_keys() else { return Ok(None) };
    let Some(store) = KeyStore::load(&path)? else { return Ok(None) };
    let keys =
        store.to_keys().with_context(|| format!("{} is damaged; run `openrage rdr2-keys` again", path.display()))?;
    Ok(Some(Arc::new(keys)))
}

/// The cached file names of the game's archives; before they are collected, the few that need no collecting.
pub fn load_names(game_dir: &Path) -> Arc<rage_rpf::rpf8_names::NameIndex> {
    use rage_rpf::rpf8_names::NameIndex;
    let collected = crate::paths::rdr2_names(game_dir).and_then(|p| NameIndex::load(&p).ok().flatten());
    let mut index = collected.unwrap_or_else(known_names);
    index.add_update_forms();
    // Names OpenRAGE gave entries it created or renamed (in lml/replace).
    let own = rage_mods::mods_dir(game_dir)
        .and_then(|m| std::fs::read_to_string(crate::rdr2_install::names_file(&m)).ok())
        .unwrap_or_default();
    for name in own.lines().map(str::trim).filter(|n| !n.is_empty()) {
        index.add_path(name, 'y');
    }
    Arc::new(index)
}

/// The names of the files the list of peds is read from, so that it is there before the names of the whole game.
fn known_names() -> rage_rpf::rpf8_names::NameIndex {
    let mut names = rage_rpf::rpf8_names::NameIndex::default();
    for path in crate::assets::rdr2::PED_FILES {
        names.add_path(path, 'y');
    }
    names
}

/// Prepares archives of a game folder to be opened through the virtual file
/// system: the keys and the file names. `Ok(true)` when the keys are there;
/// an error when the key file is damaged (the names are registered anyway).
pub fn register(game_dir: &Path) -> anyhow::Result<bool> {
    rage_formats::names::register_words(load_words(game_dir));
    let names = load_names(game_dir);
    register_names(&names);
    match load_keys() {
        Ok(keys) => {
            let ready = keys.is_some();
            rage_rpf::rpf8::set_defaults(keys, Some(names));
            Ok(ready)
        }
        Err(e) => {
            rage_rpf::rpf8::set_defaults(None, Some(names));
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_round_trip() {
        let mut idx = TextureIndex::default();
        idx.dictionaries.push(Location { archive: "textures_0.rpf".into(), chain: vec![0x1234, 0xabcdef01] });
        idx.textures.insert("nbx_ground_paving14_ab".into(), 0);
        let back = TextureIndex::from_text(&idx.to_text()).unwrap();
        assert_eq!(back.dictionaries, idx.dictionaries);
        assert_eq!(back.find("NBX_Ground_Paving14_ab"), Some(&idx.dictionaries[0]));
        let hash = rage_core::hash::joaat("nbx_ground_paving14_ab");
        assert_eq!(back.find_hash(hash), Some(&idx.dictionaries[0]));
        assert_eq!(back.name_of(hash), Some("nbx_ground_paving14_ab"));
    }
}

#[cfg(test)]
mod more_tests;
