//! Mods → GTA VI mods folder: handing the changed files on as a folder or a ZIP file, and installing such a pack
//! (see [`openrage_app::gta6::pack`]).

use openrage_app::gta6::pack;

use crate::*;

/// Asks where to and does it: `export-zip`, `export-folder`, `install-zip` or `install-folder`.
pub(crate) fn ask(ui: &AppWindow, action: &str) {
    let Some((what, kind)) = action.split_once('-') else { return };
    let (export, zip) = (what == "export", kind == "zip");
    if !export && !ui.get_edit_mode() {
        ui.set_status(told("Unlock editing first.").into());
        return;
    }
    let weak = ui.as_weak();
    let title = if export {
        crate::file_types::text("Export the mods folder")
    } else {
        crate::file_types::text("Install files into the mods folder")
    };
    std::thread::spawn(move || {
        let dialog = rfd::FileDialog::new().set_title(title);
        let path = match (export, zip) {
            (true, true) => dialog.set_file_name("gta6-mods.zip").add_filter("ZIP file", &["zip"]).save_file(),
            (false, true) => dialog.add_filter("ZIP file", &["zip"]).pick_file(),
            _ => dialog.pick_folder(),
        };
        let Some(path) = path else { return };
        let _ =
            weak.upgrade_in_event_loop(move |ui| if export { export_to(&ui, path, zip) } else { install(&ui, path) });
    });
}

/// Writes the pack in the background and says how that went.
pub(crate) fn export_to(ui: &AppWindow, path: PathBuf, zip: bool) {
    let Some(game_dir) = game_dir() else { return };
    // The save dialog of some desktops leaves the extension away.
    let path = if zip && path.extension().is_none() { path.with_extension("zip") } else { path };
    mods_ui::start_export(ui, mods_ui::main_only(), move || match pack::export(&game_dir, &path) {
        Ok(files) => format!("Exported {files} changed file(s) to {}", path.display()),
        Err(e) => format!("The mods folder was not exported: {e:#}"),
    });
}

/// Puts the files of a pack into the mods folder in the background, then lists the folder on show again.
pub(crate) fn install(ui: &AppWindow, path: PathBuf) {
    if mods_ui::refuse_while_writing(ui) {
        return;
    }
    let Some(game_dir) = game_dir() else { return };
    let current = with_app(|a| a.listing.as_ref().map(|l| l.vpath.clone())).unwrap_or_default();
    set_busy(ui, true, format!("Installing {}…", path.display()));
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let result = pack::install(&game_dir, &path);
        let _ = weak.upgrade_in_event_loop(move |ui| {
            set_busy(&ui, false, String::new());
            match result {
                Ok(files) => {
                    after_mods_change(&ui, &current);
                    let note = openrage_app::gta6::install::NOT_LOADED;
                    ui.set_status(told(format!("Put {files} file(s) into the mods folder — {note}")).into());
                }
                Err(e) => {
                    // Some files may be there already if writing failed on the way.
                    after_mods_change(&ui, &current);
                    show_error(&ui, format!("The pack was not installed: {e:#}"));
                }
            }
        });
    });
}
