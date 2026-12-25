//! A new Red Dead Redemption 2 texture dictionary made from a folder of pictures.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use rage_formats::texture::Texture;
use rage_formats::ytd_rdr2;

use super::{ImportOptions, texture_from_file};

/// The extensions of the files a dictionary can be made from (pictures, and DDS files taken as they are).
pub const PICTURE_EXTENSIONS: [&str; 7] = ["png", "jpg", "jpeg", "tga", "bmp", "webp", "dds"];

/// A new dictionary: the `RSC8` file and its textures, in the order of their file names.
pub struct NewDictionary {
    pub file: Vec<u8>,
    pub textures: Vec<Texture>,
}

/// The pictures and DDS files of `folder` (not its subfolders), by file name.
fn picture_files(folder: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(folder).with_context(|| format!("reading {}", folder.display()))? {
        let path = entry?.path();
        let wanted = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| PICTURE_EXTENSIONS.iter().any(|known| known.eq_ignore_ascii_case(e)));
        if path.is_file() && wanted {
            files.push(path);
        }
    }
    files.sort_by_key(|p| p.file_name().map(|n| n.to_ascii_lowercase()));
    Ok(files)
}

/// The texture name a file gives: its name without the extension.
fn texture_name(path: &Path) -> Result<String> {
    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    if name.is_empty() || name.contains('\0') {
        bail!("{}: cannot be a texture name", path.display());
    }
    Ok(name)
}

/// Makes a Red Dead Redemption 2 texture dictionary (`.ytd`, an `RSC8` file) with one texture for each picture or
/// DDS file of `folder`, named after the file. Pictures are made into textures as `options` say; a DDS file is
/// used as it is.
pub fn new_rdr2_dictionary(folder: &Path, options: &ImportOptions) -> Result<NewDictionary> {
    let mut textures: Vec<Texture> = Vec::new();
    for path in picture_files(folder)? {
        let name = texture_name(&path)?;
        if let Some(same) = textures.iter().find(|t| t.name.eq_ignore_ascii_case(&name)) {
            bail!("{}: the texture {} is already made from another file", path.display(), same.name);
        }
        textures.push(texture_from_file(&name, &path, options, None)?);
    }
    if textures.is_empty() {
        bail!("{} holds no pictures ({})", folder.display(), PICTURE_EXTENSIONS.join(", "));
    }
    let res = ytd_rdr2::create(&textures)?;
    // The game's dictionaries all have this header: nothing compressed, resource version 2.
    let header = [rage_rpf::rpf8::RSC8_MAGIC, 0x1F02, 0, 2].map(u32::to_le_bytes).concat();
    Ok(NewDictionary { file: crate::rdr2::textures::with_pages(&header, &res), textures })
}
