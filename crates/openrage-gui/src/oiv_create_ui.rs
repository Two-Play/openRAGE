//! File → Create OIV package…: a wizard that makes an OpenIV package (`.oiv`)
//! from the changes of the mods folder or from a folder laid out like the game
//! (source, changes, details, summary). As in the DLC pack wizard
//! (`dlc_pack_ui.rs`), the steps and what each allows live in [`Wizard`]
//! (plain Rust, tested without a window) and `oiv_create.slint` only shows its
//! [`view`]; the wizard has a window of its own. Looking for the changes, putting the package together and saving
//! it run in the background.
//!
//! [`Details`] (what a package says about itself) is shared with the DLC pack
//! wizard, which can save a pack as a package too.

mod details;
mod wizard;

use std::cell::RefCell;

use openrage_app::oiv::export::mod_changes;

pub(crate) use self::details::*;
pub(crate) use self::wizard::*;
use crate::*;

thread_local! {
    /// The open wizard.
    static WIZARD: RefCell<Option<Wizard>> = const { RefCell::new(None) };
    /// The wizard's window, kept for the next time once it was opened.
    static WINDOW: RefCell<Option<OivCreateWindow>> = const { RefCell::new(None) };
}

fn with_wizard<R>(f: impl FnOnce(&mut Wizard) -> R) -> Option<R> {
    WIZARD.with(|w| w.borrow_mut().as_mut().map(f))
}

/// The wizard's window, if it was opened.
pub(crate) fn window() -> Option<OivCreateWindow> {
    WINDOW.with(|w| w.borrow().as_ref().map(ComponentHandle::clone_strong))
}

/// Whether the wizard is open (and its window shown).
pub(crate) fn is_open() -> bool {
    with_wizard(|_| ()).is_some() && window().is_some_and(|w| w.window().is_visible())
}

/// Shows the wizard's state in its window.
fn refresh() {
    if let (Some(v), Some(win)) = (with_wizard(|w| view(w)), window()) {
        win.set_view(v);
    }
}

/// File → Create OIV package…: opens the wizard at its first step in its window,
/// or brings an open wizard to the front.
pub(crate) fn open(ui: &AppWindow) {
    if is_open() {
        if let Some(win) = window() {
            let _ = win.show();
        }
        return;
    }
    if with_app(|a| a.busy) {
        return;
    }
    let win = match window() {
        Some(w) => w,
        None => {
            let Ok(win) = OivCreateWindow::new() else { return };
            wire(&win, ui);
            WINDOW.with(|w| *w.borrow_mut() = Some(win.clone_strong()));
            win
        }
    };
    WIZARD.with(|w| *w.borrow_mut() = Some(Wizard::new(game_dir())));
    win.set_theme_mode(ui.get_theme_mode());
    win.set_overlay_folder(ui.get_overlay_folder());
    win.set_mono_font(ui.get_mono_font());
    crate::accent::apply(&win);
    refresh();
    let _ = win.show();
}

fn wire(win: &OivCreateWindow, ui: &AppWindow) {
    let main = ui.as_weak();
    win.on_action(move |what, value| with_ui(&main, |ui| action(ui, &what, value)));
    win.on_details_edited(move |field, text| details_edited(&field, &text));
    // Closing the window cancels, unless the package is being saved.
    win.window().on_close_requested(|| {
        if with_wizard(|w| w.running) == Some(true) {
            return slint::CloseRequestResponse::KeepWindowShown;
        }
        WIZARD.with(|w| *w.borrow_mut() = None);
        slint::CloseRequestResponse::HideWindow
    });
}

fn close() {
    WIZARD.with(|w| *w.borrow_mut() = None);
    if let Some(win) = window() {
        let _ = win.hide();
    }
}

/// The window follows the main window's theme and accent.
pub(crate) fn set_theme(mode: i32) {
    if let Some(win) = window() {
        win.set_theme_mode(mode);
    }
}

pub(crate) fn set_accent() {
    if let Some(win) = window() {
        crate::accent::apply(&win);
    }
}

