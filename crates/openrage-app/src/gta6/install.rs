//! Changing files of GTA VI: single loose files in the mods folder.
//!
//! The game's archives are never written. They are protected in ways OpenRAGE
//! leaves alone, so a changed file is kept beside them, by its full path
//! (`data.rpf/data/example.#mt` is `mods/data.rpf/data/example.#mt`, where
//! `data.rpf` is a folder). OpenRAGE shows such a file in place of the
//! archive's (see [`rage_rpf::Rpf9::with_overlay`]). No loader for the game is
//! known, so the game itself does not read these files.
//!
//! Resources are kept in the form Extract saves them ([`loose`]), which says
//! where their two parts are. Everything is checked before the first file is
//! written, and recorded in the journal.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use rage_core::game::Game;
use rage_mods::overlay::{Gta6Archives, Gta6Place, MODS_FOLDER};
use rage_rpf::rpf9::{Entry, loose, names};
use rage_rpf::{CommitStats, Rpf9, vfs};

use crate::install::{Applied, Dest, Op};
use crate::journal::Journal;

/// Why the game does not show a change, for messages and windows.
pub const NOT_LOADED: &str =
    "No mod loader for GTA VI is known: OpenRAGE shows the changed files, but the game does not load them yet.";

/// What to do instead of changing an archive.
const INSTEAD: &str = "GTA VI archives are never changed: put single files into the mods folder instead (import or replace a file in the archive's folder)";

/// Whether the game in `dir` is GTA VI.
pub fn is_gta6(dir: &Path) -> bool {
    crate::detect::game_of(dir, &["gta6"]) == Some(Game::Gta6)
}

/// Whether `archive` (relative to the game folder) is one of GTA VI's.
pub(crate) fn is_archive(game_dir: &Path, archive: &str) -> bool {
    vfs::find_case_insensitive(game_dir, archive).is_some_and(|p| Rpf9::file_is_rpf9(&p))
}

/// The file at `vpath` as Extract saves it, a resource with what says how to read it:
/// the changed one if the mods folder has it.
pub fn read_file(game_dir: &Path, vpath: &str) -> Result<Vec<u8>> {
    match rage_mods::resolve(game_dir, vpath, None)?.0 {
        vfs::Node::Rpf9File(rpf, i) => crate::rpf9::file(&rpf, i),
        vfs::Node::PlainFile(path) => Ok(std::fs::read(path)?),
        _ => bail!("{vpath} is not a file"),
    }
}

/// Refuses to change or copy an archive of GTA VI as a whole.
pub fn refuse_archive(game_dir: &Path, archive: &str) -> Result<()> {
    if is_archive(game_dir, archive) {
        bail!("{archive}: {INSTEAD}");
    }
    Ok(())
}

/// One step of a change, with paths relative to the mods folder.
#[derive(Debug, PartialEq, Eq)]
enum Step {
    Write(String, Vec<u8>),
    Delete(String),
}

/// Applies `ops` (paths inside `archive`) as loose files in the mods folder.
pub(crate) fn apply(
    game_dir: &Path,
    archive: &str,
    ops: &[(String, Op)],
    description: &str,
    (journal, dest): (&Journal, Dest),
) -> Result<Applied> {
    if dest != Dest::Overlay {
        bail!("{archive}: {INSTEAD}");
    }
    let mods = rage_mods::mods_dir(game_dir).unwrap_or_else(|| game_dir.join(MODS_FOLDER));
    let steps = plan(game_dir, &mods, archive, ops, true)?;
    run(&mods, &steps, description, journal)
}

/// Whether [`apply`] would take these changes; nothing is written.
pub(crate) fn check(game_dir: &Path, archive: &str, ops: &[(String, Op)]) -> Result<()> {
    let mods = rage_mods::mods_dir(game_dir).unwrap_or_else(|| game_dir.join(MODS_FOLDER));
    plan(game_dir, &mods, archive, ops, true).map(|_| ())
}

/// What `ops` come to; nothing is written. Files of an archive whose own table
/// is not read are refused if `need_names`: they are only listed by their place.
fn plan(game_dir: &Path, mods: &Path, archive: &str, ops: &[(String, Op)], need_names: bool) -> Result<Vec<Step>> {
    let mut archives = Gta6Archives::new(true);
    let mut steps = Vec::new();
    for (path, op) in ops {
        let vpath = format!("{archive}/{}", path.trim_matches('/'));
        let place = archives
            .place(game_dir, archive, path)
            .with_context(|| format!("{vpath}: an archive on the way cannot be read"))?;
        if need_names && !place.rpf.is_native() {
            bail!(
                "{vpath}: the table of this GTA VI archive cannot be read, so the names of its files are not known \
                 (the game's executable is missing or of another version)"
            );
        }
        let target = Target { mods, place: &place, vpath: &vpath };
        match op {
            Op::Set(data) => steps.push(target.set(data)?),
            Op::Remove => steps.extend(target.remove()?),
            Op::Rename(to) => steps.extend(target.rename(archive, to, &mut archives, game_dir)?),
            Op::CreateDir => bail!("{vpath}: folders come with the files in them; import a file there instead"),
            Op::SetRaw(_) => bail!("{vpath}: stored GTA V entries are no files of GTA VI"),
        }
    }
    if steps.is_empty() {
        bail!("nothing to do");
    }
    Ok(steps)
}

