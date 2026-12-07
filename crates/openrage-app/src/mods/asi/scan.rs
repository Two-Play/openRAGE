//! What lies in a GTA V folder for the ASI page: loaders, Script Hook V and
//! `.asi` files, enabled or put aside.

use std::fs;
use std::path::Path;

use anyhow::Result;

use super::{AsiMod, Loader, identify_loader, is_loader_name};

/// The ASI files of a game folder, in the order they were found.
#[derive(Default)]
pub(super) struct Found {
    pub loaders: Vec<Loader>,
    pub mods: Vec<AsiMod>,
    pub script_hook: bool,
}

/// The files directly in the game folder.
pub(super) fn game_folder(game_dir: &Path) -> Result<Found> {
    let mut found = Found::default();
    for entry in fs::read_dir(game_dir)?.flatten() {
        add_entry(&mut found, &entry);
    }
    Ok(found)
}

fn add_entry(found: &mut Found, entry: &fs::DirEntry) {
    let name = entry.file_name().to_string_lossy().into_owned();
    let lower = name.to_ascii_lowercase();
    let Ok(meta) = entry.metadata() else { return };
    if !meta.is_file() {
        return;
    }
    if lower == "scripthookv.dll" {
        found.script_hook = true;
    } else if lower.ends_with(".asi") {
        found.mods.push(AsiMod { name, enabled: true, size: meta.len() });
    } else if let Some(loader) = loader_file(&name, &lower, meta.len(), entry) {
        found.loaders.push(loader);
    }
}

/// The loader a DLL is, if it has a loader's name, is not too large to read and says it is one.
fn loader_file(name: &str, lower: &str, len: u64, entry: &fs::DirEntry) -> Option<Loader> {
    if !(lower.ends_with(".dll") && is_loader_name(lower) && len < 16 << 20) {
        return None;
    }
    let data = fs::read(entry.path()).ok()?;
    identify_loader(name, &data)
}

/// Adds the `.asi` files put aside in `dir` (disabled).
pub(super) fn disabled(dir: &Path, mods: &mut Vec<AsiMod>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.to_ascii_lowercase().ends_with(".asi")
            && let Ok(meta) = entry.metadata()
        {
            mods.push(AsiMod { name, enabled: false, size: meta.len() });
        }
    }
}
