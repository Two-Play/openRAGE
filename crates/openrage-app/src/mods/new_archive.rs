//! New archives: an empty one, or one packed from a folder.
//!
//! Archives are written as RPF7 with an unencrypted table (the format OpenIV
//! writes for GTA V). Where the new file goes depends on where it was asked for:
//!
//! - In the game folder of GTA V: in the mods folder at the same relative path.
//!   The game's own files are never touched, and the journal records the new
//!   file, so it can be undone.
//! - In the game folder of GTA IV: an image archive (`.img`, IMG3) in the update folder. The game opens the image
//!   archives its `images.txt` names, so a new one needs a line there.
//! - In the game folder of another game: refused. Red Dead Redemption 2 opens a fixed list of archives it knows by
//!   their hashes, and the Lenny's Mod Loader takes single files: nothing would open a new archive.
//! - Inside an archive of GTA V or Red Dead Redemption 2 ([`empty_inside`]): as a
//!   nested archive in the format of that game, written like any other file there.
//! - Anywhere else: written there as a standalone file, outside the journal.
//!
//! When a folder is packed, its subfolders become folders in the archive, also
//! empty ones. A subfolder whose name ends in `.rpf` becomes a nested archive.
//! Files starting with `RSC7` are stored as resources. Image archives have no folders.

use std::fs;
use std::io::{BufWriter, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use rage_crypto::GtaVKeys;
use rage_rpf::gta4::img_editor::build_img;
use rage_rpf::{ArchiveWriter, entry_for, vfs};

use crate::batch::{Game, game_of};
use crate::journal::Journal;
use crate::mods::install::mods_dir_or_create;
use crate::paths::without_verbatim_prefix;

/// Files that file managers leave in folders; they never go into an archive.
const SKIPPED: [&str; 3] = ["desktop.ini", "thumbs.db", ".ds_store"];

/// Where a new archive is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Placement {
    /// In the mods folder of the game, at this path relative to it.
    Mods(String),
    /// A standalone file outside any game folder.
    File(PathBuf),
}

/// What was created.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Created {
    /// The file that was written.
    pub path: PathBuf,
    pub placement: Placement,
    /// Files and folders put into the archive (nested archives count as files
    /// of their parent, and their contents count too).
    pub files: usize,
    pub folders: usize,
    /// Length of the archive.
    pub bytes: u64,
}

impl Created {
    /// The path relative to the mods folder, if the archive was put there.
    pub fn mods_path(&self) -> Option<&str> {
        match &self.placement {
            Placement::Mods(rel) => Some(rel),
            Placement::File(_) => None,
        }
    }
}

/// Where an archive asked for at `dest` goes (see the module docs).
pub fn placement(game_dir: Option<&Path>, dest: &Path) -> Result<Placement> {
    check_archive_name(dest)?;
    let dest = absolute(dest)?;
    let Some(game_dir) = game_dir else { return Ok(Placement::File(dest)) };
    let game = absolute(game_dir)?;
    let Ok(rel) = dest.strip_prefix(&game) else { return Ok(Placement::File(dest)) };
    match (game_of(game_dir), is_img(&dest)) {
        (Game::Gta5(_), false) | (Game::Gta4, true) => {}
        (Game::Gta5(_), true) => bail!("GTA V has no .img archives: the name has to end in .rpf"),
        (Game::Gta4, false) => bail!("GTA IV takes new archives only as .img (named in its images.txt), not .rpf"),
        (kind, _) => bail!(
            "new archives can only be created for GTA V and GTA IV, and {} is the folder of {}: the game would not \
             open one",
            game.display(),
            kind.name()
        ),
    }
    let rel = mods_relative(rel, rage_mods::overlay::folder_name(game_dir))
        .with_context(|| format!("{}: not a valid path in the game folder", dest.display()))?;
    Ok(Placement::Mods(rel))
}