fn run(mods: &Path, steps: &[Step], description: &str, journal: &Journal) -> Result<Applied> {
    let own;
    let journal = if steps.len() > 1 && !journal.is_grouped() {
        let name = Journal::new(mods).step_name(description);
        own = Journal::new(mods).one_step(&name);
        &own
    } else {
        journal
    };
    let mut path = mods.to_path_buf();
    for step in steps {
        match step {
            Step::Write(rel, data) => {
                path = journal.write_file(false, rel, data, description)?;
                let now = std::fs::read(&path).with_context(|| format!("reading {} again", path.display()))?;
                if now != *data {
                    bail!("{} does not hold what was written; undo the change", path.display());
                }
            }
            Step::Delete(rel) => {
                path = mods.join(rel);
                journal.delete_file(rel, description)?;
            }
        }
    }
    Ok(Applied { path, created: false, stats: CommitStats { changed: true, ..Default::default() } })
}

/// The file or folder one change is about.
struct Target<'a> {
    mods: &'a Path,
    place: &'a Gta6Place,
    vpath: &'a str,
}

impl Target<'_> {
    fn entry(&self) -> Result<Option<Entry>> {
        let Some(i) = self.place.entry else { return Ok(None) };
        Ok(self.place.rpf.entries()?.get(i).cloned())
    }

    /// The path of the loose file for an entry: where there is one already, else the entry's own path.
    fn rel(&self, entry: Option<&Entry>) -> Result<String> {
        let shown = entry.and_then(|e| self.place.rpf.modded_file(e));
        if let Some(rel) = shown.and_then(|(path, _)| relative(self.mods, path)) {
            return Ok(rel);
        }
        let inner = entry.map_or_else(|| self.place.inner.clone(), |e| self.place.rpf.entry_name(e));
        let rel = format!("{}/{inner}", self.place.archive);
        if vfs::safe_relative_path(&rel).is_none() {
            bail!("{}: a file cannot have this name on disk", self.vpath);
        }
        Ok(rel)
    }

    fn set(&self, data: &[u8]) -> Result<Step> {
        let entry = self.entry()?;
        let rpf = &self.place.rpf;
        let own = entry.as_ref().and_then(|e| rpf.original(e));
        if own.as_ref().is_some_and(|e| rpf.is_archive(e)) || is_rpf(&self.place.inner) {
            bail!("{}: {INSTEAD}", self.vpath);
        }
        if self.place.inner.is_empty() || (entry.is_none() && rpf.is_dir(&rpf.entries()?, &self.place.inner)) {
            bail!("{} is a folder", self.vpath);
        }
        let file = match &own {
            Some(own) => self.replacement(own, data)?,
            None => self.new_file(data)?,
        };
        Ok(Step::Write(self.rel(entry.as_ref())?, file))
    }

    /// `data` as the loose file for the archive's entry `own`.
    fn replacement(&self, own: &Entry, data: &[u8]) -> Result<Vec<u8>> {
        let rpf = &self.place.rpf;
        let vpath = self.vpath;
        let (Some(facts), new) = (rpf.trailer(own)?, loose::split(data)) else {
            if loose::split(data).is_some() {
                bail!("{vpath} is a plain file in the game, the new data is a resource");
            }
            self.check_kind(own, data)?;
            return Ok(data.to_vec());
        };
        let Some((content, given)) = new else {
            // Extracted by an older version: without the facts, but unchanged in size they are the same.
            if data.len() as u64 != facts.data_len() {
                bail!(
                    "{vpath} is a resource: replace it with a file as Extract saves it, or import a changed XML, \
                     text or picture of it"
                );
            }
            return Ok([data, &facts.encode()].concat());
        };
        if given.type_id != facts.type_id {
            bail!(
                "{vpath} is a {} file, the new data is a {} file",
                names::type_extension(facts.type_id),
                names::type_extension(given.type_id)
            );
        }
        // It is the same file for the game, wherever the data came from.
        let trailer = loose::Trailer {
            prefix: facts.prefix,
            name_hash64: facts.name_hash64,
            name_hash32: facts.name_hash32,
            ..given
        };
        Ok([content, &trailer.encode()].concat())
    }

    /// Refuses a converted file (its XML, say) in the place of the game's own format.
    fn check_kind(&self, own: &Entry, data: &[u8]) -> Result<()> {
        let start = self.place.rpf.read_start(own, 4)?;
        let known = [&b"PSIN"[..], b"RBF0", b"ADAT", b"KB2"].into_iter().find(|magic| start.starts_with(magic));
        match known {
            // Metadata may change from one of its forms to the other.
            Some(b"PSIN" | b"RBF0") if data.starts_with(b"PSIN") || data.starts_with(b"RBF0") => Ok(()),
            Some(magic) if !data.starts_with(magic) => bail!(
                "{}: the game's file is of the format {}, the new data is not; import a changed XML with Import XML \
                 or `openrage import-xml`",
                self.vpath,
                String::from_utf8_lossy(magic)
            ),
            _ => Ok(()),
        }
    }

    /// `data` as a file the archive does not have: a resource gets the hashes of its new name.
    fn new_file(&self, data: &[u8]) -> Result<Vec<u8>> {
        let Some((content, given)) = loose::split(data) else {
            let converted = data.trim_ascii_start().starts_with(b"<?xml") && self.place.inner.contains(".#");
            if converted {
                bail!("{}: this is an XML text, and the game has no file there whose format it could get", self.vpath);
            }
            return Ok(data.to_vec());
        };
        let hashes = names::path_hashes(&self.place.inner);
        if hashes.file_type != Some(given.type_id) {
            bail!("{}: the data is a {} file", self.vpath, names::type_extension(given.type_id));
        }
        let trailer = loose::Trailer {
            name_hash64: Some(hashes.hash64),
            name_hash32: given.name_hash32.map(|_| hashes.hash32),
            ..given
        };
        Ok([content, &trailer.encode()].concat())
    }

    /// Takes changed files out of the mods folder again; the game's own cannot be removed.
    fn remove(&self) -> Result<Vec<Step>> {
        if let Some(entry) = self.entry()?
            && self.place.rpf.modded_file(&entry).is_some()
        {
            return Ok(vec![Step::Delete(self.rel(Some(&entry))?)]);
        }
        let folder = format!("{}/{}", self.place.archive, self.place.inner);
        let folder = vfs::find_case_insensitive(self.mods, folder.trim_matches('/')).filter(|p| p.is_dir());
        let mut files = Vec::new();
        folder.iter().for_each(|dir| files_below(dir, &mut files));
        if files.is_empty() {
            bail!(
                "{}: the game's own files are never removed, only their changed copies in the mods folder, and there \
                 is none",
                self.vpath
            );
        }
        files.sort();
        let rel = |f: &PathBuf| relative(self.mods, f).with_context(|| format!("{}: not a valid path", f.display()));
        files.iter().map(|f| Ok(Step::Delete(rel(f)?))).collect()
    }

    /// Gives a file that only the mods folder has another path.
    fn rename(&self, archive: &str, to: &str, archives: &mut Gta6Archives, game_dir: &Path) -> Result<Vec<Step>> {
        let entry = self.entry()?;
        let added = entry.as_ref().and_then(|e| self.place.rpf.modded_file(e)).filter(|(_, replaces)| !replaces);
        let Some((path, _)) = added else {
            bail!("{}: files of the game cannot be renamed, only files you added", self.vpath);
        };
        let data = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        let vpath = format!("{archive}/{}", to.trim_matches('/'));
        let place = archives.place(game_dir, archive, to).with_context(|| format!("{vpath}: cannot be read"))?;
        if place.entry.is_some() {
            bail!("{vpath} is there already");
        }
        let write = Target { mods: self.mods, place: &place, vpath: &vpath }.set(&data)?;
        Ok(vec![write, Step::Delete(self.rel(entry.as_ref())?)])
    }
}

/// A number that changes with the map files in the mods folder, 0 without any:
/// what is kept of the map must be read again then.
pub(crate) fn changed_map_files(game_dir: &Path) -> i64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut files = Vec::new();
    rage_mods::mods_dir(game_dir).iter().for_each(|mods| files_below(mods, &mut files));
    let of_map = |f: &PathBuf| {
        let name = f.to_string_lossy().to_ascii_lowercase();
        [".#map", ".#typ", ".#dd"].iter().any(|ext| name.ends_with(ext))
    };
    files.retain(of_map);
    files.sort();
    if files.is_empty() {
        return 0;
    }
    let mut hasher = DefaultHasher::new();
    for file in files {
        std::fs::metadata(&file).and_then(|m| m.modified()).ok().hash(&mut hasher);
        file.hash(&mut hasher);
    }
    hasher.finish() as i64
}

fn is_rpf(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".rpf")
}

fn relative(root: &Path, path: &Path) -> Option<String> {
    Some(path.strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/"))
}

fn files_below(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() { files_below(&path, out) } else { out.push(path) }
    }
}

#[cfg(test)]
pub(crate) mod tests;
