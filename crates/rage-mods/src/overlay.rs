//! The effective file system: game directory overlaid with `mods`.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rage_core::game::{Game, prefer};
use rage_crypto::GtaVKeys;
use rage_rpf::vfs::{self, Node};
use rage_rpf::{Rpf9, RpfError};

/// Name of OpenIV's mods folder inside the game directory.
pub const MODS_FOLDER: &str = "mods";

/// GTA IV's counterpart: the `update` folder FusionFix (with the Ultimate
/// ASI Loader) loads files from instead of the game's own.
pub const UPDATE_FOLDER: &str = "update";

/// Red Dead Redemption 2's counterpart: the "replace" folder of Lenny's Mod
/// Loader (LML), which loads `lml/replace/<archive>/<path>` in place of the
/// file at `<path>` inside the game's `<archive>.rpf` (see [`rdr2_rel`]).
pub const LML_REPLACE_FOLDER: &str = "lml/replace";

/// Whether `game_dir` holds Red Dead Redemption 2 (`RDR2.exe`).
#[allow(clippy::disallowed_methods)] // reads the programs of one folder: see clippy.toml
pub fn is_rdr2(game_dir: &Path) -> bool {
    Game::programs(game_dir).contains(&Game::Rdr2)
}

/// The overlay folder's name for the game in `game_dir`: `update` for GTA IV
/// (the folder holding `GTAIV.exe`), `lml/replace` for RDR2, `mods` otherwise.
#[allow(clippy::disallowed_methods)] // reads the programs of one folder: see clippy.toml
pub fn folder_name(game_dir: &Path) -> &'static str {
    match prefer(&Game::programs(game_dir), &["gta4", "rdr2"]) {
        Some(Game::Gta4) => UPDATE_FOLDER,
        Some(Game::Rdr2) => LML_REPLACE_FOLDER,
        _ => MODS_FOLDER,
    }
}

/// RDR2: a virtual path split at its top-level archive, `(archive, inner)`
/// (`update_4.rpf`, `x64/data/foo.ymt`); the archive path as found in the
/// game folder. `None` for paths outside the game's archives.
pub fn rdr2_split(game_dir: &Path, vpath: &str) -> Option<(String, String)> {
    let segs: Vec<&str> = vpath.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
    for n in 1..=segs.len() {
        if !segs[n - 1].to_ascii_lowercase().ends_with(".rpf") {
            continue;
        }
        let prefix = segs[..n].join("/");
        if let Some(found) = vfs::find_case_insensitive(game_dir, &prefix).filter(|p| p.is_file()) {
            let archive = found.strip_prefix(game_dir).ok()?.to_string_lossy().replace('\\', "/");
            return Some((archive, segs[n..].join("/")));
        }
        return None;
    }
    None
}

/// RDR2: where a file inside one of the game's archives goes in the
/// `lml/replace` folder: the archive's path without `.rpf`, then the path
/// inside it (`update_4.rpf` + `x64/data/foo.ymt` → `update_4/x64/data/foo.ymt`).
pub fn rdr2_rel(archive: &str, inner: &str) -> String {
    let stem = archive
        .len()
        .checked_sub(4)
        .filter(|&n| archive[n..].eq_ignore_ascii_case(".rpf"))
        .map_or(archive, |n| &archive[..n]);
    if inner.is_empty() { stem.to_owned() } else { format!("{stem}/{inner}") }
}

/// RDR2: the virtual path a file in the `lml/replace` folder stands for
/// (`update_4/x64/data/foo.ymt` → `update_4.rpf/x64/data/foo.ymt`), if the
/// game has the archive it names.
pub fn rdr2_vpath(game_dir: &Path, rel: &str) -> Option<String> {
    let segs: Vec<&str> = rel.split('/').filter(|s| !s.is_empty()).collect();
    for n in 1..segs.len() {
        let archive = format!("{}.rpf", segs[..n].join("/"));
        if let Some(found) = vfs::find_case_insensitive(game_dir, &archive).filter(|p| p.is_file()) {
            let archive = found.strip_prefix(game_dir).ok()?.to_string_lossy().replace('\\', "/");
            return Some(format!("{archive}/{}", segs[n..].join("/")));
        }
    }
    None
}

/// Where the overlay folder keeps the counterpart of a virtual path:
/// `mods/<vpath>` (GTA IV: `update/<vpath>`), or for RDR2 the `lml/replace`
/// path of a file inside an archive. The path need not exist.
pub fn overlay_path(game_dir: &Path, vpath: &str) -> Option<PathBuf> {
    let mods = mods_dir(game_dir).unwrap_or_else(|| game_dir.join(folder_name(game_dir)));
    if is_rdr2(game_dir) {
        let (archive, inner) = rdr2_split(game_dir, vpath)?;
        let rel = rdr2_rel(&archive, &inner);
        return Some(vfs::find_case_insensitive(&mods, &rel).unwrap_or_else(|| mods.join(rel)));
    }
    Some(vfs::find_case_insensitive(&mods, vpath).unwrap_or_else(|| mods.join(vpath)))
}

