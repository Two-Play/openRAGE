//! Handing on the changed files of GTA VI: the mods folder as a folder or a
//! ZIP file, and back.
//!
//! A pack is nothing but the loose files by their paths in the game
//! (`data.rpf/data/example.#mt`), so it can also be put together by hand. It
//! has no list of its own and nothing of the game but the changed files.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use rage_rpf::vfs;

use super::install::is_gta6;

/// Most files a pack may have, and most bytes they may unpack to together.
const MAX_FILES: usize = 100_000;
const MAX_BYTES: u64 = 4 << 30;
/// Files that file managers leave in folders.
const SKIPPED: [&str; 3] = ["desktop.ini", "thumbs.db", ".ds_store"];

/// Whether a pack at this path is a ZIP file rather than a folder.
fn is_zip(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"))
}

/// Writes every file of the mods folder to `out`: a ZIP file if it is named
/// like one, else a folder (which must be new or empty, so nothing is
/// replaced there). Returns how many files that are.
pub fn export(game_dir: &Path, out: &Path) -> Result<usize> {
    if !is_gta6(game_dir) {
        bail!("only the mods folder of GTA VI can be exported this way");
    }
    let files = rage_mods::scan(game_dir);
    let mods = rage_mods::mods_dir(game_dir).filter(|_| !files.is_empty()).context("the mods folder is empty")?;
    if std::path::absolute(out)?.starts_with(std::path::absolute(&mods)?) {
        bail!("{} is in the mods folder itself", out.display());
    }
    if is_zip(out) {
        // Beside the target first: a pack that broke off does not look like a whole one.
        let part = out.with_extension("zip.part");
        let done = write_zip(&mods, &files, &part).and_then(|()| Ok(fs::rename(&part, out)?));
        if done.is_err() {
            let _ = fs::remove_file(&part);
        }
        done.with_context(|| format!("writing {}", out.display()))?;
        return Ok(files.len());
    }
    if fs::read_dir(out).is_ok_and(|mut d| d.next().is_some()) {
        bail!("{} is not empty; choose a new folder", out.display());
    }
    for f in &files {
        let to = out.join(&f.rel);
        fs::create_dir_all(to.parent().unwrap_or(out))?;
        fs::copy(mods.join(&f.rel), &to).with_context(|| format!("writing {}", to.display()))?;
    }
    Ok(files.len())
}

fn write_zip(mods: &Path, files: &[rage_mods::ModFile], out: &Path) -> Result<()> {
    let mut zip = zip::ZipWriter::new(std::io::BufWriter::new(File::create(out)?));
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).large_file(true);
    for f in files {
        zip.start_file(&f.rel, options)?;
        std::io::copy(&mut File::open(mods.join(&f.rel))?, &mut zip)?;
    }
    zip.finish()?.flush()?;
    Ok(())
}

/// Puts the files of a pack (a ZIP file or a folder) into the mods folder, as
/// one step that Undo takes back. Each is checked like a file imported by
/// hand, all of them before the first is written. Returns how many.
pub fn install(game_dir: &Path, pack: &Path) -> Result<usize> {
    if !is_gta6(game_dir) {
        bail!("this kind of pack is for GTA VI");
    }
    let mut files = if pack.is_dir() { read_folder(pack)? } else { read_zip(pack)? };
    // A pack of the whole mods folder, itself included.
    if files.iter().all(|(path, _)| path.to_ascii_lowercase().starts_with("mods/")) {
        files.iter_mut().for_each(|(path, _)| *path = path["mods/".len()..].to_owned());
    }
    if files.is_empty() {
        bail!("{} has no files", pack.display());
    }
    let name = pack.file_name().unwrap_or_default().to_string_lossy().into_owned();
    crate::install::write_gta6(game_dir, files, &format!("Installed {name}"), None)
}

type Files = Vec<(String, Vec<u8>)>;

fn is_skipped(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    // The history of another game folder is no file of the game.
    SKIPPED.iter().any(|s| name.eq_ignore_ascii_case(s)) || path.split('/').any(|s| s == ".openrage")
}

fn read_zip(pack: &Path) -> Result<Files> {
    let file = File::open(pack).with_context(|| format!("opening {}", pack.display()))?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).context("not a valid ZIP file")?;
    if zip.len() > MAX_FILES {
        bail!("the pack has {} files, more than {MAX_FILES}", zip.len());
    }
    let (mut files, mut left) = (Files::new(), MAX_BYTES);
    for i in 0..zip.len() {
        let entry = zip.by_index(i)?;
        let path = entry.name()?.replace('\\', "/");
        if entry.is_dir() || is_skipped(&path) {
            continue;
        }
        vfs::safe_relative_path(&path).with_context(|| format!("{path}: not a valid path"))?;
        let mut data = Vec::new();
        entry.take(left + 1).read_to_end(&mut data).with_context(|| format!("reading {path}"))?;
        left = left.checked_sub(data.len() as u64).context("the pack unpacks to more than 4 GB")?;
        files.push((path, data));
    }
    Ok(files)
}

fn read_folder(pack: &Path) -> Result<Files> {
    let mut found = Vec::new();
    collect(pack, &mut found)?;
    let (mut files, mut left) = (Files::new(), MAX_BYTES);
    for path in found {
        let rel = path.strip_prefix(pack)?.to_string_lossy().replace('\\', "/");
        if is_skipped(&rel) {
            continue;
        }
        left = left.checked_sub(fs::metadata(&path)?.len()).context("the pack has more than 4 GB")?;
        files.push((rel, fs::read(&path).with_context(|| format!("reading {}", path.display()))?));
    }
    Ok(files)
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let mut items: Vec<_> = fs::read_dir(dir)?.collect::<std::io::Result<_>>()?;
    items.sort_by_key(fs::DirEntry::file_name);
    for item in items {
        // Links are not followed: a pack holds its files itself.
        let kind = item.file_type()?;
        if kind.is_dir() {
            collect(&item.path(), out)?;
        } else if kind.is_file() {
            out.push(item.path());
        }
        if out.len() > MAX_FILES {
            bail!("the folder has more than {MAX_FILES} files");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
