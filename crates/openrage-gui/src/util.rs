//! Small helpers shared by the UI modules.

use crate::*;

thread_local! {
    // Kept alive: on X11 the clipboard content disappears with its owner.
    static CLIPBOARD: RefCell<Option<arboard::Clipboard>> = const { RefCell::new(None) };
}

pub(crate) fn copy_to_clipboard(text: &str) -> Result<(), arboard::Error> {
    with_clipboard(|c| c.set_text(text))?
}

/// Runs `f` with the system's clipboard, which is opened on first use.
pub(crate) fn with_clipboard<R>(f: impl FnOnce(&mut arboard::Clipboard) -> R) -> Result<R, arboard::Error> {
    CLIPBOARD.with(|c| {
        let mut c = c.borrow_mut();
        let clipboard = match c.take() {
            Some(clipboard) => clipboard,
            None => arboard::Clipboard::new()?,
        };
        Ok(f(c.insert(clipboard)))
    })
}

pub(crate) fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// The platform's fixed-width font family.
pub(crate) fn mono_font() -> String {
    if cfg!(windows) {
        return "Consolas".into();
    }
    if cfg!(target_os = "macos") {
        return "Menlo".into();
    }
    std::process::Command::new("fc-match")
        .args(["-f", "%{family[0]}", "monospace"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "DejaVu Sans Mono".into())
}

/// `13379` → `13,379`.
pub(crate) fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Decoded RGBA image: (width, height, pixels).
pub(crate) type Rgba = (u32, u32, Vec<u8>);

/// Metadata shown as a key/value table; an empty key is a note spanning the row.
pub(crate) type Meta = Vec<(String, String)>;

pub(crate) fn kv(key: &str, value: impl ToString) -> (String, String) {
    (key.to_owned(), value.to_string())
}

pub(crate) fn note(text: impl ToString) -> (String, String) {
    (String::new(), text.to_string())
}

/// The configured game folder.
pub(crate) fn game_dir() -> Option<std::path::PathBuf> {
    with_app(|a| a.game_dir.clone())
}

/// Shows an error in the status bar: in the error colour for as long as it is
/// the status, with the whole text in a tooltip (long messages are cut off).
/// The status bar forgets it with the next status, so it is logged too.
pub(crate) fn show_error(ui: &AppWindow, msg: String) {
    log::error!("{msg}");
    let msg = SharedString::from(told(&msg));
    ui.set_status_error(msg.clone());
    ui.set_status(msg);
}

/// Like [`show_error`], for what was done but is worth a look.
pub(crate) fn show_warning(ui: &AppWindow, msg: String) {
    log::warn!("{msg}");
    let msg = SharedString::from(told(&msg));
    ui.set_status_warning(msg.clone());
    ui.set_status(msg);
}

/// Shows the main window and brings it in front of the viewer and texture windows (a window that is already
/// shown stays behind them otherwise).
pub(crate) fn bring_to_front(ui: &AppWindow) {
    use slint::winit_030::WinitWindowAccessor;
    let _ = ui.show();
    ui.window().with_winit_window(|w| w.focus_window());
}

/// Logs that a background job failed and returns the text for the status bar.
pub(crate) fn failed(msg: String) -> String {
    log::error!("{msg}");
    msg
}

/// Saves the settings; a failure shows in the status bar.
pub(crate) fn save_settings(ui: &AppWindow) {
    if let Err(e) = try_save_settings(ui) {
        show_error(ui, format!("Could not save the settings: {e:#}"));
    }
}

/// [`save_settings`] for a caller that reports the failure itself, e.g. after work that writes the status bar.
/// What the save took over from the file (the command line or a second window wrote it) is shown anew.
/// Tests keep their settings in memory, so that running them never touches those of whoever runs them.
pub(crate) fn try_save_settings(ui: &AppWindow) -> anyhow::Result<()> {
    if cfg!(test) {
        return Ok(());
    }
    // The refresh borrows the app state itself, so it comes after the save.
    let taken = with_app(|a| a.cfg.save_merged())?;
    refresh_taken(ui, &taken);
    Ok(())
}

thread_local! {
    /// The main window, for the savers that have no handle of it.
    static MAIN: std::cell::RefCell<Option<Weak<AppWindow>>> = const { std::cell::RefCell::new(None) };
}

pub(crate) fn remember_main_window(ui: &AppWindow) {
    MAIN.with(|m| *m.borrow_mut() = Some(ui.as_weak()));
}

/// [`save_settings`] from a window that only remembers something of its own (the viewer's look, the folded
/// navigation bar): a failure is only logged.
pub(crate) fn save_settings_quietly() {
    if cfg!(test) {
        return;
    }
    match with_app(|a| a.cfg.save_merged()) {
        Ok(taken) => {
            if let Some(ui) = MAIN.with(|m| m.borrow().as_ref().and_then(Weak::upgrade)) {
                refresh_taken(&ui, &taken);
            }
        }
        Err(e) => log::warn!("Could not save the settings: {e:#}"),
    }
}

/// Shows anew what derives from the settings in `taken`. Sets the window's properties only: invoking the
/// change callbacks would save again. The open game stays open even when another one was opened elsewhere;
/// windows that read their options when they open (viewer, sound) keep the ones they have.
pub(crate) fn refresh_taken(ui: &AppWindow, taken: &openrage_app::config::Taken) {
    if taken.is_empty() {
        return;
    }
    refresh_look(ui, taken);
    refresh_switches(ui, taken);
    refresh_lists(ui, taken);
}

/// Appearance and behaviour switches, the same way as at start.
fn refresh_look(ui: &AppWindow, taken: &openrage_app::config::Taken) {
    let any = |fields: &[&str]| fields.iter().any(|f| taken.has(f));
    const APPLIED_AT_START: [&str; 14] = [
        "ui_language",
        "theme",
        "accent",
        "text_size",
        "icon_style",
        "reduce_motion",
        "file_view",
        "group_by",
        "history_window",
        "own_windows",
        "preview_pane",
        "keep_originals",
        "x11_for_drops",
        "drop_hint_off",
    ];
    if any(&APPLIED_AT_START) {
        apply_settings(ui);
    }
    if taken.has("theme") {
        callbacks::theme_windows(ui.get_theme_mode());
    }
    if any(&["accent", "text_size", "icon_style", "reduce_motion"]) {
        callbacks::accent_windows();
    }
    if any(&["group_by", "own_windows"]) {
        refresh_files(ui, None);
    }
}

/// Switches of the settings pages that are not applied at start, the log level and the name list.
fn refresh_switches(ui: &AppWindow, taken: &openrage_app::config::Taken) {
    ui.set_nav_collapsed(with_app(|a| a.cfg.nav_collapsed.unwrap_or(false)));
    ui.set_update_check(with_app(|a| a.cfg.update_check.unwrap_or(true)));
    ui.set_update_prereleases(with_app(|a| a.cfg.update_prereleases.unwrap_or(false)));
    ui.set_tours_auto(with_app(|a| !a.cfg.tours_off.unwrap_or(false)));
    if taken.has("log_level") {
        let level = with_app(|a| logging::level_index(a.cfg.log_level.as_deref()));
        if let Some((level, _)) = logging::LEVELS.get(level) {
            logging::set_level(*level);
        }
        ui.set_log_level_index(level as i32);
    }
    if taken.has("gta6_names") {
        let list = with_app(|a| openrage_app::gta6::names::list_path(&a.cfg));
        if let Err(e) = openrage_app::gta6::names::use_list(list.as_deref()) {
            log::warn!("GTA VI name list: {e:#}");
        }
        names_ui::show(ui, None);
    }
}

/// What is listed from the settings: tours, games, favourites, plugins, write targets and hints.
fn refresh_lists(ui: &AppWindow, taken: &openrage_app::config::Taken) {
    let any = |fields: &[&str]| fields.iter().any(|f| taken.has(f));
    if taken.has("tours_seen") {
        tour::show_rows(ui);
    }
    if any(&["games", "game_dir", "default_game"]) {
        refresh_games(ui);
    }
    if taken.has("favourites") {
        favourites_ui::show(ui);
    }
    if taken.has("plugins") {
        callbacks::plugins_taken(ui);
    }
    if taken.has("write_in_game") {
        archive_ops::show_write_target(ui);
        history::refresh(ui);
    }
    if any(&["asi_hint_off", "mod_loader_hint_off"]) {
        asi_ui::refresh_asi(ui);
    }
}

/// Marks a task as running (or done) that cannot stop halfway: the status bar
/// shows a spinner but no Cancel button.
pub(crate) fn set_busy(ui: &AppWindow, busy: bool, status: String) {
    with_app(|a| a.busy = busy);
    ui.set_busy(busy);
    if !busy {
        copy_notice::hide(ui);
    }
    ui.set_cancellable(false);
    ui.set_status(told(&status).into());
    history::show_busy(ui);
}

/// Marks a task as running that watches `App::cancel`: the status bar offers Cancel.
pub(crate) fn set_busy_cancellable(ui: &AppWindow, status: String) {
    set_busy(ui, true, status);
    ui.set_cancellable(true);
}

#[cfg(test)]
pub(crate) mod test_support;
#[cfg(test)]
mod tests;