/// OpenRAGE's own data inside the mods folder (journal, temporary files); never part of a mod.
pub const OPENRAGE_FOLDER: &str = ".openrage";

/// Inside [`OPENRAGE_FOLDER`]: originals of game files changed in place (GTA IV).
pub const ORIGINALS_FOLDER: &str = "originals";

/// The `mods` folder of a game installation (GTA IV: the `update` folder), if present.
pub fn mods_dir(game_dir: &Path) -> Option<PathBuf> {
    vfs::find_case_insensitive(game_dir, folder_name(game_dir)).filter(|p| p.is_dir())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModFileKind {
    /// Replaces a file of the same path in the game directory.
    Replaces,
    /// Exists only in `mods` (e.g. a new DLC pack).
    New,
}

/// A file inside the mods folder.
#[derive(Debug, Clone)]
pub struct ModFile {
    /// The path in the game it overrides, `/`-separated: that in the mods folder, but for RDR2 (see [`rdr2_vpath`]).
    pub rel: String,
    /// The file on disk.
    pub path: PathBuf,
    pub kind: ModFileKind,
    pub size: u64,
    pub is_archive: bool,
}

/// GTA VI: where a path leads inside the game's archives.
pub struct Gta6Place {
    /// The innermost archive on the path.
    pub rpf: Arc<Rpf9>,
    /// That archive's own path, from the game folder (`levels.rpf/a/b.rpf`).
    pub archive: String,
    /// The rest of the path, inside that archive.
    pub inner: String,
    /// The number of the entry `inner` names, if it is one.
    pub entry: Option<usize>,
}

/// GTA VI's archives, each opened once however many paths are looked up.
#[derive(Default)]
pub struct Gta6Archives {
    /// With the mods folder's loose files shown in them (see [`Rpf9::with_overlay`]).
    pub overlay: bool,
    open: HashMap<String, Option<Arc<Rpf9>>>,
}

impl Gta6Archives {
    pub fn new(overlay: bool) -> Self {
        Gta6Archives { overlay, open: HashMap::new() }
    }

    fn top(&mut self, game_dir: &Path, archive: &str) -> Option<Arc<Rpf9>> {
        let overlay = self.overlay;
        let open = || {
            let rpf = Rpf9::open(&game_dir.join(archive)).ok()?;
            let dir = mods_dir(game_dir).filter(|_| overlay).and_then(|m| vfs::find_case_insensitive(&m, archive));
            Some(Arc::new(match dir.filter(|d| d.is_dir()) {
                Some(dir) => rpf.with_overlay(dir),
                None => rpf,
            }))
        };
        self.open.entry(archive.to_owned()).or_insert_with(open).clone()
    }

    /// Where `inner` leads in the game's archive `archive`; `None` when an
    /// archive on the way cannot be read.
    pub fn place(&mut self, game_dir: &Path, archive: &str, inner: &str) -> Option<Gta6Place> {
        let (mut archive, mut rest) = (archive.to_owned(), inner.trim_matches('/'));
        let mut rpf = self.top(game_dir, &archive)?;
        loop {
            let entries = rpf.entries().ok()?;
            let nested = |end: usize| rpf.find(&entries, &rest[..end]).filter(|&i| rpf.is_archive(&entries[i]));
            let lower = rest.to_ascii_lowercase();
            let ends = lower.match_indices(".rpf/").map(|(at, _)| at + 4);
            let Some((end, i)) = ends.into_iter().find_map(|end| Some((end, nested(end)?))) else {
                let entry = rpf.find(&entries, rest);
                return Some(Gta6Place { rpf, archive, inner: rest.to_owned(), entry });
            };
            archive = format!("{archive}/{}", rpf.entry_name(&entries[i]));
            let child = || rpf.open_child(&entries[i]).ok().map(Arc::new);
            let child = self.open.entry(archive.clone()).or_insert_with(child).clone()?;
            rpf = child;
            rest = &rest[end + 1..];
        }
    }

    /// Whether the game's archive (or one inside it) has the file `inner`.
    fn has(&mut self, game_dir: &Path, archive: &str, inner: &str) -> bool {
        self.place(game_dir, archive, inner).is_some_and(|p| p.entry.is_some())
    }
}

/// Lists every file in the mods folder and whether it replaces a game file.
pub fn scan(game_dir: &Path) -> Vec<ModFile> {
    let Some(mods) = mods_dir(game_dir) else { return Vec::new() };
    let rdr2 = is_rdr2(game_dir);
    let mut gta6 = Gta6Archives::default();
    let mut out = Vec::new();
    let mut stack = vec![(mods, String::new())];
    while let Some((dir, rel_dir)) = stack.pop() {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for entry in rd.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            let name = entry.file_name().to_string_lossy().into_owned();
            let rel = if rel_dir.is_empty() { name.clone() } else { format!("{rel_dir}/{name}") };
            if meta.is_dir() {
                if !name.eq_ignore_ascii_case(OPENRAGE_FOLDER) {
                    stack.push((entry.path(), rel));
                }
                continue;
            }
            let (rel, replaces) = if rdr2 {
                // `update_4/x64/…` stands for `update_4.rpf/x64/…`; whether the
                // archive really has that file is not checked here.
                match rdr2_vpath(game_dir, &rel) {
                    Some(v) => (v, true),
                    None => (rel, false),
                }
            } else {
                let replaces = match gta6_split(game_dir, &rel) {
                    Some((archive, inner)) => gta6.has(game_dir, &archive, &inner),
                    None => vfs::find_case_insensitive(game_dir, &rel).is_some_and(|p| p.is_file()),
                };
                (rel, replaces)
            };
            out.push(ModFile {
                path: entry.path(),
                kind: if replaces { ModFileKind::Replaces } else { ModFileKind::New },
                size: meta.len(),
                is_archive: name.to_ascii_lowercase().ends_with(".rpf") || name.to_ascii_lowercase().ends_with(".img"),
                rel,
            });
        }
    }
    out.sort_by_key(|a| a.rel.to_lowercase());
    out
}