/// The bytes of a new empty archive to put at `vpath` inside an archive of the game: an RPF7 for GTA V, an
/// RPF8 for Red Dead Redemption 2. Refused for other games, and when something is there already.
pub fn empty_inside(game_dir: &Path, vpath: &str, keys: Option<Arc<GtaVKeys>>) -> Result<Vec<u8>> {
    check_archive_name(Path::new(vpath))?;
    let img = is_img(Path::new(vpath));
    let bytes = match game_of(game_dir) {
        Game::Gta4 => bail!("GTA IV has no archives inside archives: open a folder on disk to create an .img there"),
        Game::Gta5(_) | Game::Rdr2 if img => bail!("{vpath}: the name has to end in .rpf"),
        Game::Gta5(_) => ArchiveWriter::new().build()?,
        Game::Rdr2 => rage_rpf::rpf8_editor::empty_archive(),
        other => {
            bail!("new archives can only be created for GTA V and Red Dead Redemption 2, not for {}", other.name())
        }
    };
    if rage_mods::resolve(game_dir, vpath, keys).is_ok() {
        bail!("{vpath} is there already");
    }
    Ok(bytes)
}

/// Creates the empty archive `name` for the folder `dir` on disk, which goes into the mods folder: an RPF7 for
/// GTA V, an image archive (`.img`) for GTA IV.
/// Other than [`create`], it never takes the place of a file of the game.
pub fn create_in_folder(game_dir: &Path, dir: &Path, name: &str, description: &str) -> Result<Created> {
    if matches!(game_of(game_dir), Game::Rdr2) {
        bail!(
            "Red Dead Redemption 2 loads no archives of its folders beside its own; open a folder inside one of the \
             game's archives to create one there"
        );
    }
    if vfs::find_case_insensitive(dir, name).is_some() {
        bail!("{name} is there already");
    }
    create(Some(game_dir), &dir.join(name), None, false, description)
}

fn check_archive_name(dest: &Path) -> Result<()> {
    let name =
        dest.file_name().and_then(|n| n.to_str()).with_context(|| format!("{}: no file name", dest.display()))?;
    if !name.to_ascii_lowercase().ends_with(".rpf") && !is_img(dest) {
        bail!("{name}: an archive's name has to end in .rpf (GTA IV: .img)");
    }
    Ok(())
}

/// Whether the archive at `path` is one of GTA IV's image archives, by its name.
pub fn is_img(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("img"))
}

/// `rel` (below the game folder) as a path in the mods folder named `overlay`:
/// the same path, without the mods folder in front. `None` if it is not one.
fn mods_relative(rel: &Path, overlay: &str) -> Option<String> {
    let parts: Vec<&str> = rel
        .components()
        .map(|c| if let Component::Normal(p) = c { p.to_str() } else { None })
        .collect::<Option<_>>()?;
    let parts = match parts.split_first() {
        Some((first, rest)) if first.eq_ignore_ascii_case(overlay) => rest,
        _ => &parts[..],
    };
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// Creates an archive at `dest`: empty, or with the contents of `source`.
///
/// A standalone file that exists is only replaced with `overwrite`; a file in
/// the mods folder never is. See [`placement`] for where the archive goes.
pub fn create(
    game_dir: Option<&Path>,
    dest: &Path,
    source: Option<&Path>,
    overwrite: bool,
    description: &str,
) -> Result<Created> {
    let placement = placement(game_dir, dest)?;
    let (content, files, folders) = match source {
        _ if is_img(dest) => {
            let files = source.map(img_files).transpose()?.unwrap_or_default();
            (Content::Img(build_img(&files)?), files.len(), 0)
        }
        Some(dir) => {
            let (writer, files, folders) = pack(dir)?;
            (Content::Rpf(writer), files, folders)
        }
        None => (Content::Rpf(ArchiveWriter::new()), 0, 0),
    };
    let path = target_path(game_dir, &placement, overwrite)?;
    if let Some(src) = source {
        check_outside(&path, src)?;
    }
    let journal = game_dir.and_then(rage_mods::mods_dir).map(|m| Journal::new(&m));
    let bytes = write_content(&path, &placement, &content, journal.as_ref(), description)?;
    Ok(Created { path, placement, files, folders, bytes })
}

/// What a new archive is written from.
enum Content {
    Rpf(ArchiveWriter),
    /// The whole image archive.
    Img(Vec<u8>),
}

/// The files of `dir` for an image archive, by name; folders in it are refused, as there is no place for them.
fn img_files(dir: &Path) -> Result<Vec<(String, Vec<u8>)>> {
    if !dir.is_dir() {
        bail!("{} is not a folder", dir.display());
    }
    let mut items: Vec<_> =
        fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))?.collect::<Result<_, _>>()?;
    items.sort_by_key(|e| e.file_name());
    let mut files = Vec::with_capacity(items.len());
    for item in items {
        let path = item.path();
        let name = item.file_name();
        let name = name.to_str().with_context(|| format!("{}: the name is not valid UTF-8", path.display()))?;
        if SKIPPED.contains(&name.to_ascii_lowercase().as_str()) {
            continue;
        }
        if path.is_dir() {
            bail!("{name} is a folder: an image archive (.img) only holds files");
        }
        files.push((name.to_owned(), fs::read(&path).with_context(|| format!("reading {}", path.display()))?));
    }
    Ok(files)
}

