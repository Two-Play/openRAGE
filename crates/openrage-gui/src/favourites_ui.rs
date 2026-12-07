//! Favourites (the Favourites menu, Ctrl+D): places of the open game saved to open them again with a click.
//! They are kept in the settings, per game.

use openrage_app::favourites::{self, Favourite, Place};

use crate::*;

thread_local! {
    /// The window that manages the favourites, once it was opened.
    static WINDOW: std::cell::RefCell<Option<FavouritesWindow>> = const { std::cell::RefCell::new(None) };
    /// The place waiting in the folder dialog (Add to favourites → Choose folder…).
    static PENDING: std::cell::RefCell<Option<Place>> = const { std::cell::RefCell::new(None) };
    /// The folders folded away in the favourites window.
    static FOLDED: std::cell::RefCell<std::collections::HashSet<String>> =
        std::cell::RefCell::new(std::collections::HashSet::new());
}

/// How many of the folders used last the context menu offers.
const RECENT: usize = 3;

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
    let main = ui.as_weak();
    win.on_folder_edited(move |path, name, parent| with_ui(&main, |ui| edit_folder(ui, &path, &name, &parent)));
    let main = ui.as_weak();
    win.on_folder_remove(move |path, keep| with_ui(&main, |ui| remove_folder(ui, &path, keep)));
    let main = ui.as_weak();
    win.on_folder_toggled(move |path| with_ui(&main, |ui| toggle_folder(ui, &path)));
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

/// The folders of `rows` and those above them, each once, in the order they first occur.
fn folder_paths(rows: &[FavouriteRow]) -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    for row in rows {
        let parts = favourites::folders(&row.group);
        for n in 1..=parts.len() {
            let path = parts[..n].join(favourites::FOLDER_SEPARATOR);
            if !paths.contains(&path) {
                paths.push(path);
            }
        }
    }
    paths
}

/// The favourites of `rows` directly in `folder`.
fn in_folder<'r>(rows: &'r [FavouriteRow], folder: &str) -> impl Iterator<Item = &'r FavouriteRow> {
    rows.iter().filter(move |r| r.group == folder)
}

/// The lines of the favourites as a tree under `folder`, `depth` deep: each folder with what is in it, then the
/// favourites (only the folders without `with_items`).
fn tree_under(
    rows: &[FavouriteRow],
    paths: &[String],
    folder: &str,
    depth: i32,
    with_items: bool,
    out: &mut Vec<FavouriteNode>,
) {
    for path in paths.iter().filter(|p| favourites::parent_folder(p) == folder) {
        let title = favourites::folders(path).last().copied().unwrap_or_default();
        out.push(FavouriteNode {
            depth,
            index: -1,
            title: title.into(),
            group: path.as_str().into(),
            parent: favourites::parent_folder(path).into(),
            count: rows.iter().filter(|r| favourites::in_folder(&r.group, path)).count() as i32,
            ..Default::default()
        });
        tree_under(rows, paths, path, depth + 1, with_items, out);
    }
    if !with_items {
        return;
    }
    let items: Vec<&FavouriteRow> = in_folder(rows, folder).collect();
    for (n, row) in items.iter().enumerate() {
        out.push(FavouriteNode {
            depth,
            index: row.index,
            title: row.name.clone(),
            group: row.group.clone(),
            path: row.path.clone(),
            first: n == 0,
            last: n + 1 == items.len(),
            ..Default::default()
        });
    }
}

/// The favourites as a tree: folders, what is in them, and the favourites at the top last.
fn tree(rows: &[FavouriteRow]) -> Vec<FavouriteNode> {
    let mut out = Vec::new();
    tree_under(rows, &folder_paths(rows), "", 0, true, &mut out);
    out
}

/// The lines of `nodes` still shown with the folders of `folded` folded away: what is in them goes, they stay
/// (marked folded).
fn unfolded(nodes: Vec<FavouriteNode>, folded: &std::collections::HashSet<String>) -> Vec<FavouriteNode> {
    let hidden = |group: &str| folded.iter().any(|f| favourites::in_folder(group, f));
    nodes
        .into_iter()
        .filter(|n| if n.index < 0 { !hidden(&n.parent) } else { !hidden(&n.group) })
        .map(|n| FavouriteNode { folded: n.index < 0 && folded.contains(n.group.as_str()), ..n })
        .collect()
}

/// Folds a folder of the favourites window away, or shows what is in it again.
pub(crate) fn toggle_folder(ui: &AppWindow, folder: &str) {
    FOLDED.with(|f| {
        let mut f = f.borrow_mut();
        if !f.remove(folder) {
            f.insert(folder.to_owned());
        }
    });
    show(ui);
}