/// A field of the package details changed.
pub(crate) fn details_edited(field: &str, value: &str) {
    with_wizard(|w| w.edit_details(field, value));
    refresh();
}

/// What a button or choice of the wizard does: its name and its handler,
/// which gets the main window and the value (see `OivCreateWindow` in `oiv_create.slint`).
type Handler = fn(&AppWindow, i32);
const ACTIONS: [(&str, Handler); 11] = [
    ("source", choose_source),
    ("old-format", |_, value| {
        with_wizard(|w| w.set_old_format(value != 0));
    }),
    ("folder", |ui, _| pick_source_folder(ui)),
    ("item", |_, value| {
        with_wizard(|w| w.selection_mut().map(|s| s.toggle_item(index(value))));
    }),
    ("group", |_, value| {
        with_wizard(|w| w.selection_mut().map(|s| s.toggle_group(index(value))));
    }),
    ("all", |_, value| {
        with_wizard(|w| w.selection_mut().map(|s| s.set_all(value != 0)));
    }),
    ("icon", |ui, _| {
        pick_icon(ui, |_, name, data| {
            with_wizard(|w| w.set_icon(name, data));
            refresh();
        })
    }),
    ("icon-remove", |_, _| {
        with_wizard(Wizard::remove_icon);
    }),
    ("back", |_, _| {
        with_wizard(Wizard::back);
    }),
    ("next", next),
    ("save", |ui, _| pick_save_path(ui)),
];

/// A button or choice of the wizard (see `OivCreateWindow` in `oiv_create.slint`); `ui` is the main window.
pub(crate) fn action(ui: &AppWindow, what: &str, value: i32) {
    if what == "cancel" {
        cancel();
        return;
    }
    match ACTIONS.iter().find(|(name, _)| *name == what) {
        Some((_, handler)) => handler(ui, value),
        None => log::warn!("unknown OIV package wizard action {what}"),
    }
    refresh();
}

/// A row index from the window; a negative one matches no row.
fn index(value: i32) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

/// Closes the wizard, unless the package is being saved.
fn cancel() {
    if with_wizard(|w| w.running) != Some(true) {
        close();
    }
}

/// A source card: 1 a folder, else the mods folder.
fn choose_source(_: &AppWindow, value: i32) {
    if value == 1 {
        with_wizard(Wizard::choose_folder_source);
    } else {
        with_wizard(Wizard::choose_mods);
    }
}

fn next(ui: &AppWindow, _: i32) {
    if with_wizard(Wizard::next) == Some(true) {
        start_load(ui);
        start_prepare(ui);
    }
}

/// Looks for the changes of the mods folder in the background.
fn start_load(ui: &AppWindow) {
    let Some((id, game)) = with_wizard(Wizard::start_load).flatten() else { return };
    let Some(still_open) = with_wizard(|w| w.still_open()) else { return };
    let keys = with_app(|a| a.keys.clone());
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let mut last = Instant::now();
        let progress = weak.clone();
        let result = mod_changes(&game, keys, &mut |i, n, p| {
            if last.elapsed() > Duration::from_millis(150) {
                last = Instant::now();
                let current = p.to_owned();
                let _ = progress.upgrade_in_event_loop(move |_| {
                    with_wizard(|w| w.load_progress(id, i + 1, n, current));
                    refresh();
                });
            }
            still_open()
        })
        .map_err(|e| format!("{e:#}"));
        let _ = weak.upgrade_in_event_loop(move |_| {
            with_wizard(|w| w.load_done(id, result));
            refresh();
        });
    });
}

/// Puts the package together in the background for the summary.
fn start_prepare(ui: &AppWindow) {
    let Some((id, info, job)) = with_wizard(Wizard::start_prepare).flatten() else { return };
    let format = with_wizard(|w| w.format()).unwrap_or_default();
    let keys = with_app(|a| a.keys.clone());
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let result = prepare(info, format, &job, keys).map_err(|e| format!("{e:#}"));
        let _ = weak.upgrade_in_event_loop(move |_| {
            with_wizard(|w| w.prepare_done(id, result));
            refresh();
        });
    });
}

