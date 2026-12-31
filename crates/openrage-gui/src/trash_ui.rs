//! "Move to trash" for files and folders on disk (not inside archives): which paths the selected rows stand
//! for, the dialog that asks first, and moving them in the background.

use std::collections::BTreeSet;

use openrage_app::trash::{self, Bin, Outcome};

use crate::*;

/// How many names the dialog lists; the rest are counted.
const SHOWN: usize = 5;

thread_local! {
    /// The paths the open dialog asks about.
    static PENDING: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

/// Whether the rows of `listing` are files and folders on disk (a texture pool's pages are not).
pub(crate) fn on_disk(listing: &Listing) -> bool {
    matches!(listing.location, Location::Disk(_)) && !browser::is_texture_pool(&listing.vpath)
}

/// The paths on disk behind a row, as far as they are there: what the row shows. A mod's file (new or replacing
/// a game file) is the one in the mods folder; a game folder the mods folder has too is both. A symlink is the
/// link itself, never what it points to.
pub(crate) fn item_paths(listing: &Listing, item: &Item, mods: Option<&Path>) -> Vec<PathBuf> {
    let Location::Disk(dir) = &listing.location else { return Vec::new() };
    let own = dir.join(&item.name);
    let in_mods = || mods.and_then(|m| vfs::find_case_insensitive(m, &browser::join(&listing.vpath, &item.name)));
    let paths = match item.mark {
        Some(Mark::New | Mark::Replaced) => vec![in_mods().unwrap_or(own)],
        Some(Mark::ContainsMods) => std::iter::once(own).chain(in_mods()).collect(),
        _ => vec![own],
    };
    let unique: BTreeSet<PathBuf> = paths.into_iter().filter(|p| p.symlink_metadata().is_ok()).collect();
    unique.into_iter().collect()
}

/// What the dialog asks about: the names of the rows and the paths they stand for.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Targets {
    pub(crate) names: Vec<String>,
    pub(crate) paths: Vec<PathBuf>,
}

/// The rows an action on the selection works on (the marked ones, or the selected one), on disk.
pub(crate) fn targets(a: &App) -> Targets {
    let mut t = Targets::default();
    let Some(listing) = a.listing.as_ref().filter(|l| on_disk(l)) else { return t };
    let mods = a.game_dir.as_deref().and_then(rage_mods::mods_dir);
    for item in marks::picked(a).into_iter().filter_map(|i| listing.items.get(i)) {
        let paths = item_paths(listing, item, mods.as_deref());
        if !paths.is_empty() {
            t.names.push(item.name.clone());
            t.paths.extend(paths);
        }
    }
    t
}

/// Delete key or "Move to trash": asks before moving the selected files and folders to the trash.
pub(crate) fn ask(ui: &AppWindow) {
    if ui.get_busy() {
        return;
    }
    if !ui.get_edit_mode() {
        ui.set_status(told("Unlock editing to move files to the trash.").into());
        return;
    }
    let (t, game, mods) = with_app(|a| {
        let mods = a.game_dir.as_deref().and_then(rage_mods::mods_dir);
        (targets(a), a.game_dir.clone(), mods)
    });
    if t.paths.is_empty() {
        ui.set_status(told("Nothing on disk to move to the trash.").into());
        return;
    }
    if let Some(reason) = t.paths.iter().find_map(|p| disk_edit::locked(p)) {
        return show_error(ui, reason);
    }
    ui.set_trash_count(t.names.len() as i32);
    ui.set_trash_names(t.names.iter().take(SHOWN).cloned().collect::<Vec<_>>().join("\n").into());
    ui.set_trash_more(t.names.len().saturating_sub(SHOWN) as i32);
    ui.set_trash_game_files(trash::touches_game(&t.paths, game.as_deref(), mods.as_deref()));
    PENDING.with(|p| *p.borrow_mut() = t.paths);
    ui.set_trash_visible(true);
}

/// The dialog's "Move to trash": moves the paths it asked about to the system's trash.
pub(crate) fn confirm(ui: &AppWindow) {
    confirm_with(ui, Arc::new(trash::SystemTrash));
}

/// Like [`confirm`], into `bin` (tests use their own).
pub(crate) fn confirm_with(ui: &AppWindow, bin: Arc<dyn Bin>) {
    ui.set_trash_visible(false);
    let paths = PENDING.with(|p| std::mem::take(&mut *p.borrow_mut()));
    if paths.is_empty() || !ui.get_edit_mode() {
        return;
    }
    // The dialog may be confirmed after another task started, e.g. a package install.
    if mods_ui::refuse_while_writing(ui) {
        return;
    }
    set_busy(ui, true, "Moving to the trash…".into());
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let outcome = trash::move_all(bin.as_ref(), &paths);
        let _ = weak.upgrade_in_event_loop(move |ui| finish(&ui, &outcome));
    });
}

/// After moving: the tree and the folder listed again, and what happened in the status bar.
pub(crate) fn finish(ui: &AppWindow, outcome: &Outcome) {
    set_busy(ui, false, String::new());
    marks::drop_marks(ui);
    rebuild_tree(ui);
    if let Some(current) = with_app(|a| a.listing.as_ref().map(|l| l.vpath.clone())) {
        navigate_now(ui, &current, false);
    }
    match outcome.failed.first() {
        None => ui.set_status(told(format!("Moved {} item(s) to the trash", outcome.moved)).into()),
        Some((path, e)) => show_error(ui, failure(outcome, path, e)),
    }
}

/// The error of a move that did not (entirely) work; nothing was deleted another way.
fn failure(outcome: &Outcome, path: &Path, e: &str) -> String {
    let mut msg = format!("Could not move {} to the trash: {e}", path.display());
    if outcome.failed.len() > 1 {
        msg.push_str(&format!(" ({} more failed)", outcome.failed.len() - 1));
    }
    if outcome.moved > 0 {
        msg.push_str(&format!("; {} moved", outcome.moved));
    }
    msg
}

#[cfg(test)]
mod tests;
