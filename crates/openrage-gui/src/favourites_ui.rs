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
    /// The favourites found missing (see `key`), and what of them is missing.
    static MISSING: std::cell::RefCell<std::collections::HashMap<String, Presence>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
    /// The missing favourite the dialog asks about.
    static ASKING: std::cell::RefCell<Option<Favourite>> = const { std::cell::RefCell::new(None) };
}

/// Whether the place of a favourite is still there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Presence {
    Here,
    /// The folder, archive or file it points to is gone (moved, renamed or deleted).
    Gone,
    /// Its place is there, the file to select in it is not.
    FileGone,
}

/// A favourite's place, to remember what of it is missing.
fn key(f: &Favourite) -> String {
    format!("{}\t{}\t{}", f.game.display(), f.path.to_lowercase(), f.file.to_lowercase())
}

fn missing(f: &Favourite) -> bool {
    MISSING.with(|m| m.borrow().contains_key(&key(f)))
}

fn mark(f: &Favourite, presence: Presence) {
    MISSING.with(|m| {
        let mut m = m.borrow_mut();
        if presence == Presence::Here {
            m.remove(&key(f));
        } else {
            m.insert(key(f), presence);
        }
    });
}

/// Whether the place of `f` is still in the game: lists it the way opening it would.
pub(crate) fn presence(dir: &Path, keys: Option<Arc<GtaVKeys>>, overlay: bool, f: &Favourite) -> Presence {
    let there = presence_as_saved(dir, keys.clone(), overlay, f);
    if there == Presence::Here || f.file.is_empty() {
        return there;
    }
    let file = Favourite { path: whole_path(f), file: String::new(), ..f.clone() };
    if presence_as_saved(dir, keys, overlay, &file) == Presence::Here { Presence::Here } else { there }
}

/// The path of a favourite's file: in RDR2 it leads to the file also when that is shown elsewhere by now, because its
/// name has become known (`hash/00C0FFE1.ymt`).
fn whole_path(f: &Favourite) -> String {
    format!("{}/{}", f.path, f.file)
}

fn presence_as_saved(dir: &Path, keys: Option<Arc<GtaVKeys>>, overlay: bool, f: &Favourite) -> Presence {
    match browser::list(dir, &f.path, keys, overlay) {
        Err(e) if is_not_found(&e) => Presence::Gone,
        // Cannot tell (no keys, a damaged archive): opening it says why.
        Err(_) => Presence::Here,
        Ok((listing, select)) => {
            let has = |name: &str| listing.items.iter().any(|i| i.name.eq_ignore_ascii_case(name));
            if select.as_deref().is_some_and(|name| !has(name)) {
                Presence::Gone
            } else if !f.file.is_empty() && !has(&f.file) {
                Presence::FileGone
            } else {
                Presence::Here
            }
        }
    }
}

/// Looks in the background which of the open game's favourites are missing, and marks them.
pub(crate) fn check(ui: &AppWindow) {
    let Some((dir, keys, overlay, favourites)) = with_app(|a| {
        let favourites: Vec<Favourite> = own(a).iter().map(|&i| a.cfg.favourites[i].clone()).collect();
        a.game_dir.clone().map(|d| (d, a.keys.clone(), a.overlay, favourites))
    }) else {
        return;
    };
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let found: Vec<(Favourite, Presence)> = favourites
            .into_iter()
            .map(|f| {
                let p = presence(&dir, keys.clone(), overlay, &f);
                (f, p)
            })
            .collect();
        let _ = weak.upgrade_in_event_loop(move |ui| {
            for (f, p) in &found {
                mark(f, *p);
            }
            show(&ui);
        });
    });
}

/// Asks what to do with a favourite whose place (`Gone`) or file (`FileGone`) is missing.
pub(crate) fn ask_missing(ui: &AppWindow, f: &Favourite, presence: Presence) {
    mark(f, presence);
    ui.set_favourite_missing_name(f.name.as_str().into());
    ui.set_favourite_missing_place(shown(&f.path, &f.file).into());
    ui.set_favourite_missing_file(presence == Presence::FileGone);
    ui.set_favourite_missing_visible(true);
    ASKING.with(|a| *a.borrow_mut() = Some(f.clone()));
    show(ui);
}

/// What to do with a missing favourite.
pub(crate) const KEEP: i32 = 0;
pub(crate) const REMOVE: i32 = 1;
/// Only its file is missing: keep its folder as the favourite.
pub(crate) const KEEP_FOLDER: i32 = 2;

