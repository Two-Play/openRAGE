//! The steps of changing a texture of the open dictionary: what is open, the change the user picks, and the
//! window after the dictionary was written.

use super::TextureAction;
use crate::*;
use rage_formats::ytd_write::{Edit, EditResult};

/// Whether the open texture list can only be viewed (particle dictionaries).
pub(super) fn read_only_textures() -> bool {
    with_app(|a| matches!(a.listing.as_ref().map(|l| &l.location), Some(Location::Textures { read_only: true, .. })))
}

/// The open dictionary: the game folder, the keys, its path and the name of the selected texture.
pub(super) type OpenDictionary = (PathBuf, Option<Arc<GtaVKeys>>, String, Option<String>);

/// The dictionary on show, if a texture list of a game is open.
pub(super) fn open_dictionary() -> Option<OpenDictionary> {
    with_app(|a| {
        let l = a.listing.as_ref()?;
        if !matches!(l.location, Location::Textures { .. }) {
            return None;
        }
        let selected = a.selected.map(|s| l.items[s].name.clone());
        Some((a.game_dir.clone()?, a.keys.clone(), l.vpath.clone(), selected))
    })
}

/// The change to make: removal of the selected texture, or a DDS file the user picks; `None` when the pick is
/// cancelled or the file cannot be read, which is then shown in the status line.
pub(super) fn pick_edit(
    action: TextureAction,
    selected: &Option<String>,
    weak: &slint::Weak<AppWindow>,
) -> Option<Edit> {
    if action == TextureAction::Remove {
        return Some(Edit::Remove(selected.clone().unwrap_or_default()));
    }
    let title = if action == TextureAction::Replace { "Replace texture with DDS" } else { "Add texture from DDS" };
    let file = rfd::FileDialog::new().set_title(title).add_filter("DDS texture", &["dds"]).pick_file()?;
    let name = match action {
        TextureAction::Replace => selected.clone().unwrap_or_default(),
        _ => file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
    };
    match openrage_app::textures::texture_from_dds(&name, &file) {
        Ok(t) => Some(Edit::Set(t)),
        Err(e) => {
            let msg = format!("{e:#}");
            let _ = weak.upgrade_in_event_loop(move |ui| ui.set_status(msg.into()));
            None
        }
    }
}

/// The status line after writing the dictionary.
fn written_message(result: &anyhow::Result<(EditResult, PathBuf)>, started: Instant) -> String {
    match result {
        Ok((r, path)) => format!(
            "{} — written to {} in {:.1}s",
            if r.in_place { "Texture replaced in place" } else { "Dictionary rebuilt" },
            path.display(),
            started.elapsed().as_secs_f32()
        ),
        Err(e) => format!("Could not change the dictionary: {e:#}"),
    }
}

/// Ends the busy state and, when the dictionary was written, shows the game with its mods at the dictionary.
pub(super) fn show_written(
    ui: &AppWindow,
    result: &anyhow::Result<(EditResult, PathBuf)>,
    started: Instant,
    ytd: &str,
) {
    let msg = written_message(result, started);
    set_busy(ui, false, String::new());
    if result.is_ok() {
        // The change lives in the mods folder: show the game as it sees itself.
        with_app(|a| a.overlay = true);
        ui.set_mods_available(true);
        ui.set_mods_overlay(true);
        rebuild_tree(ui);
        navigate(ui, ytd, false);
        refresh_undo(ui);
    }
    ui.set_status(msg.into());
}