fn check_outside(path: &Path, packed: &Path) -> Result<()> {
    if path.starts_with(absolute(packed)?) {
        bail!("{} would be written into the folder that is packed", path.display());
    }
    Ok(())
}

/// The file an archive placed at `placement` is written to, after checking it may be.
pub(crate) fn target_path(game_dir: Option<&Path>, placement: &Placement, overwrite: bool) -> Result<PathBuf> {
    let path = match placement {
        Placement::Mods(rel) => {
            let mods = mods_dir_or_create(game_dir.context("a mods placement needs a game")?)?;
            mods.join(vfs::safe_relative_path(rel).with_context(|| format!("{rel}: not a valid path"))?)
        }
        Placement::File(path) => path.clone(),
    };
    if path.is_dir() {
        bail!("{} is a folder", path.display());
    }
    // A file in the mods folder is in the journal; replacing it would lose its undo.
    let may_replace = overwrite && matches!(placement, Placement::File(_));
    if path.exists() && !may_replace {
        bail!("{} already exists", path.display());
    }
    Ok(path)
}

/// Writes the archive to `path` and, in the mods folder, records it in `journal`
/// (which must be the mods folder's). Returns its length.
pub(crate) fn write_placed(
    path: &Path,
    placement: &Placement,
    writer: &ArchiveWriter,
    journal: Option<&Journal>,
    description: &str,
) -> Result<u64> {
    write_with(path, placement, &|out| Ok(writer.write_to(out)?), journal, description)
}

fn write_content(
    path: &Path,
    placement: &Placement,
    content: &Content,
    journal: Option<&Journal>,
    description: &str,
) -> Result<u64> {
    let write = |out: &mut Out| match content {
        Content::Rpf(writer) => Ok(writer.write_to(out)?),
        Content::Img(bytes) => {
            out.write_all(bytes)?;
            Ok(bytes.len() as u64)
        }
    };
    write_with(path, placement, &write, journal, description)
}

/// The file an archive is written to.
type Out = BufWriter<fs::File>;

/// Writes an archive to a file; gives its length.
type WriteArchive<'a> = &'a dyn Fn(&mut Out) -> Result<u64>;

