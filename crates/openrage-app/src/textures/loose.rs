//! Texture dictionaries, and models with textures of their own, as files on disk (a FiveM `stream` folder, a file
//! exported from an archive, a new dictionary): reading and changing them, whatever game they are of. The first
//! bytes of the file tell which.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use rage_formats::ytd::TextureDictionary;
use rage_formats::ytd_write::{Edit, EditResult};
use rage_resource::Resource;

/// The textures of the file `data` called `name`: those of a dictionary, or of a model.
pub fn read(data: &[u8], name: &str) -> Result<TextureDictionary> {
    let none = || format!("{name} has no textures of its own");
    match data.get(..4) {
        Some(b"RSC\x05") => super::gta4_dictionary(&Resource::from_rsc5(data)?, name).with_context(none),
        Some(b"RSC7") => {
            let res = Resource::from_rsc7(data)?;
            if super::is_particles(name) {
                return rage_formats::ypt::parse(&res)?.textures.with_context(none);
            }
            if super::gta5_model_ext(name).is_some() {
                return super::gta5_model_textures(&res, name).with_context(none);
            }
            Ok(rage_formats::ytd::parse(&res)?)
        }
        _ => match rage_rpf::rpf8::parse_resource_file(data) {
            Some(res) if super::gta5_model_ext(name).is_some() => super::rdr2_textures(&res, name).with_context(none),
            Some(res) => Ok(rage_formats::ytd::parse_rdr2(&res)?),
            None => crate::gta6::dictionary::read(data).with_context(|| format!("{name} is not a texture dictionary")),
        },
    }
}

/// The file `data` called `name` with `edits`.
pub fn edited(data: Vec<u8>, name: &str, edits: &[Edit]) -> Result<EditResult> {
    match data.get(..4) {
        Some(b"RSC\x05") => super::edit_gta4(&data, name, edits),
        Some(b"RSC7") => {
            let flags = |at: usize| data.get(at..at + 4).and_then(|b| b.try_into().ok()).map(u32::from_le_bytes);
            let flags = flags(8).zip(flags(12)).context("the file is cut off")?;
            super::edit_gta5(&Resource::from_rsc7(&data)?, flags, name, edits)
        }
        _ => match crate::rdr2::textures::edit_file(&data, name, edits)? {
            Some(result) => Ok(result),
            None => crate::gta6::dictionary::edit_file(data, name, edits),
        },
    }
}

/// Whether the file at `path` is a resource whose textures [`read`] looks for: by its first bytes, so that no
/// large file is read for it.
pub fn is_resource(path: &Path) -> bool {
    use std::io::Read;
    let mut magic = [0u8; 4];
    path.is_file()
        && std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut magic)).is_ok()
        && (matches!(&magic, b"RSC\x05" | b"RSC7") || u32::from_le_bytes(magic) == rage_rpf::rpf8::RSC8_MAGIC)
}

/// The bytes of the file at `path`. Pipes and devices, which may never end, are refused.
pub(crate) fn bytes(path: &Path) -> Result<Vec<u8>> {
    use std::io::Read;
    let meta = std::fs::metadata(path).with_context(|| format!("reading {}", path.display()))?;
    ensure!(meta.is_file(), "{} is not a file", path.display());
    ensure!(meta.len() <= super::MAX_LOOSE_BYTES, "{} is too large", path.display());
    let mut data = Vec::new();
    std::fs::File::open(path)?.take(super::MAX_LOOSE_BYTES).read_to_end(&mut data)?;
    Ok(data)
}

/// Where the content the file had before its first change is kept.
pub fn backup_of(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".bak");
    path.with_file_name(name)
}

/// Changes the textures of the file at `path`, which belongs to no game folder: there is no journal to undo it, so
/// the file as it was before its first change stays beside it ([`backup_of`]).
pub fn edit_on_disk(path: &Path, edits: &[Edit]) -> Result<EditResult> {
    let mut result = None;
    change_on_disk(path, |old| {
        let done = edited(old, &path.to_string_lossy(), edits)?;
        let file = done.file.clone();
        result = Some(done);
        Ok(file)
    })?;
    result.context("nothing was changed")
}

/// Writes what `change` makes of the content of the file at `path`, and keeps the first content beside it
/// ([`backup_of`]).
pub(crate) fn change_on_disk(path: &Path, change: impl FnOnce(Vec<u8>) -> Result<Vec<u8>>) -> Result<()> {
    let old = bytes(path)?;
    let backup = backup_of(path);
    let new = change(old.clone())?;
    if !backup.exists() {
        std::fs::write(&backup, old).with_context(|| format!("writing {}", backup.display()))?;
    }
    write(path, &new)
}

/// Writes a whole file in one step, so that a full disk leaves the old one.
fn write(path: &Path, data: &[u8]) -> Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".openrage-tmp");
    let tmp = path.with_file_name(name);
    let written = std::fs::write(&tmp, data).and_then(|()| std::fs::rename(&tmp, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written.with_context(|| format!("writing {}", path.display()))
}

/// Writes a new file, never over another.
pub fn write_new(path: &Path, data: &[u8]) -> Result<()> {
    if path.exists() {
        bail!("{} is there already", path.display());
    }
    write(path, data)
}
