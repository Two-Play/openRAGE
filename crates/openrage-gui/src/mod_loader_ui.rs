//! The hint above the file list for a GTA V with a `mods` folder the game does not load, and the download of
//! what is missing (see `openrage_app::mod_loader`).

use std::path::Path;

use openrage_app::mod_loader::{self, Missing};

use crate::*;

/// What the open game lacks to load its mods folder, unless the hint was dismissed for it.
fn missing() -> Option<(PathBuf, Missing)> {
    let game = with_app(|a| a.game_dir.clone().filter(|g| !a.cfg.mod_loader_hint_off.contains(g)))?;
    let missing = mod_loader::missing(&game)?;
    Some((game, missing))
}

/// Shows or hides the hint (after the game or its files changed).
pub(crate) fn refresh(ui: &AppWindow) {
    ui.set_mod_loader_hint(told(missing().map(|(_, m)| m.hint()).unwrap_or_default()).into());
}

/// The status line while a file is downloaded.
fn progress_text(what: &str, done: u64, total: Option<u64>) -> String {
    match total.filter(|t| *t > 0) {
        Some(total) => format!("Downloading {what} … {} %", done * 100 / total),
        None => format!("Downloading {what} … {} KB", done / 1024),
    }
}

/// Downloads what is missing in the background and puts it into the game folder.
fn install(ui: &AppWindow) {
    let Some((game, missing)) = missing() else { return };
    // The hint stays clickable while another task writes into the game folder.
    if mods_ui::refuse_while_writing(ui) {
        return;
    }
    ui.set_mod_loader_busy(true);
    // Busy until `finish`: the download ends in a write that no other writer may run beside.
    set_busy(ui, true, "Downloading what loads the mods folder …".into());
    let w = ui.as_weak();
    std::thread::spawn(move || {
        let mut shown = String::new();
        let mut progress = |what: &str, done: u64, total: Option<u64>| {
            let text = progress_text(what, done, total);
            if text != shown {
                shown.clone_from(&text);
                let _ = w.upgrade_in_event_loop(move |ui| ui.set_status(told(text).into()));
            }
        };
        let result = mod_loader::install(&game, missing, &mut progress);
        let _ = w.upgrade_in_event_loop(move |ui| finish(&ui, &game, result));
    });
}

/// Says how the installation ended; the hints and the undo button follow.
pub(crate) fn finish(ui: &AppWindow, game: &Path, result: anyhow::Result<Vec<String>>) {
    ui.set_mod_loader_busy(false);
    // Before the status below: this clears it.
    set_busy(ui, false, String::new());
    match result {
        Ok(files) if files.is_empty() => ui.set_status(told("Nothing was missing any more.").into()),
        Ok(files) => ui.set_status(
            told(format!(
                "Installed {} in {} (undo removes it). The game loads the mods folder now.",
                files.join(" and "),
                game.display()
            ))
            .into(),
        ),
        Err(e) => show_error(ui, format!("Could not install what loads the mods folder: {e:#}")),
    }
    refresh_undo(ui);
    // Under Proton the new loader may need its setting: that hint shows now.
    refresh_asi(ui);
}

fn dismiss(ui: &AppWindow) {
    let Some(game) = with_app(|a| a.game_dir.clone()) else { return };
    with_app(|a| {
        if !a.cfg.mod_loader_hint_off.contains(&game) {
            a.cfg.mod_loader_hint_off.push(game.clone());
        }
        openrage_app::choose_item!(a.cfg, mod_loader_hint_off, game);
    });
    save_settings(ui);
    refresh(ui);
}

pub(crate) fn wire(ui: &AppWindow) {
    let w = ui.as_weak();
    ui.on_mod_loader_install(move || with_ui(&w, install));
    let w = ui.as_weak();
    ui.on_mod_loader_dismiss(move || with_ui(&w, dismiss));
}

#[cfg(test)]
mod tests;