/// Where a resolved node comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// Unmodified game file (or a game folder without a mods counterpart).
    Base,
    /// The top-level file comes from the mods folder.
    Mods,
    /// A folder that exists in both the game and the mods folder.
    Merged,
}

/// Resolves a virtual path the way the game sees it: the first top-level
/// *file* on the path is taken from `mods` if it exists there.
///
/// For [`Node::Dir`] results with [`Origin::Merged`], callers should merge the
/// listing of the returned (game) directory with the same folder in `mods`.
pub fn resolve(game_dir: &Path, vpath: &str, keys: Option<Arc<GtaVKeys>>) -> Result<(Node, Origin), RpfError> {
    let Some(mods) = mods_dir(game_dir) else { return Ok((vfs::resolve(game_dir, vpath, keys)?, Origin::Base)) };
    if is_rdr2(game_dir) {
        return resolve_rdr2(game_dir, &mods, vpath, keys);
    }
    let segments: Vec<&str> = vpath.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
    if let Some(found) = resolve_rpf9(game_dir, &mods, vpath, &segments) {
        return found;
    }
    if let Some((root, origin)) = top_level(game_dir, &mods, vpath, &segments)? {
        return Ok((vfs::resolve(root, vpath, keys)?, origin));
    }
    resolve_game_folder(game_dir, &mods, vpath, segments.is_empty(), keys)
}

/// The whole path is a folder in the game directory; merged with mods if
/// mods has it too (the root always is).
fn resolve_game_folder(
    game_dir: &Path,
    mods: &Path,
    vpath: &str,
    is_root: bool,
    keys: Option<Arc<GtaVKeys>>,
) -> Result<(Node, Origin), RpfError> {
    let node = vfs::resolve(game_dir, vpath, keys)?;
    let merged = vfs::find_case_insensitive(mods, vpath).is_some_and(|p| p.is_dir()) || is_root;
    Ok((node, if merged { Origin::Merged } else { Origin::Base }))
}

/// What one level of a path is, seen from the game and the mods folder.
enum Level {
    /// A file in mods, or a folder only mods has: the rest comes from mods.
    Mods,
    /// A file of the game: the rest comes from the game.
    Base,
    /// A folder of the game: look at the next level.
    Folder,
    Missing,
}

/// Walks `segments` down to the first level that is not a game folder: the
/// folder to resolve the whole path in and its origin. `None` if the whole
/// path is a folder in the game directory.
fn top_level<'p>(
    game_dir: &'p Path,
    mods: &'p Path,
    vpath: &str,
    segments: &[&str],
) -> Result<Option<(&'p Path, Origin)>, RpfError> {
    let mut prefix = String::new();
    for seg in segments {
        prefix = if prefix.is_empty() { (*seg).to_owned() } else { format!("{prefix}/{seg}") };
        match level(game_dir, mods, &prefix) {
            Level::Mods => return Ok(Some((mods, Origin::Mods))),
            Level::Base => return Ok(Some((game_dir, Origin::Base))),
            Level::Folder => {}
            Level::Missing => return Err(RpfError::NotFound(vpath.to_owned())),
        }
    }
    Ok(None)
}

