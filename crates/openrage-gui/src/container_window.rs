//! Texture dictionaries and audio containers open in a window of their own (Settings → Behaviour), like in
//! OpenIV: a texture window and a small audio player. Without that setting they open as a list in the file list.

use crate::*;

thread_local! {
    /// Whether they open in their own window (`Config::own_windows`, default yes).
    static OWN: Cell<bool> = const { Cell::new(true) };
}

/// What kind of window a file opens in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Textures,
    Sounds,
}

pub(crate) fn enabled() -> bool {
    OWN.with(Cell::get)
}

pub(crate) fn set_enabled(on: bool) {
    OWN.with(|o| o.set(on));
}

/// The window an item of the file list can open in: texture dictionaries and audio containers that are in
/// the folder shown (search hits and changes jump to their place instead; removed files have nothing to show).
pub(crate) fn kind_of(item: &Item) -> Option<Kind> {
    if item.vpath.is_some() || item.mark == Some(Mark::Removed) {
        return None;
    }
    match item.kind {
        ItemKind::Resource if browser::is_texture_dict(&item.name) => Some(Kind::Textures),
        ItemKind::File if browser::is_audio(&item.name) => Some(Kind::Sounds),
        _ => None,
    }
}

/// What the context menu offers besides "Open" for a row: 0 nothing, 1 showing the contents in the file
/// list (it opens in a window), 2 opening it in a window (it opens as a list).
pub(crate) fn other_way(item: &Item) -> i32 {
    match kind_of(item) {
        None => 0,
        Some(_) if enabled() => 1,
        Some(_) => 2,
    }
}

/// Opens the file at `vpath` in its window.
pub(crate) fn open(ui: &AppWindow, vpath: &str, kind: Kind) {
    match kind {
        Kind::Textures => texture_window::open(ui, vpath),
        Kind::Sounds => sound_window::open(ui, vpath),
    }
}

/// Reads the file at `vpath` as it is listed when opened like a folder (off the UI thread).
pub(crate) fn list(vpath: &str) -> impl FnOnce() -> Result<Listing, String> + Send + 'static {
    let (game_dir, keys, overlay) = with_app(|a| (a.game_dir.clone(), a.keys.clone(), a.overlay));
    let vpath = vpath.to_owned();
    move || {
        let game_dir = game_dir.ok_or_else(|| "No game folder is open.".to_owned())?;
        browser::list(&game_dir, &vpath, keys, overlay).map(|(listing, _)| listing).map_err(|e| e.to_string())
    }
}

/// The file name of a virtual path without the folders.
pub(crate) fn file_name(vpath: &str) -> String {
    vpath.rsplit('/').next().unwrap_or(vpath).to_owned()
}

/// The file name without its extension, for the folder and files an export writes.
pub(crate) fn stem(vpath: &str) -> String {
    let name = file_name(vpath);
    match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem.to_owned(),
        _ => name,
    }
}

pub(crate) fn set_theme(mode: i32) {
    texture_window::set_theme(mode);
    sound_window::set_theme(mode);
}

pub(crate) fn set_accent() {
    texture_window::set_accent();
    sound_window::set_accent();
}

#[cfg(test)]
mod tests;
