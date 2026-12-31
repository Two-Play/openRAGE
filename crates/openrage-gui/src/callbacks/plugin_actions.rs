//! What the plugin settings and the folder buttons do.

use crate::*;

/// Turns a plugin on or off.
pub(super) fn toggle_plugin(ui: &AppWindow, id: &str, on: bool) {
    let result = with_app(|a| plugins::set_enabled(&mut a.cfg, id, on));
    if let Err(e) = result.and_then(|()| try_save_settings(ui)) {
        show_error(ui, format!("Cannot change plugin {id}: {e:#}"));
    }
    after_plugins_change(ui);
}

/// Reads the plugins again.
pub(super) fn reload_plugins(ui: &AppWindow) {
    read_plugins(ui);
    ui.set_status(told("Plugins reloaded").into());
}

/// Reads the plugins with the current choices and shows what came of it.
pub(super) fn read_plugins(ui: &AppWindow) {
    with_app(|a| plugins::reload(&a.cfg));
    after_plugins_change(ui);
}

/// Asks for a plugin package (in the background) and offers to install it.
pub(super) fn pick_plugin_package(w: Weak<AppWindow>) {
    let title = crate::file_types::text("Install a plugin");
    std::thread::spawn(move || {
        let Some(path) = rfd::FileDialog::new().set_title(title).add_filter("OpenRAGE plugin", &["orp"]).pick_file()
        else {
            return;
        };
        let _ = w.upgrade_in_event_loop(move |ui| offer_plugin_package(&ui, path));
    });
}

/// Installs the offered plugin package.
pub(super) fn confirm_plugin_package(ui: &AppWindow) {
    ui.set_plugin_pkg_visible(false);
    let Some(package) = with_app(|a| a.plugin_package.take()) else { return };
    let name = format!("{} {}", package.manifest.name, package.manifest.version);
    let result = with_app(|a| plugins::install(&a.cfg, &package));
    after_plugins_change(ui);
    ui.set_status(
        told(match result {
            Ok(_) if plugins::is_enabled(&package.manifest.id) => {
                format!("Installed {name}; it is on.")
            }
            Ok(_) => format!("Installed {name}. Turn it on in Settings → Plugins."),
            Err(e) => format!("Installing {name} failed: {e:#}"),
        })
        .into(),
    );
}

/// Removes a plugin.
pub(super) fn uninstall_plugin(ui: &AppWindow, id: &str) {
    let result = with_app(|a| plugins::uninstall(&mut a.cfg, id)).and_then(|()| try_save_settings(ui));
    after_plugins_change(ui);
    ui.set_status(
        told(match result {
            Ok(()) => format!("Uninstalled {id}."),
            Err(e) => format!("Cannot uninstall {id}: {e:#}"),
        })
        .into(),
    );
}

/// Opens the user's plugin folder, creating it first.
pub(super) fn open_plugin_folder(ui: &AppWindow) {
    let Some(dir) = plugins::user_folder() else { return };
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return show_error(ui, format!("Cannot create {}: {e}", dir.display()));
    }
    if let Err(e) = file_manager::open(&dir) {
        show_error(ui, e);
    }
}

/// Help → Open log: the log file in the program the system has for it.
pub(super) fn open_log(ui: &AppWindow) {
    let Some(file) = crate::logging::file() else {
        return show_error(ui, "There is no log file on this system.".into());
    };
    if let Err(e) = file_manager::open_file(&file) {
        show_error(ui, e);
    }
}

/// Help → Show log folder: the folder of the log files in the file manager.
pub(super) fn open_log_folder(ui: &AppWindow) {
    let Some(dir) = openrage_app::paths::log_dir() else {
        return show_error(ui, "There is no log folder on this system.".into());
    };
    if let Err(e) = file_manager::open(&dir) {
        show_error(ui, e);
    }
}

/// Opens the game folder in the file manager.
pub(super) fn open_game_folder(ui: &AppWindow) {
    match with_app(|a| a.game_dir.clone()) {
        Some(dir) => {
            if let Err(e) = file_manager::open(&dir) {
                show_error(ui, e);
            }
        }
        None => ui.set_status(told("Open a game first.").into()),
    }
}