/// The folders to save to: the top (the favourites themselves), then every folder beneath it.
fn folder_tree(rows: &[FavouriteRow]) -> Vec<FavouriteNode> {
    let mut out = vec![FavouriteNode { depth: 0, index: -1, ..Default::default() }];
    tree_under(rows, &folder_paths(rows), "", 1, false, &mut out);
    out
}

/// The favourites as the menu shows them: those at the top, and a submenu per top folder with its favourites
/// and a submenu per folder beneath it (deeper ones named by their path from the top folder).
fn menu(rows: &[FavouriteRow]) -> (Vec<FavouriteRow>, Vec<FavouriteGroup>) {
    let model = |items: Vec<FavouriteRow>| ModelRc::new(VecModel::from(items));
    let paths = folder_paths(rows);
    let groups = paths
        .iter()
        .filter(|p| favourites::parent_folder(p).is_empty())
        .map(|top| {
            let prefix = format!("{top}{}", favourites::FOLDER_SEPARATOR);
            let subgroups: Vec<FavouriteSubgroup> = paths
                .iter()
                .filter_map(|p| p.strip_prefix(&prefix).map(|title| (p, title)))
                .map(|(p, title)| (title, in_folder(rows, p).cloned().collect::<Vec<_>>()))
                .filter(|(_, items)| !items.is_empty())
                .map(|(title, items)| FavouriteSubgroup { title: title.into(), items: model(items) })
                .collect();
            FavouriteGroup {
                title: top.as_str().into(),
                items: model(in_folder(rows, top).cloned().collect()),
                subgroups: ModelRc::new(VecModel::from(subgroups)),
            }
        })
        .collect();
    (in_folder(rows, "").cloned().collect(), groups)
}

/// The folders of `rows`, the one saved to last first: new favourites are added at the end.
fn recent_folders(rows: &[FavouriteRow], count: usize) -> Vec<SharedString> {
    let mut folders: Vec<SharedString> = Vec::new();
    for row in rows.iter().rev() {
        if !row.group.is_empty() && !folders.contains(&row.group) {
            folders.push(row.group.clone());
        }
    }
    folders.truncate(count);
    folders
}

/// Shows the open game's favourites in the menu, the folder dialog and the favourites window.
pub(crate) fn show(ui: &AppWindow) {
    let rows: Vec<FavouriteRow> =
        with_app(|a| own(a).iter().enumerate().map(|(n, &i)| row(n, &a.cfg.favourites[i])).collect());
    let (top, groups) = menu(&rows);
    ui.set_favourite_recent(ModelRc::new(VecModel::from(recent_folders(&rows, RECENT))));
    ui.set_favourite_folders(ModelRc::new(VecModel::from(folder_tree(&rows))));
    let nodes = FOLDED.with(|f| unfolded(tree(&rows), &f.borrow()));
    if let Some(win) = window() {
        let picked = nodes.iter().find(|n| n.index >= 0 && n.index == win.get_favourite_picked());
        win.set_picked_first(picked.is_none_or(|n| n.first));
        win.set_picked_last(picked.is_none_or(|n| n.last));
        win.set_nodes(ModelRc::new(VecModel::from(nodes)));
        win.set_favourites(ModelRc::new(VecModel::from(rows.clone())));
    }
    ui.set_favourites(ModelRc::new(VecModel::from(rows)));
    ui.set_favourites_top(ModelRc::new(VecModel::from(top)));
    ui.set_favourite_groups(ModelRc::new(VecModel::from(groups)));
}

/// Saves a folder or an archive of the open game and says so.
pub(crate) fn add(ui: &AppWindow, path: &str) {
    add_place(ui, Place::at(path));
}

/// The context menu's Add to favourites: `favourite` saves the place without a folder, `favourite:<folder>`
/// in that folder, and `favourite-pick` asks for the folder first.
pub(crate) fn add_by_action(ui: &AppWindow, mut place: Place, action: &str) {
    if action == "favourite-pick" {
        ui.set_favourite_pick_place(shown(place.path.trim_matches('/'), &place.file).into());
        ui.set_favourite_pick_folder(SharedString::new());
        ui.set_favourite_pick_visible(true);
        PENDING.with(|p| *p.borrow_mut() = Some(place));
        return;
    }
    place.group = favourites::clean_group(action.strip_prefix("favourite:").unwrap_or(""));
    add_place(ui, place);
}