/// The dialog about a missing favourite was answered (`KEEP`, `REMOVE` or `KEEP_FOLDER`).
pub(crate) fn missing_answered(ui: &AppWindow, answer: i32) {
    ui.set_favourite_missing_visible(false);
    let Some(f) = ASKING.with(|a| a.borrow_mut().take()) else { return };
    match answer {
        REMOVE => {
            change(ui, |a| remove_answered(a, &f));
            mark(&f, Presence::Here);
            ui.set_status(told(format!("Removed {} from the favourites", f.name)).into());
        }
        KEEP_FOLDER => {
            let label = game_label();
            change(ui, |a| keep_folder(a, &f, &label));
            mark(&f, Presence::Here);
        }
        KEEP => {}
        _ => log::debug!("Unknown answer {answer} about a missing favourite"),
    }
}

/// The settings' position of the place of `f`: it may have been renamed or regrouped since the user was asked.
fn place_position(a: &App, f: &Favourite) -> Option<usize> {
    a.cfg.favourites.iter().position(|x| x.same_place(f))
}

/// The user's answer `REMOVE` about the missing favourite `f`.
fn remove_answered(a: &mut App, f: &Favourite) -> bool {
    if let Some(i) = place_position(a, f) {
        a.cfg.favourites.remove(i);
    }
    // Also when it is gone here already: the file may still have it.
    openrage_app::choose_item!(a.cfg, favourites, f.clone());
    true
}

/// The user's answer `KEEP_FOLDER`: the folder of `f` takes its place as the favourite.
fn keep_folder(a: &mut App, f: &Favourite, label: &str) -> bool {
    let Some(i) = place_position(a, f) else { return false };
    let folder = Favourite { file: String::new(), ..f.clone() };
    // The favourite of the file goes, the one of the folder is wanted.
    openrage_app::choose_item!(a.cfg, favourites, f.clone());
    openrage_app::choose_item!(a.cfg, favourites, folder.clone());
    if a.cfg.favourites.iter().any(|x| x.same_place(&folder)) {
        // The folder is a favourite already.
        a.cfg.favourites.remove(i);
        return true;
    }
    let favourite = &mut a.cfg.favourites[i];
    if favourite.name == favourite.file {
        favourite.name = favourites::default_name(&favourite.path, label);
    }
    favourite.file.clear();
    true
}

/// Removes the open game's favourites that were found missing.
pub(crate) fn remove_missing(ui: &AppWindow) {
    let removed = with_app(|a| {
        let Some(game) = a.game_dir.clone() else { return 0 };
        remove_marked(a, |all| all.retain(|f| f.game != game || !missing(f)))
    });
    if removed > 0 {
        save_settings(ui);
        show(ui);
        let what =
            if removed == 1 { "1 missing favourite".to_owned() } else { format!("{removed} missing favourites") };
        ui.set_status(told(format!("Removed {what}")).into());
    }
}

/// Removes favourites with `f` and marks each as removed by the user; how many went.
fn remove_marked(a: &mut App, f: impl FnOnce(&mut Vec<Favourite>)) -> usize {
    let mut left = a.cfg.favourites.clone();
    f(&mut left);
    let gone: Vec<Favourite> = a.cfg.favourites.iter().filter(|x| !left.contains(x)).cloned().collect();
    let count = gone.len();
    for favourite in gone {
        openrage_app::choose_item!(a.cfg, favourites, favourite);
    }
    a.cfg.favourites = left;
    count
}

/// Saves a place as a favourite of `game` as the user's choice. `false` if this copy has it already; the file
/// may not, so the next save brings it back.
fn choose_place(a: &mut App, game: &Path, place: Place, label: &str) -> bool {
    let key = Favourite {
        game: game.to_path_buf(),
        path: place.path.trim_matches('/').to_owned(),
        file: place.file.clone(),
        ..Favourite::default()
    };
    openrage_app::choose_item!(a.cfg, favourites, key);
    favourites::add(&mut a.cfg.favourites, game, place, label)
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
    check(ui);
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
    let main = ui.as_weak();
    win.on_remove_missing(move || with_ui(&main, remove_missing));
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
        missing: missing(f),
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
            missing: row.missing,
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
        win.set_missing_count(rows.iter().filter(|r| r.missing).count() as i32);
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
        Some(choose_place(a, &game, place, &game_label()))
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
            ui.set_status(told(message).into());
        }
        Some(false) => {
            save_settings(ui);
            show(ui);
            ui.set_status(told(format!("{place} is a favourite already")).into());
        }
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
        None => ui.set_status(told("Only a folder or an archive can be a favourite").into()),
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