fn pick_source_folder(ui: &AppWindow) {
    let start = with_wizard(|w| w.folder.clone()).flatten();
    dlc_pack_ui::pick_folder(ui, crate::file_types::text("Folder laid out like the game"), start, |_, dir| {
        with_wizard(|w| w.choose_folder(dir));
        refresh();
    });
}

/// A PNG file dialog in the background; `apply` gets the file's name and bytes on the UI thread.
pub(crate) fn pick_icon(ui: &AppWindow, apply: fn(&AppWindow, String, Vec<u8>)) {
    let weak = ui.as_weak();
    let title = crate::file_types::text("Icon of the package");
    std::thread::spawn(move || {
        let Some(file) = rfd::FileDialog::new().set_title(title).add_filter("PNG image", &["png"]).pick_file() else {
            return;
        };
        let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let result = std::fs::read(&file);
        let _ = weak.upgrade_in_event_loop(move |ui| match result {
            Ok(data) => apply(&ui, name, data),
            Err(e) => show_error(&ui, format!("Could not read {}: {e}", file.display())),
        });
    });
}

/// A save dialog for a package in the background; `apply` gets the chosen path on the UI thread.
pub(crate) fn pick_package_path(ui: &AppWindow, file_name: String, apply: fn(&AppWindow, PathBuf)) {
    let weak = ui.as_weak();
    let title = crate::file_types::text("Save OpenIV package");
    std::thread::spawn(move || {
        let Some(path) = rfd::FileDialog::new()
            .set_title(title)
            .set_file_name(file_name)
            .add_filter("OpenIV package", &["oiv"])
            .save_file()
        else {
            return;
        };
        let path = with_oiv_extension(path);
        let _ = weak.upgrade_in_event_loop(move |ui| apply(&ui, path));
    });
}

fn pick_save_path(ui: &AppWindow) {
    let Some(name) = with_wizard(|w| w.can_next().then(|| package_file_name(&w.details.info.name))).flatten() else {
        return;
    };
    pick_package_path(ui, name, save);
}

/// Writes the prepared package to `path` in the background.
pub(crate) fn save(ui: &AppWindow, path: PathBuf) {
    // Another task may have started while the save dialog was open; the wizard can be tried again.
    if mods_ui::refuse_while_writing(ui) {
        with_wizard(|w| w.error = mods_ui::WAIT_FOR_TASK.to_owned());
        refresh();
        return;
    }
    let ready = with_wizard(|w| {
        let PrepareState::Ready(p) = &w.prepared else { return None };
        if w.step != Step::Summary || !w.can_next() {
            return None;
        }
        let builder = p.builder.clone();
        w.running = true;
        w.error.clear();
        Some(builder)
    });
    let Some(builder) = ready.flatten() else { return };
    refresh();
    set_busy(ui, true, format!("Saving OpenIV package {}…", path.display()));
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let result = builder.write(&path);
        let _ = weak.upgrade_in_event_loop(move |ui| {
            set_busy(&ui, false, String::new());
            finish_save(&ui, &path, result);
        });
    });
}

/// After saving: closes the wizard and says where the package is, or shows the error in the wizard.
pub(crate) fn finish_save(ui: &AppWindow, path: &Path, result: anyhow::Result<u64>) {
    match result {
        Ok(bytes) => {
            let msg = with_wizard(|w| {
                let count = match &w.prepared {
                    PrepareState::Ready(p) => p.count,
                    _ => 0,
                };
                remember_author(&w.details.info.author);
                saved_message(&w.details.package_info(), path, bytes, count, w.source)
            });
            close();
            ui.set_status(told(msg.unwrap_or_default()).into());
        }
        Err(e) => {
            log::error!("Saving OpenIV package {} failed: {e:#}", path.display());
            with_wizard(|w| {
                w.running = false;
                w.error = format!("Saving the package failed: {e:#}");
            });
            refresh();
        }
    }
}

#[cfg(test)]
mod tests;
