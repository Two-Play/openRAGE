//! Favourites (the Favourites menu, Ctrl+D): places of the open game saved to open them again with a click.
//! They are kept in the settings, per game.

use openrage_app::favourites::{self, Favourite, Place};

use crate::*;

thread_local! {
    /// The window that manages the favourites, once it was opened.
    static WINDOW: std::cell::RefCell<Option<FavouritesWindow>> = const { std::cell::RefCell::new(None) };
}

/// The favourites window, if it was opened.
pub(crate) fn window() -> Option<FavouritesWindow> {
    WINDOW.with(|w| w.borrow().as_ref().map(ComponentHandle::clone_strong))
}

/// Favourites → Manage…: shows the favourites in their own window.
pub(crate) fn open_window(ui: &AppWindow) {
    let Some(win) = window().or_else(|| create_window(ui)) else { return };
    win.set_theme_mode(ui.get_theme_mode());
    accent::apply(&win);
    win.set_favourite_picked(-1);
    show(ui);
    let _ = win.show();
}

fn create_window(ui: &AppWindow) -> Option<FavouritesWindow> {
    let win = FavouritesWindow::new().ok()?;
    let own = win.as_weak();
    win.on_close_window(move || {
        if let Some(win) = own.upgrade() {
            let _ = win.hide();
        }
    });
    let main = ui.as_weak();
    win.on_favourite_open(move |i| {
        with_ui(&main, |ui| {
            open(ui, i);
            let _ = ui.show();
        });
    });
    let main = ui.as_weak();
    win.on_favourite_remove(move |i| with_ui(&main, |ui| remove(ui, i)));
    let main = ui.as_weak();
    win.on_favourite_move(move |i, delta| with_ui(&main, |ui| shift(ui, i, delta)));
    let main = ui.as_weak();
    win.on_favourite_edited(move |i, name, group| with_ui(&main, |ui| edit(ui, i, &name, &group)));
    WINDOW.with(|w| *w.borrow_mut() = Some(win.clone_strong()));
    Some(win)
}

/// The favourites window follows the main window's theme and accent.
pub(crate) fn set_theme(mode: i32) {
    if let Some(win) = window() {
        win.set_theme_mode(mode);
    }
}

pub(crate) fn set_accent() {
    if let Some(win) = window() {
        accent::apply(&win);
    }
}

/// The open game's favourites as positions in the settings' list, in the order they are listed.
fn own(a: &App) -> Vec<usize> {
    a.game_dir.as_deref().map(|game| favourites::of_game(&a.cfg.favourites, game)).unwrap_or_default()
}

fn row(index: usize, f: &Favourite) -> FavouriteRow {
    FavouriteRow {
        index: index as i32,
        name: f.name.as_str().into(),
        group: f.group.as_str().into(),
        path: shown(&f.path, &f.file).into(),
    }
}

/// A place as the user reads it: its path with the file, the game's name for the game folder.
fn shown(path: &str, file: &str) -> String {
    match (path.is_empty(), file.is_empty()) {
        (true, true) => game_label(),
        (true, false) => file.to_owned(),
        (false, true) => path.to_owned(),
        (false, false) => format!("{path}/{file}"),
    }
}

/// The favourites as the menu shows them: those without a group, and the groups in the order they first occur.
fn menu(rows: &[FavouriteRow]) -> (Vec<FavouriteRow>, Vec<(String, Vec<FavouriteRow>)>) {
    let mut top = Vec::new();
    let mut groups: Vec<(String, Vec<FavouriteRow>)> = Vec::new();
    for row in rows {
        if row.group.is_empty() {
            top.push(row.clone());
            continue;
        }
        match groups.iter_mut().find(|g| g.0 == row.group.as_str()) {
            Some(group) => group.1.push(row.clone()),
            None => groups.push((row.group.to_string(), vec![row.clone()])),
        }
    }
    (top, groups)
}

/// Shows the open game's favourites in the menu and in the dialog.
pub(crate) fn show(ui: &AppWindow) {
    let rows: Vec<FavouriteRow> =
        with_app(|a| own(a).iter().enumerate().map(|(n, &i)| row(n, &a.cfg.favourites[i])).collect());
    let (top, groups) = menu(&rows);
    let groups: Vec<FavouriteGroup> = groups
        .into_iter()
        .map(|(title, items)| FavouriteGroup { title: title.into(), items: ModelRc::new(VecModel::from(items)) })
        .collect();
    let rows = ModelRc::new(VecModel::from(rows));
    if let Some(win) = window() {
        win.set_favourites(rows.clone());
    }
    ui.set_favourites(rows);
    ui.set_favourites_top(ModelRc::new(VecModel::from(top)));
    ui.set_favourite_groups(ModelRc::new(VecModel::from(groups)));
}

/// Saves a folder or an archive of the open game and says so.
pub(crate) fn add(ui: &AppWindow, path: &str) {
    add_place(ui, Place::at(path));
}

