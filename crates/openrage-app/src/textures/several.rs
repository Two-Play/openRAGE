//! Many pictures into a dictionary at once, each for the texture named like its file; and the file names a
//! dictionary is exported with, so that a folder of exported textures goes back into it.

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use rage_formats::openformats::name_of_file_stem;
use rage_formats::ytd::TextureDictionary;
use rage_formats::ytd_write::Edit;

use super::{ImportOptions, texture_for_dictionary};

/// The name of the file a texture is exported to. Characters no file name can have become `%` and their hex code.
pub fn export_name(texture: &str, extension: &str) -> String {
    use std::fmt::Write;
    let mut name = String::with_capacity(texture.len() + 4);
    for c in texture.chars() {
        if c.is_control() || "/\\:*?\"<>|%".contains(c) {
            let mut utf8 = [0; 4];
            for b in c.encode_utf8(&mut utf8).bytes() {
                let _ = write!(name, "%{b:02x}");
            }
        } else {
            name.push(c);
        }
    }
    if name.is_empty() {
        name.push_str("unnamed");
    }
    format!("{name}.{extension}")
}

/// What to know before the texture `name` gets another name.
pub fn rename_note(name: &str) -> String {
    format!(
        "Models refer to textures by name: those that use {name} still look for that name and are drawn without the \
         texture until they are changed too."
    )
}

/// The name of the texture that `file` is for: that of the dictionary's texture named like the file, else the
/// file's own name.
fn texture_name(dict: Option<&TextureDictionary>, file: &Path) -> Result<String> {
    let stem = super::folder::texture_name(file)?;
    let known = |name: &str| {
        dict.and_then(|d| d.textures.iter().find(|t| t.name.eq_ignore_ascii_case(name))).map(|t| t.name.clone())
    };
    let decoded = name_of_file_stem(&stem);
    Ok(known(&stem).or_else(|| known(&decoded)).unwrap_or(decoded))
}

/// What [`edits_from_files`] made of the files.
#[derive(Debug, Clone, Default)]
pub struct Several {
    pub edits: Vec<Edit>,
    /// The textures that get other pixels, and those that are new.
    pub replaced: Vec<String>,
    pub added: Vec<String>,
}

/// The pictures and DDS files among `paths` (those of a folder, not of its subfolders) as textures for `dict`:
/// each replaces the texture named like it, or is added under its name. `gta6`: for a dictionary of GTA VI, where
/// textures can only be replaced.
pub fn edits_from_files(
    dict: Option<&TextureDictionary>,
    paths: &[PathBuf],
    options: &ImportOptions,
    gta6: bool,
) -> Result<Several> {
    let mut files = Vec::new();
    for path in paths {
        if path.is_dir() {
            files.extend(super::folder::picture_files(path)?);
        } else {
            files.push(path.clone());
        }
    }
    if files.is_empty() {
        bail!("no pictures there ({})", super::PICTURE_EXTENSIONS.join(", "));
    }
    let mut made = Several::default();
    let mut names: Vec<(String, &Path)> = Vec::new();
    for file in &files {
        let name = texture_name(dict, file)?;
        if let Some((_, other)) = names.iter().find(|(n, _)| n.eq_ignore_ascii_case(&name)) {
            bail!("{} and {} are both for the texture {name}", other.display(), file.display());
        }
        names.push((name, file));
    }
    for (name, file) in names {
        let old = dict.and_then(|d| d.textures.iter().find(|t| t.name.eq_ignore_ascii_case(&name)));
        let texture = if gta6 {
            crate::gta6::dictionary::texture_from_file(old, &name, file, options)?
        } else {
            texture_for_dictionary(dict, &name, file, options)?
        };
        made.edits.push(Edit::Set(texture));
        if old.is_some() { &mut made.replaced } else { &mut made.added }.push(name);
    }
    Ok(made)
}
