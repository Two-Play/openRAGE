//! File-type icons and human-readable type names.

use openrage_app::formats::Preview;
use slint::Color;

use crate::browser::ItemKind;
use crate::file_types::{self, text, text_with};

const fn rgb(hex: u32) -> Color {
    Color::from_rgb_u8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// Tint for generic items.
pub const NEUTRAL: Color = rgb(0x7C8592);

/// Icon (a name known to the UI's `Icons.get`) and tint for a file, so
/// formats can be told apart at a glance. The tints are mid-tone colors that
/// stay readable on light and dark backgrounds.
pub fn icon(name: &str, kind: ItemKind) -> (&'static str, Color) {
    match kind {
        ItemKind::Dir => {
            let icon = folder_icon(name);
            return (icon, folder_tint(icon));
        }
        ItemKind::Archive => return ("archive", rgb(0xD9822B)),
        ItemKind::Texture => return ("texture", rgb(0x9061D8)),
        ItemKind::Sound => return ("audio", rgb(0xDB4F8A)),
        _ => {}
    }
    if let Some(row) = file_types::row(name) {
        let icon = row.kind.category.icon();
        return (icon, tint(icon));
    }
    match crate::plugins::file_type(name) {
        Some((_, category)) => category_icon(&category),
        None => ("file", NEUTRAL),
    }
}

/// Tint of folders.
const FOLDER: Color = rgb(0xC7962C);

/// Folders that hold one kind of thing in the games: their names (lower case) and icon.
const SPECIAL_FOLDERS: &[(&[&str], &str)] = &[
    (&["models", "vehicles", "peds", "props"], "folder-models"),
    (&["maps", "levels", "map", "world"], "folder-maps"),
    (&["audio", "sfx", "sounds", "sound", "music"], "folder-sounds"),
    (&["movies", "movie", "videos", "cutscene", "cutscenes"], "folder-movies"),
    (&["text", "lang", "language", "languages"], "folder-text"),
    (&["data", "metadata"], "folder-data"),
    (&["config", "settings"], "folder-config"),
    (&["textures", "images", "screenshots"], "folder-images"),
    (&["update", "updates", "patch", "dlcpacks", "dlc"], "folder-update"),
    (&["temp", "tmp", "cache"], "folder-temp"),
    (&["profiles", "profile", "user", "savegames", "saves"], "folder-user"),
    (&["mods", "plugins"], "folder-mods"),
    (&["x64"], "folder-x64"),
];

/// The folders that matter most when modding have a colour of their own, to be found at a glance: the mods
/// folder, the updates and the game's own archives.
fn folder_tint(icon: &str) -> Color {
    match icon {
        "folder-mods" => rgb(0x8B5CD6),
        "folder-update" => rgb(0x3B82F6),
        "folder-x64" => rgb(0x2F9A5E),
        _ => FOLDER,
    }
}

/// The icon of a folder: its own for the folders of `SPECIAL_FOLDERS`, the plain one otherwise.
fn folder_icon(name: &str) -> &'static str {
    let name = name.to_ascii_lowercase();
    SPECIAL_FOLDERS.iter().find(|(names, _)| names.contains(&name.as_str())).map_or("folder", |&(_, icon)| icon)
}

/// The colour of what a file is about, by its icon.
pub(crate) fn tint(icon: &str) -> Color {
    match icon {
        "archive" | "package" => rgb(0xD9822B),
        "texture" | "image" => rgb(0x9061D8),
        "model" | "fragment" | "xml" => rgb(0x3B82F6),
        "particles" => rgb(0xE0679B),
        "collision" | "path" => rgb(0x14A08F),
        "map" | "terrain" | "table" | "data" => rgb(0x2FA866),
        "anim" | "video" | "audio" => rgb(0xDB4F8A),
        "script" => rgb(0xE05252),
        "lang" => rgb(0x5B76DE),
        _ => NEUTRAL,
    }
}

/// Icon and tint of a plugin's file-type category (`plugin.toml`).
fn category_icon(category: &str) -> (&'static str, Color) {
    const CATEGORIES: [&str; 12] =
        ["texture", "image", "video", "model", "map", "data", "text", "lang", "audio", "anim", "script", "package"];
    let icon = CATEGORIES.into_iter().find(|c| *c == category).unwrap_or("file");
    (icon, tint(icon))
}

/// Whether OpenRAGE itself shows more than the bytes of this file type (plugins only fill the gaps).
pub fn is_shown(name: &str) -> bool {
    file_types::row(name).is_some_and(|r| r.preview != Preview::Bytes)
}

/// Descriptive type column text, in the window's language.
pub fn type_name(name: &str, kind: ItemKind) -> String {
    if let Some(name) = name_and_meaning(name, kind).map(|(name, _)| name) {
        return text(name);
    }
    if let Some((plugin_name, _)) = crate::plugins::file_type(name) {
        return plugin_name;
    }
    match name.rsplit_once('.') {
        Some((_, ext)) if !ext.is_empty() => text_with("{} file", &ext.to_ascii_uppercase()),
        _ => text("File"),
    }
}

/// Name and meaning (one sentence) of what is listed, as `FileTexts` has them.
fn name_and_meaning(name: &str, kind: ItemKind) -> Option<(&'static str, &'static str)> {
    Some(match kind {
        ItemKind::Dir => ("Folder", "A folder"),
        ItemKind::Archive => ("Archive", "An archive that holds files; opens like a folder"),
        ItemKind::Texture => ("Texture", "A texture of the opened texture dictionary"),
        ItemKind::Sound => ("Sound", "A sound of the opened audio container"),
        _ => file_types::row(name).map(|r| (r.kind.name, r.kind.meaning))?,
    })
}

/// One sentence about a file type OpenRAGE knows, in the window's language ("" if it does not).
pub(crate) fn type_meaning(name: &str, kind: ItemKind) -> String {
    name_and_meaning(name, kind).map(|(_, meaning)| text(meaning)).unwrap_or_default()
}

#[cfg(test)]
mod tests;
