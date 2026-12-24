//! The change history in its own window.

use std::cell::RefCell;
use std::time::{SystemTime, UNIX_EPOCH};

use slint::{ComponentHandle, ModelRc, VecModel};

use crate::{AppWindow, HistoryRow, HistoryWindow};

thread_local! {
    static WINDOW: RefCell<Option<HistoryWindow>> = const { RefCell::new(None) };
}

/// Shows the history window (creating it on first use).
pub fn open(ui: &AppWindow) {
    let existing = WINDOW.with(|w| w.borrow().as_ref().map(ComponentHandle::clone_strong));
    let win = match existing {
        Some(w) => w,
        None => {
            let Ok(win) = HistoryWindow::new() else { return };
            win.set_overlay_folder(crate::overlay_name().into());
            let main = ui.as_weak();
            win.on_undo(move || {
                if let Some(ui) = main.upgrade()
                    && !crate::refuse_while_writing(&ui)
                {
                    ui.invoke_undo();
                }
            });
            let main = ui.as_weak();
            win.on_discard_entry(move || {
                if let Some(ui) = main.upgrade() {
                    ui.invoke_discard_entry();
                }
            });
            let main = ui.as_weak();
            win.on_uninstall(move |group| {
                if let Some(ui) = main.upgrade() {
                    ui.set_history_group(group);
                    ui.invoke_uninstall_group();
                }
            });
            let main = ui.as_weak();
            win.on_show_in_main(move || {
                if let Some(ui) = main.upgrade() {
                    crate::show_history_in_list(&ui);
                    let _ = ui.show();
                }
            });
            let main = ui.as_weak();
            win.on_set_edit_mode(move |on| {
                if let Some(ui) = main.upgrade() {
                    ui.set_edit_mode(on);
                }
            });
            let main = ui.as_weak();
            win.on_restore_originals(move || {
                if let Some(ui) = main.upgrade()
                    && !crate::refuse_while_writing(&ui)
                {
                    crate::restore_originals(&ui);
                }
            });
            WINDOW.with(|w| *w.borrow_mut() = Some(win.clone_strong()));
            win
        }
    };
    win.set_theme_mode(ui.get_theme_mode());
    crate::accent::apply(&win);
    refresh(ui);
    let _ = win.show();
}

/// Removes the newest entry without undoing it, which the journal only allows if undo never could.
pub(crate) fn discard_entry(ui: &AppWindow) {
    if crate::mods_ui::refuse_while_writing(ui) {
        return;
    }
    let Some(game_dir) = crate::with_app(|a| a.game_dir.clone()) else { return };
    let status = match openrage_app::install::discard_newest(&game_dir) {
        Ok(Some(e)) => format!("Discarded: {}. Nothing in the game was changed.", e.description),
        Ok(None) => "Nothing to discard.".into(),
        Err(e) => format!("Could not discard the entry: {e:#}"),
    };
    // The history may be shown in the file list instead of its own window.
    if crate::with_app(|a| a.listing.as_ref().is_some_and(|l| matches!(l.location, crate::Location::History))) {
        crate::show_history(ui, false);
    }
    ui.set_status(status.into());
    crate::refresh_undo(ui);
}

/// Reloads the entries and the main window's state (after every change).
pub fn refresh(ui: &AppWindow) {
    let (entries, unreadable) = match crate::journal_entries() {
        Ok(entries) => (entries, None),
        Err(e) => (Vec::new(), Some(e)),
    };
    // Only the newest entry can be discarded, and only if it cannot be undone.
    let can_discard = entries.first().is_some_and(openrage_app::journal::Entry::discardable);
    ui.set_can_discard_entry(can_discard);
    let Some(win) = WINDOW.with(|w| w.borrow().as_ref().map(ComponentHandle::clone_strong)) else { return };
    win.set_can_discard_entry(can_discard);
    win.set_edit_mode(ui.get_edit_mode());
    win.set_busy(ui.get_busy());
    win.set_status(unreadable.map_or_else(|| ui.get_status(), Into::into));
    win.set_overlay_folder(crate::overlay_name().into());
    win.set_write_in_game(crate::writes_in_game());
    win.set_originals(crate::kept_originals().len() as i32);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let rows: Vec<HistoryRow> = entries
        .into_iter()
        .map(|e| {
            use openrage_app::journal::Kind;
            let place = match e.kind {
                Kind::FileWritten { in_game: true, .. } | Kind::Edited { in_game: true, .. } => {
                    format!("game folder: {}", e.archive)
                }
                _ => format!("{}/{}", crate::overlay_name(), e.archive),
            };
            HistoryRow {
                when: ago(now.saturating_sub(e.time)).into(),
                description: e.description.into(),
                place: place.into(),
                group: e.group.unwrap_or_default().into(),
            }
        })
        .collect();
    if win.get_selected() >= rows.len() as i32 {
        win.set_selected(-1);
    }
    win.set_rows(ModelRc::new(VecModel::from(rows)));
}

/// Shows in the history window, if open, whether a task runs and its status, without reading the journal again.
pub(crate) fn show_busy(ui: &AppWindow) {
    WINDOW.with(|w| {
        if let Some(win) = w.borrow().as_ref() {
            win.set_busy(ui.get_busy());
            win.set_status(ui.get_status());
        }
    });
}

/// The history window, if open (for debug snapshots).
#[cfg(debug_assertions)]
pub fn window() -> Option<HistoryWindow> {
    WINDOW.with(|w| w.borrow().as_ref().map(ComponentHandle::clone_strong))
}

pub fn set_theme(mode: i32) {
    WINDOW.with(|w| {
        if let Some(win) = w.borrow().as_ref() {
            win.set_theme_mode(mode);
        }
    });
}

/// `90` → "1 min ago".
fn ago(secs: u64) -> String {
    match secs {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", secs / 60),
        3600..86_400 => format!("{} h ago", secs / 3600),
        _ => format!("{} days ago", secs / 86_400),
    }
}

/// Applies a changed accent color to the history window.
pub fn set_accent() {
    WINDOW.with(|w| {
        if let Some(win) = w.borrow().as_ref() {
            crate::accent::apply(win);
        }
    });
}

#[cfg(test)]
mod tests;