fn write_with(
    path: &Path,
    placement: &Placement,
    write: WriteArchive,
    journal: Option<&Journal>,
    description: &str,
) -> Result<u64> {
    let bytes = write_atomically(path, write)?;
    if let Placement::Mods(rel) = placement {
        let recorded =
            journal.context("no journal for the mods folder").and_then(|j| j.record_created(rel, description));
        if let Err(e) = recorded {
            let _ = fs::remove_file(path);
            return Err(e);
        }
    }
    Ok(bytes)
}

/// The archive's entries for the contents of `dir`; also the number of files and folders.
pub fn pack(dir: &Path) -> Result<(ArchiveWriter, usize, usize)> {
    if !dir.is_dir() {
        bail!("{} is not a folder", dir.display());
    }
    let mut w = ArchiveWriter::new();
    let mut counts = (0, 0);
    add_folder(&mut w, dir, "", &mut counts)?;
    Ok((w, counts.0, counts.1))
}

fn add_folder(w: &mut ArchiveWriter, dir: &Path, prefix: &str, counts: &mut (usize, usize)) -> Result<()> {
    let mut items: Vec<_> =
        fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))?.collect::<Result<_, _>>()?;
    items.sort_by_key(|e| e.file_name());
    for item in items {
        let path = item.path();
        let name = item.file_name();
        let name = name.to_str().with_context(|| format!("{}: the name is not valid UTF-8", path.display()))?;
        if SKIPPED.contains(&name.to_ascii_lowercase().as_str()) {
            continue;
        }
        let inner = if prefix.is_empty() { name.to_owned() } else { format!("{prefix}/{name}") };
        add_item(w, &path, item.file_type()?.is_symlink(), &inner, counts)?;
    }
    Ok(())
}

/// Adds the file or folder at `path` as `inner`: a folder named `*.rpf` as a nested archive.
fn add_item(w: &mut ArchiveWriter, path: &Path, link: bool, inner: &str, counts: &mut (usize, usize)) -> Result<()> {
    if !path.is_dir() {
        let data = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        w.add_raw(inner, entry_for(inner, data)?);
        counts.0 += 1;
    } else if inner.to_ascii_lowercase().ends_with(".rpf") {
        let (nested, files, folders) = pack(path)?;
        w.add_file(inner, nested.build()?)?;
        counts.0 += files + 1;
        counts.1 += folders;
    } else if link {
        // A link could point back up and recurse forever.
        bail!("{}: links to folders are not packed", path.display());
    } else {
        w.add_dir(inner);
        counts.1 += 1;
        add_folder(w, path, inner, counts)?;
    }
    Ok(())
}

/// Writes the archive next to `path` first and moves it there when complete,
/// so a failure never leaves half an archive. Returns its length.
fn write_atomically(path: &Path, write: WriteArchive) -> Result<u64> {
    let dir = path.parent().context("no parent folder")?;
    fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    let mut tmp_name = path.file_name().context("no file name")?.to_owned();
    tmp_name.push(".part");
    let tmp = dir.join(tmp_name);
    let written = write_then_move(&tmp, path, write);
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    written
}

fn write_then_move(tmp: &Path, path: &Path, write: WriteArchive) -> Result<u64> {
    let mut out = BufWriter::new(fs::File::create(tmp).with_context(|| format!("creating {}", tmp.display()))?);
    let n = write(&mut out)?;
    out.flush()?;
    out.into_inner().map_err(|e| e.into_error())?.sync_all()?;
    fs::rename(tmp, path).with_context(|| format!("writing {}", path.display()))?;
    Ok(n)
}

/// `path` made absolute, with the existing part of it resolved (links, `..`).
pub(crate) fn absolute(path: &Path) -> Result<PathBuf> {
    let path = std::path::absolute(path)?;
    let mut existing = path.as_path();
    let mut rest = Vec::new();
    loop {
        if let Ok(real) = existing.canonicalize() {
            let mut out = without_verbatim_prefix(real);
            out.extend(rest.iter().rev());
            return Ok(out);
        }
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_owned());
                existing = parent;
            }
            _ => return Ok(path),
        }
    }
}