/// The folder dialog was answered: saves the waiting place in `folder` ("" for none).
pub(crate) fn pick_accepted(ui: &AppWindow, folder: &str) {
    ui.set_favourite_pick_visible(false);
    if let Some(mut place) = PENDING.with(|p| p.borrow_mut().take()) {
        place.group = favourites::clean_group(folder);
        add_place(ui, place);
    }
}

fn add_place(ui: &AppWindow, place: Place) {
    let shown = shown(place.path.trim_matches('/'), &place.file);
    let group = place.group.clone();
    let added = with_app(|a| {
        let game = a.game_dir.clone()?;
        Some(favourites::add(&mut a.cfg.favourites, &game, place, &game_label()))
    });
    let place = shown;
    match added {
        Some(true) => {
            save_settings(ui);
            show(ui);
            let message = if group.is_empty() {
                format!("Added {place} to the favourites")
            } else {
                format!("Added {place} to the favourites in {group}")
            };
            ui.set_status(message.into());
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

/// Saves row `row` of the file list: a folder or an archive as a place, a file as a file in its place. `action`
/// says in which folder (see `add_by_action`).
pub(crate) fn add_row(ui: &AppWindow, row: usize, action: &str) {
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
        add_by_action(ui, place, action);
    }
}

/// The folder OpenIV keeps a game's favourites in (below `pc`), by the game's short name.
fn openiv_folder(game: Option<&str>) -> Option<&'static str> {
    match game? {
        "GTA V" | "GTA V Enhanced" => Some("Five"),
        "GTA IV" => Some("IV"),
        "RDR2" => Some("RDR3"),
        "Max Payne 3" => Some("Payne"),
        _ => None,
    }
}

/// Favourites → Import from OpenIV: asks for its `Favorites.xml` and saves the places in it.
pub(crate) fn import(ui: &AppWindow) {
    let mut dialog =
        rfd::FileDialog::new().set_title("Import OpenIV's Favorites.xml").add_filter("Favorites", &["xml"]);
    // Where OpenIV keeps the favourites of the open game, or of all its games if it is none OpenIV knows.
    let game = with_app(|a| a.game_dir.as_deref().and_then(detect::game_name));
    let pc = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("New Technology Studio/OpenIV/pc"));
    let openiv = pc
        .and_then(|pc| [openiv_folder(game).map(|f| pc.join(f)), Some(pc)].into_iter().flatten().find(|d| d.is_dir()));
    if let Some(dir) = openiv {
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
    let moved = with_app(|a| {
        let (Some(game), Ok(index)) = (a.game_dir.clone(), usize::try_from(index)) else { return None };
        favourites::shift(&mut a.cfg.favourites, &game, index, delta)
    });
    let Some(moved) = moved else { return };
    if let Some(win) = window().filter(|w| w.get_favourite_picked() == index) {
        win.set_favourite_picked(moved as i32);
    }
    save_settings(ui);
    show(ui);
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
        favourite.group = favourites::clean_group(group);
        true
    });
}

/// Renames folder `path` to `name` and puts it in folder `parent` ("" for the top); an empty name keeps its own.
/// The window keeps it picked under its new path.
pub(crate) fn edit_folder(ui: &AppWindow, path: &str, name: &str, parent: &str) {
    let name = favourites::clean(name);
    let last = |folder: &str| favourites::folders(folder).last().copied().unwrap_or_default().to_owned();
    let name = if name.is_empty() { last(path) } else { name };
    let to = favourites::clean_group(&format!("{parent}/{name}"));
    let moved = with_app(|a| {
        let game = a.game_dir.clone()?;
        favourites::move_folder(&mut a.cfg.favourites, &game, path, &to).then_some(())
    });
    if moved.is_none() {
        return;
    }
    if let Some(win) = window() {
        win.set_folder_picked(to.as_str().into());
        win.set_favourite_name(last(&to).into());
        win.set_favourite_group(favourites::parent_folder(&to).into());
    }
    save_settings(ui);
    show(ui);
}

/// Removes folder `path` with its favourites, or (`keep`) moves what is in it to the folder above.
pub(crate) fn remove_folder(ui: &AppWindow, path: &str, keep: bool) {
    change(ui, |a| {
        let Some(game) = a.game_dir.clone() else { return false };
        if keep {
            favourites::move_folder(&mut a.cfg.favourites, &game, path, &favourites::parent_folder(path))
        } else {
            favourites::remove_folder(&mut a.cfg.favourites, &game, path) > 0
        }
    });
}

#[cfg(test)]
mod tests;