/// Where the OpenIV import's file dialog starts: the first of these that
/// exists. OpenIV keeps its settings in `%LOCALAPPDATA%\New Technology
/// Studio\OpenIV` (each game's favourites in a folder below `pc`) and the
/// program in `…\Apps\OpenIV`; `%APPDATA%` is tried the same way.
///
/// Every part is joined on its own: a path like `…\Local` + `"New Technology
/// Studio/OpenIV"` has mixed separators, which the Windows file dialog does not
/// parse, and then silently opens wherever it was last.
fn openiv_start_dir(bases: &[PathBuf], game: Option<&str>, exists: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    bases
        .iter()
        .flat_map(|base| {
            let openiv = base.join("New Technology Studio").join("OpenIV");
            let pc = openiv.join("pc");
            let apps = base.join("New Technology Studio").join("Apps").join("OpenIV");
            [openiv_folder(game).map(|f| pc.join(f)), Some(pc), Some(openiv), Some(apps)]
        })
        .flatten()
        .find(|d| exists(d))
}

/// Favourites → Import from OpenIV: asks for its `Favorites.xml` and saves the places in it.
pub(crate) fn import(ui: &AppWindow) {
    let mut dialog = rfd::FileDialog::new()
        .set_title(crate::file_types::text("Import OpenIV's Favorites.xml"))
        .add_filter("Favorites", &["xml"]);
    // Where OpenIV keeps the favourites of the open game, or of all its games if it is none OpenIV knows.
    let game = with_app(|a| a.game_dir.as_deref().and_then(detect::game_name));
    let bases: Vec<PathBuf> =
        ["LOCALAPPDATA", "APPDATA"].iter().filter_map(std::env::var_os).map(PathBuf::from).collect();
    if let Some(dir) = openiv_start_dir(&bases, game, Path::is_dir) {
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
    let added = with_app(|a| places.into_iter().filter(|p| choose_place(a, &game, p.clone(), &label)).count());
    save_settings(ui);
    show(ui);
    let known = if added == found { String::new() } else { format!(" ({} were favourites already)", found - added) };
    ui.set_status(told(format!("Imported {added} of {found} favourites{known}")).into());
}

/// The settings' position of the game's favourite number `index`.
fn position(a: &App, index: i32) -> Option<usize> {
    own(a).get(usize::try_from(index).ok()?).copied()
}

/// Opens the game's favourite number `index` and selects its file, if it names one. If its place or its file
/// is not there any more, asks what to do with the favourite.
pub(crate) fn open(ui: &AppWindow, index: i32) {
    let Some(favourite) = with_app(|a| position(a, index).map(|i| a.cfg.favourites[i].clone())) else { return };
    let (path, gone) = (favourite.path.clone(), favourite.clone());
    let shown = move |ui: &AppWindow| {
        if !favourite.file.is_empty() {
            refresh_files(ui, Some(&favourite.file));
            if ui.get_file_selected() < 0 {
                return open_file(ui, favourite, Presence::FileGone);
            }
        }
        found(ui, &favourite);
    };
    navigate_or(ui, &path, true, shown, move |ui, _| open_file(ui, gone, Presence::Gone));
}

/// Opens the favourite's file by its whole path, as it is not where it was saved. If that does not lead to it either,
/// asks what to do with the favourite (`presence`: what of it is missing).
fn open_file(ui: &AppWindow, favourite: Favourite, presence: Presence) {
    if favourite.file.is_empty() {
        return ask_missing(ui, &favourite, presence);
    }
    let (path, gone) = (whole_path(&favourite), favourite.clone());
    let shown = move |ui: &AppWindow| {
        if ui.get_file_selected() < 0 {
            return ask_missing(ui, &favourite, presence);
        }
        found(ui, &favourite);
    };
    navigate_or(ui, &path, true, shown, move |ui, _| ask_missing(ui, &gone, presence));
}

/// A favourite that was marked as missing is there.
fn found(ui: &AppWindow, favourite: &Favourite) {
    if missing(favourite) {
        mark(favourite, Presence::Here);
        show(ui);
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
    change(ui, |a| {
        let Some(i) = position(a, index) else { return false };
        let removed = a.cfg.favourites.remove(i);
        openrage_app::choose_item!(a.cfg, favourites, removed);
        true
    });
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
        // Confirmed by the user, even when nothing differs here.
        let edited = favourite.clone();
        openrage_app::choose_item!(a.cfg, favourites, edited);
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
            remove_marked(a, |all| {
                favourites::remove_folder(all, &game, path);
            }) > 0
        }
    });
}

#[cfg(test)]
mod tests;