fn level(game_dir: &Path, mods: &Path, prefix: &str) -> Level {
    let in_mods = vfs::find_case_insensitive(mods, prefix);
    let in_base = vfs::find_case_insensitive(game_dir, prefix);
    if in_mods.as_ref().is_some_and(|p| p.is_file()) {
        return Level::Mods;
    }
    if in_base.as_ref().is_some_and(|p| p.is_file()) {
        return Level::Base;
    }
    match (in_base, in_mods) {
        (Some(_), _) => Level::Folder,
        // A folder that only exists in mods (e.g. a new DLC pack folder).
        (None, Some(_)) => Level::Mods,
        (None, None) => Level::Missing,
    }
}

/// A path split at the GTA VI archive of the game it leads into: the archive's
/// path as the game folder spells it, and the path inside. `None` for other paths.
pub fn gta6_split(game_dir: &Path, vpath: &str) -> Option<(String, String)> {
    let segs: Vec<&str> = vpath.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
    let n = segs.iter().position(|s| s.to_ascii_lowercase().ends_with(".rpf"))? + 1;
    let archive = vfs::find_case_insensitive(game_dir, &segs[..n].join("/")).filter(|p| Rpf9::file_is_rpf9(p))?;
    let archive = archive.strip_prefix(game_dir).ok()?.to_string_lossy().replace('\\', "/");
    Some((archive, segs[n..].join("/")))
}

/// [`resolve`] inside a GTA VI archive: the folder with the archive's name in
/// the mods folder holds loose files, which the opened archive shows in place
/// of its own. `None` for other paths and archives without such a folder.
fn resolve_rpf9(
    game_dir: &Path,
    mods: &Path,
    vpath: &str,
    segments: &[&str],
) -> Option<Result<(Node, Origin), RpfError>> {
    let (archive, inner) = gta6_split(game_dir, &segments.join("/"))?;
    let dir = vfs::find_case_insensitive(mods, &archive).filter(|p| p.is_dir())?;
    let open = || {
        let rpf = Rpf9::open(&game_dir.join(&archive))?.with_overlay(dir);
        let node = vfs::resolve_in_rpf9(rpf, &inner, vpath)?;
        let origin = match &node {
            Node::Rpf9File(rpf, i) if rpf.entries()?.get(*i).is_some_and(|e| rpf.modded_file(e).is_some()) => {
                Origin::Mods
            }
            Node::Rpf9Dir(rpf, dir) if rpf.has_modded(dir) => Origin::Merged,
            _ => Origin::Base,
        };
        Ok((node, origin))
    };
    Some(open())
}

/// [`resolve`] for RDR2: inside a game archive, the first file on the path
/// that the `lml/replace` folder has (a replaced file, or a nested archive
/// that was changed) is taken from there.
fn resolve_rdr2(
    game_dir: &Path,
    mods: &Path,
    vpath: &str,
    keys: Option<Arc<GtaVKeys>>,
) -> Result<(Node, Origin), RpfError> {
    let Some((archive, inner)) = rdr2_split(game_dir, vpath) else {
        return Ok((vfs::resolve(game_dir, vpath, keys)?, Origin::Base));
    };
    let segs: Vec<&str> = inner.split('/').filter(|s| !s.is_empty()).collect();
    let root = vfs::find_case_insensitive(mods, &rdr2_rel(&archive, ""));
    if let Some(root) = &root {
        for n in 1..=segs.len() {
            if vfs::find_case_insensitive(root, &segs[..n].join("/")).is_some_and(|p| p.is_file()) {
                return Ok((vfs::resolve(root, &inner, keys)?, Origin::Mods));
            }
        }
    }
    let merged = root.is_some_and(|r| vfs::find_case_insensitive(&r, &inner).is_some_and(|p| p.is_dir()));
    let node = match vfs::resolve(game_dir, vpath, keys.clone()) {
        // A folder only lml/replace has: empty in the game's archive.
        Err(RpfError::NotFound(_)) if merged => match vfs::resolve(game_dir, &archive, keys)? {
            Node::Rpf8Dir(rpf, _) => Node::Rpf8Dir(rpf, segs.join("/")),
            _ => return Err(RpfError::NotFound(vpath.to_owned())),
        },
        other => other?,
    };
    Ok((node, if merged { Origin::Merged } else { Origin::Base }))
}