fn add_place(ui: &AppWindow, place: Place) {
    let shown = shown(place.path.trim_matches('/'), &place.file);
    let added = with_app(|a| {
        let game = a.game_dir.clone()?;
        Some(favourites::add(&mut a.cfg.favourites, &game, place, &game_label()))
    });
    let place = shown;
    match added {
        Some(true) => {
            save_settings(ui);
            show(ui);
            ui.set_status(format!("Added {place} to the favourites").into());
        }
        Some(false) => ui.set_status(format!("{place} is a favourite already").into()),
        None => {}
    }
}

/// Ctrl+D: saves the place on show. Search results and the history are no places to come back to.
pub(crate) fn add_current(ui: &AppWindow) {
    let path = with_app(|a| {
        let listing = a.listing.as_ref()?;
        (!matches!(listing.location, Location::Search { .. } | Location::History)).then(|| listing.vpath.clone())
    });
    match path {
        Some(path) => add(ui, &path),
        None => ui.set_status("Only a folder or an archive can be a favourite".into()),
    }
}

/// Saves row `row` of the file list: a folder or an archive as a place, a file as a file in its place.
pub(crate) fn add_row(ui: &AppWindow, row: usize) {
    let place = with_app(|a| {
        let listing = a.listing.as_ref()?;
        let item = listing.items.get(*a.visible.get(row)?)?;
        let path = item.vpath.clone().unwrap_or_else(|| browser::join(&listing.vpath, &item.name));
        if is_openable(item) {
            return Some(Place::at(&path));
        }
        let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
        Some(Place::file(folder, &item.name))
    });
    if let Some(place) = place {
        add_place(ui, place);
    }
}

/// Favourites → Import from OpenIV: asks for its `Favorites.xml` and saves the places in it.
pub(crate) fn import(ui: &AppWindow) {
    let mut dialog =
        rfd::FileDialog::new().set_title("Import OpenIV's Favorites.xml").add_filter("Favorites", &["xml"]);
    // Where OpenIV keeps the favourites of GTA V.
    let openiv =
        std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("New Technology Studio/OpenIV/pc/Five"));
    if let Some(dir) = openiv.filter(|d| d.is_dir()) {
        dialog = dialog.set_directory(dir);
    }
    if let Some(file) = dialog.pick_file() {
        import_file(ui, &file);
    }
}

/// Saves the places of an OpenIV favourites file and says how many were new.
pub(crate) fn import_file(ui: &AppWindow, file: &Path) {
    let Some(game) = with_app(|a| a.game_dir.clone()) else { return };
    let places = std::fs::read_to_string(file)
        .map_err(|e| e.to_string())
        .and_then(|xml| favourites::import_openiv(&xml, |inside| game.join(inside).exists()));
    let places = match places {
        Ok(places) => places,
        Err(e) => return show_error(ui, format!("Cannot import {}: {e}", file.display())),
    };
    let found = places.len();
    let label = game_label();
    let added = with_app(|a| {
        places.into_iter().filter(|p| favourites::add(&mut a.cfg.favourites, &game, p.clone(), &label)).count()
    });
    save_settings(ui);
    show(ui);
    let known = if added == found { String::new() } else { format!(" ({} were favourites already)", found - added) };
    ui.set_status(format!("Imported {added} of {found} favourites{known}").into());
}

/// The settings' position of the game's favourite number `index`.
fn position(a: &App, index: i32) -> Option<usize> {
    own(a).get(usize::try_from(index).ok()?).copied()
}

/// Opens the game's favourite number `index` and selects its file, if it names one.
pub(crate) fn open(ui: &AppWindow, index: i32) {
    let Some(favourite) = with_app(|a| position(a, index).map(|i| a.cfg.favourites[i].clone())) else { return };
    if favourite.file.is_empty() {
        navigate(ui, &favourite.path, true);
    } else {
        navigate_then(ui, &favourite.path, true, move |ui| refresh_files(ui, Some(&favourite.file)));
    }
}

/// Applies a change to the favourites; if it changed anything, saves and shows them.
fn change(ui: &AppWindow, f: impl FnOnce(&mut App) -> bool) {
    if with_app(f) {
        save_settings(ui);
        show(ui);
    }
}

pub(crate) fn remove(ui: &AppWindow, index: i32) {
    change(ui, |a| position(a, index).map(|i| a.cfg.favourites.remove(i)).is_some());
}

/// Moves a favourite one place up (`delta` -1) or down (1).
pub(crate) fn shift(ui: &AppWindow, index: i32, delta: i32) {
    change(ui, |a| {
        let (Some(game), Ok(index)) = (a.game_dir.clone(), usize::try_from(index)) else { return false };
        favourites::shift(&mut a.cfg.favourites, &game, index, delta)
    });
}

/// Gives a favourite another name and group; an empty name keeps the old one.
pub(crate) fn edit(ui: &AppWindow, index: i32, name: &str, group: &str) {
    change(ui, |a| {
        let Some(i) = position(a, index) else { return false };
        let favourite = &mut a.cfg.favourites[i];
        let name = favourites::clean(name);
        if !name.is_empty() {
            favourite.name = name;
        }
        favourite.group = favourites::clean(group);
        true
    });
}

#[cfg(test)]
mod tests;
