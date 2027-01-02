//! Browsing: the folder tree, the file list, the address bar and the info panel.

use openrage_app::formats::{Edit, Preview};

use crate::*;

mod file_list;

pub(crate) use file_list::listed_row;

pub(crate) fn start_browsing(ui: &AppWindow) {
    plugins::set_game(with_app(|a| a.game_dir.clone()).as_deref());
    let label = with_app(|a| a.game_dir.as_deref().and_then(detect::game_name)).unwrap_or("Game");
    GAME_LABEL.with(|l| *l.borrow_mut() = label.to_owned());
    ui.set_settings_game(label.into());
    ui.set_game_exports(marks::export_menu(&file_types::all_exports()));
    ui.set_settings_game_dir(
        with_app(|a| a.game_dir.as_ref().map(|d| d.display().to_string())).unwrap_or_default().into(),
    );
    ui.set_overlay_folder(overlay_name().into());
    show_write_target(ui);
    ui.set_installed_notice(SharedString::new());
    let mods = with_app(|a| a.game_dir.as_deref().and_then(rage_mods::mods_dir).is_some());
    with_app(|a| a.overlay = mods);
    ui.set_mods_available(mods);
    ui.set_mods_overlay(mods);
    rebuild_tree(ui);
    let title = with_app(|a| {
        let dir = a.game_dir.clone().expect("game dir");
        a.history = History::default();
        let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        format!("{} — {name}", openrage_app::licenses::PRODUCT)
    });
    ui.set_window_title(title.into());
    ui.set_has_world_map(with_app(|a| a.game_dir.as_deref().is_some_and(has_world_map)));
    crate::assets_ui::game_opened(ui);
    start_index_update(ui);
    // GTA VI: its archives are read through once to find their files. That
    // starts now, not when an archive is opened first.
    match with_app(|a| a.game_dir.clone()).filter(|d| detect::game_of(d, &["gta6"]) == Some(Game::Gta6)) {
        Some(dir) => {
            openrage_app::rpf9::index_in_background(&dir);
            crate::names_ui::offer_list(ui);
        }
        None => openrage_app::rpf9::stop_background(),
    }
    refresh_asi(ui);
    refresh_tool_menu(ui);
    refresh_undo(ui);
    navigate(ui, "", true);
    crate::tour::offer_files(ui);
    // Optional start path, e.g. `openrage-gui x64e.rpf/levels/gta5/vehicles.rpf/adder.yft`.
    if let Some(arg) = std::env::args().nth(1) {
        if arg.to_ascii_lowercase().ends_with(".oiv") && Path::new(&arg).is_file() {
            // `openrage-gui package.oiv` (e.g. opened from a file manager): show the install dialog.
            open_package(ui, PathBuf::from(arg));
        } else if arg.to_ascii_lowercase().ends_with(".orp") && Path::new(&arg).is_file() {
            // `openrage-gui plugin.orp`: the plugin install dialog.
            offer_plugin_package(ui, PathBuf::from(arg));
        } else {
            navigate(ui, &arg, true);
        }
    }
}

/// Whether the game's whole map can be shown (Tools → Map of the game): GTA VI, GTA V, RDR2 and GTA IV.
pub(crate) fn has_world_map(dir: &Path) -> bool {
    detect::is_game_dir(dir)
}

pub(crate) fn rebuild_tree(ui: &AppWindow) {
    with_app(|a| {
        if let Some(dir) = a.game_dir.clone() {
            a.tree = Tree::build(&dir, a.keys.clone(), a.overlay);
        }
    });
    refresh_tree(ui, None);
    favourites_ui::show(ui);
}

/// Opens a folder (or archive) in the file list. Listing it can take a while
/// (a nested archive, a texture dictionary or an audio container is decoded),
/// so that runs off the UI thread: the window stays responsive, a slow folder
/// shows "Opening …", and a newer navigation drops the result of an older one.
pub(crate) fn navigate(ui: &AppWindow, path: &str, record: bool) {
    navigate_then(ui, path, record, |_| {});
}

/// [`navigate`], then `then` once the folder is shown (not when listing it
/// failed or a newer navigation took its place).
pub(crate) fn navigate_then(ui: &AppWindow, path: &str, record: bool, then: impl FnOnce(&AppWindow) + Send + 'static) {
    navigate_with(ui, path, record, then, None);
}

/// What to do instead of showing the error when a place is not there (any more).
type NotFound = Box<dyn FnOnce(&AppWindow, RpfError) + Send>;

/// [`navigate_then`], but a place that is not there is left to `not_found` instead of shown as an error: the file
/// list stays as it is (a favourite that was moved or deleted).
pub(crate) fn navigate_or(
    ui: &AppWindow,
    path: &str,
    record: bool,
    then: impl FnOnce(&AppWindow) + Send + 'static,
    not_found: impl FnOnce(&AppWindow, RpfError) + Send + 'static,
) {
    navigate_with(ui, path, record, then, Some(Box::new(not_found)));
}

/// Whether listing failed because the place is not there: not in its archive, or not on the disk.
pub(crate) fn is_not_found(e: &RpfError) -> bool {
    match e {
        RpfError::NotFound(_) => true,
        RpfError::Io(e) => e.kind() == std::io::ErrorKind::NotFound,
        _ => false,
    }
}

fn navigate_with(
    ui: &AppWindow,
    path: &str,
    record: bool,
    then: impl FnOnce(&AppWindow) + Send + 'static,
    not_found: Option<NotFound>,
) {
    log::debug!("Open {path:?}");
    if navigate_special(ui, path, record) {
        then(ui);
        return;
    }
    let Some((dir, keys, overlay, counter)) =
        with_app(|a| a.game_dir.clone().map(|d| (d, a.keys.clone(), a.overlay, Arc::clone(&a.navigate_generation))))
    else {
        return;
    };
    let generation = counter.fetch_add(1, Ordering::Relaxed) + 1;
    // Its row (or, if it has none, the file list) shows a spinner if this takes a moment.
    let loading = loading::begin(ui, loading::Kind::Place(browser::normalize(path)));
    say_opening_later(ui, path, Arc::clone(&counter), generation);
    let weak = ui.as_weak();
    let path = path.to_owned();
    std::thread::spawn(move || {
        let result = browser::list(&dir, &path, keys.clone(), overlay);
        let _ = weak.upgrade_in_event_loop(move |ui| {
            let _loading = loading;
            if counter.load(Ordering::Relaxed) != generation {
                return;
            }
            let Some(result) = hand_not_found(&ui, result, not_found) else { return };
            if show_listing(&ui, result, &dir, keys, overlay, record) {
                then(&ui);
            }
        });
    });
}

/// Says "Opening …" in the status bar if listing `path` is still not done after a moment and no newer navigation
/// took its place.
fn say_opening_later(ui: &AppWindow, path: &str, counter: Arc<AtomicU64>, generation: u64) {
    let weak = ui.as_weak();
    let path = browser::normalize(path);
    slint::Timer::single_shot(Duration::from_millis(200), move || {
        if loading::is_opening_place(&path)
            && counter.load(Ordering::Relaxed) == generation
            && let Some(ui) = weak.upgrade()
        {
            let label = if path.is_empty() { "the game folder" } else { &path };
            ui.set_status(told(format!("Opening {label}…")).into());
        }
    });
}

/// Leaves a place that is not there to `not_found`, if there is one (`None` then); any other result is shown.
fn hand_not_found(
    ui: &AppWindow,
    result: Result<(Listing, Option<String>), RpfError>,
    not_found: Option<NotFound>,
) -> Option<Result<(Listing, Option<String>), RpfError>> {
    match (result, not_found) {
        (Err(e), Some(not_found)) if is_not_found(&e) => {
            ui.set_status(SharedString::new());
            not_found(ui, e);
            update_nav_buttons(ui);
            None
        }
        (result, _) => Some(result),
    }
}

/// [`navigate`] on the UI thread, for code that reads the new listing right
/// away (after writing into an archive, after undo). False when the place cannot be shown.
pub(crate) fn navigate_now(ui: &AppWindow, path: &str, record: bool) -> bool {
    if navigate_special(ui, path, record) {
        return true;
    }
    let Some((dir, keys, overlay)) = with_app(|a| {
        // Drops the result of a navigation still running.
        a.navigate_generation.fetch_add(1, Ordering::Relaxed);
        a.game_dir.clone().map(|d| (d, a.keys.clone(), a.overlay))
    }) else {
        return false;
    };
    let result = browser::list(&dir, path, keys.clone(), overlay);
    show_listing(ui, result, &dir, keys, overlay, record)
}

/// Shows `path` again, or the nearest folder above it that is still there.
pub(crate) fn navigate_nearest(ui: &AppWindow, path: &str) {
    let mut target = path.to_owned();
    while !navigate_now(ui, &target, false) {
        let Some(parent) = browser::parent(&target) else { break };
        target = parent;
    }
}

/// After a change: `path` again (see [`navigate_nearest`]), with the row that was selected.
pub(crate) fn show_again(ui: &AppWindow, path: &str) {
    let selected = |a: &mut App| {
        let l = a.listing.as_ref().filter(|l| l.vpath == path)?;
        Some(l.items.get(a.selected?)?.name.clone())
    };
    let name = with_app(selected);
    navigate_nearest(ui, path);
    let there = |a: &mut App| {
        a.listing.as_ref().is_some_and(|l| l.vpath == path && l.items.iter().any(|i| Some(&i.name) == name.as_ref()))
    };
    if with_app(there) {
        refresh_files(ui, name.as_deref());
    }
}

/// Search results, changes and history are not folders; true when `path` was one.
fn navigate_special(ui: &AppWindow, path: &str, record: bool) -> bool {
    if let Some(query) = browser::search_query(path) {
        start_search(ui, query.to_owned(), record);
    } else if path.trim() == browser::CHANGES_PATH {
        start_changes(ui, record);
    } else if path.trim() == browser::HISTORY_PATH {
        show_history(ui, record);
    } else {
        return false;
    }
    true
}

/// Shows a listed folder (or why it could not be listed); true when shown.
fn show_listing(
    ui: &AppWindow,
    result: Result<(Listing, Option<String>), RpfError>,
    dir: &Path,
    keys: Option<Arc<GtaVKeys>>,
    overlay: bool,
    record: bool,
) -> bool {
    let shown = match result {
        Ok((listing, select)) => {
            let vpath = listing.vpath.clone();
            with_app(|a| {
                if record {
                    a.history.push(&vpath);
                }
                a.listing = Some(listing);
                a.selected = None;
                a.filter.clear();
            });
            ui.set_filter(SharedString::new());
            ui.set_search_mode(false);
            set_location(ui, &vpath);
            let tree_idx = with_app(|a| a.tree.reveal(&vpath, dir, keys, overlay));
            refresh_tree(ui, tree_idx);
            ui.set_location_title(with_app(|a| a.listing.as_ref().map(location_title)).unwrap_or_default().into());
            refresh_files(ui, select.as_deref());
            // The folder's own info, unless the place it was left for is selected (and previewed) in it.
            if select.is_none() || ui.get_file_selected() < 0 {
                show_folder_info(ui);
            }
            ui.set_status(SharedString::new());
            start_folder_diff(ui);
            true
        }
        Err(RpfError::KeysRequired(_)) => {
            show_setup(ui, true);
            false
        }
        Err(e) => {
            show_error(ui, format!("{e}"));
            false
        }
    };
    update_nav_buttons(ui);
    shown
}

pub(crate) fn update_nav_buttons(ui: &AppWindow) {
    with_app(|a| {
        ui.set_can_back(a.history.can_back());
        ui.set_can_forward(a.history.can_forward());
        ui.set_can_up(a.listing.as_ref().is_some_and(|l| browser::parent(&l.vpath).is_some()));
    });
}

pub(crate) fn refresh_tree(ui: &AppWindow, selected: Option<usize>) {
    let opening = loading::Opening::now();
    let rows: Vec<TreeRow> = with_app(|a| {
        a.tree
            .nodes
            .iter()
            .map(|n| {
                let (icon, tint) = badges::icon(&n.name, n.kind);
                TreeRow {
                    name: n.name.clone().into(),
                    path: n.vpath.clone().into(),
                    depth: n.depth as i32,
                    expandable: n.expandable,
                    expanded: n.expanded,
                    icon: icon.into(),
                    tint,
                    archive: n.kind == ItemKind::Archive,
                    opening: opening.has(&n.vpath),
                }
            })
            .collect()
    });
    ui.set_tree_duplicate(duplicate_ui::dup_game().supported);
    ui.set_tree(ModelRc::new(VecModel::from(rows)));
    if let Some(i) = selected {
        ui.set_tree_selected(i as i32);
    } else {
        // Keep the highlight on the node matching the current folder.
        let idx = with_app(|a| {
            let current = a.listing.as_ref()?.vpath.clone();
            a.tree.nodes.iter().position(|n| n.vpath.eq_ignore_ascii_case(&current))
        });
        ui.set_tree_selected(idx.map_or(-1, |i| i as i32));
    }
}

/// The list and the info panel name file types in the window's new language.
pub(crate) fn language_changed(ui: &AppWindow) {
    if with_app(|a| a.listing.is_none()) {
        return;
    }
    refresh_files(ui, None);
    match usize::try_from(ui.get_file_selected()) {
        Ok(row) => select_row(ui, row),
        Err(_) => show_folder_info(ui),
    }
}

/// Rebuilds the file list; optionally selects the item named `select`.
pub(crate) fn refresh_files(ui: &AppWindow, select: Option<&str>) {
    let dup = duplicate_ui::dup_game();
    let (rows, total, selected_row) = with_app(|a| file_list::list(a, select, dup));
    ui.set_files(ModelRc::new(VecModel::from(rows)));
    groups::show(ui);
    ui.set_total_count(total as i32);
    ui.set_sort_column(with_app(|a| a.sort_column));
    ui.set_sort_descending(with_app(|a| a.sort_descending));
    ui.set_file_selected(selected_row.map_or(-1, |r| r as i32));
    marks::show(ui, false);
    groups::show_selection(ui);
    file_list::show_texture_mode(ui, selected_row);
    file_list::show_history_mode(ui);
    file_list::show_archive_mode(ui, selected_row);
    file_list::show_folder_menu(ui);
    if let (Some(row), Some(_)) = (selected_row, select) {
        select_row(ui, row);
    }
    program_icons::show(ui);
}

/// An entry of the context menu on the empty part of the file list: "deselect" (the right click itself),
/// "refresh" or "reveal".
pub(crate) fn folder_action(ui: &AppWindow, action: &str) {
    match action {
        "deselect" => clear_selection(ui),
        "refresh" => {
            if let Some(vpath) = with_app(|a| a.listing.as_ref().map(|l| l.vpath.clone())) {
                navigate(ui, &vpath, false);
            }
        }
        "reveal" => reveal_folder(ui),
        "copy" | "cut" => clipboard_ui::take(ui, action == "cut"),
        "paste" => clipboard_ui::paste(ui),
        "new-archive" => new_archive_ui::ask_here(ui),
        "new-ymap" => new_map_ui::ask(ui, "ymap"),
        "new-ytyp" => new_map_ui::ask(ui, "ytyp"),
        _ => log::warn!("Unknown folder action {action:?}"),
    }
}

/// Nothing selected any more: no row, no marks, and the folder's own info in the panel.
fn clear_selection(ui: &AppWindow) {
    marks::drop_marks(ui);
    let had = with_app(|a| {
        a.pending_viewer = false;
        a.selected.take().is_some()
    });
    if !had && ui.get_file_selected() < 0 {
        return;
    }
    ui.set_file_selected(-1);
    ui.set_image_viewable(false);
    ui.set_history_group(SharedString::new());
    groups::show_selection(ui);
    file_list::show_texture_mode(ui, None);
    file_list::show_archive_mode(ui, None);
    show_folder_info(ui);
}

/// Shows the folder on show in the system's file manager: a folder on disk opens, an archive's folder shows the
/// archive on disk.
fn reveal_folder(ui: &AppWindow) {
    let place = with_app(|a| {
        let l = a.listing.as_ref()?;
        match &l.location {
            Location::Search { .. } | Location::Changes { .. } | Location::History => None,
            Location::Disk(dir) if trash_ui::on_disk(l) => Some(Err(dir.clone())),
            _ => Some(Ok(l.vpath.clone())),
        }
    });
    match place {
        Some(Err(dir)) => {
            if let Err(e) = file_manager::open(&dir) {
                show_error(ui, e);
            }
        }
        Some(Ok(vpath)) => reveal_vpath(ui, &vpath, true),
        None => {}
    }
}

/// The query of the search results on show ("" when the list is something else).
pub(crate) fn shown_search_query() -> String {
    with_app(|a| match a.listing.as_ref().map(|l| &l.location) {
        Some(Location::Search { query, .. }) => query.clone(),
        _ => String::new(),
    })
}

/// Mod status as the UI's mark index (see `Theme.mark-color`).
pub(crate) fn mark_index(mark: Option<Mark>) -> i32 {
    match mark {
        None => 0,
        Some(Mark::Added | Mark::New) => 1,
        Some(Mark::Changed | Mark::Replaced) => 2,
        Some(Mark::ContainsMods) => 3,
        Some(Mark::Removed) => 4,
    }
}

pub(crate) fn is_model_item(item: &Item) -> bool {
    let resource = item.kind == ItemKind::Resource && openrage_app::models::is_model(&item.name);
    (item.kind == ItemKind::Ped || resource) && item.mark != Some(Mark::Removed)
}

/// Items with a large view: models, textures and images.
pub(crate) fn is_viewable(item: &Item) -> bool {
    let lower = item.name.to_ascii_lowercase();
    // GTA VI's height map and mask tiles are shown as pictures.
    const PICTURES: [&str; 4] = [".ytd", ".dds", ".#hdat", ".#msk"];
    is_model_item(item)
        || item.kind == ItemKind::Texture
        || PICTURES.iter().any(|e| lower.ends_with(e))
        || openrage_app::pictures::is_picture(&lower)
}

/// Files a double-click opens in the text editor (binary contents are detected when opening).
/// Those of GTA VI go another way: some of them open as pictures ([`has_gta6_text`]).
pub(crate) fn is_text_file(item: &Item) -> bool {
    let opens = match item.kind {
        ItemKind::File => true,
        // One of GTA IV's with a text form, unless there is more to see of it than its text.
        ItemKind::Resource => {
            openrage_app::gta4::TextForm::of(&item.name).is_some_and(|f| !f.is_xml())
                && !is_clip_dictionary(item)
                && !is_viewable(item)
        }
        _ => false,
    };
    opens && file_types::edit(item) == Edit::Text && !has_gta6_text(item)
}

/// A GTA VI file whose text can be put back (animation filters, height map tiles, …): the editor shows it as text.
/// (Those with an XML, which can be very long, are exported and imported.)
pub(crate) fn has_gta6_text(item: &Item) -> bool {
    matches!(item.kind, ItemKind::File | ItemKind::Resource)
        && item.mark != Some(Mark::Removed)
        && game_label() == "GTA VI"
        && openrage_app::gta6::forms::Form::of(&item.name)
            .is_some_and(|form| form.can_import() && form.extension() == "txt")
}

/// A particle file, whose effects have a window of their own.
pub(crate) fn is_particle_file(item: &Item) -> bool {
    let extension = match file_types::open_game() {
        Some(Game::Gta4) => ".wpfl",
        Some(Game::Gta5(_) | Game::Rdr2) => ".ypt",
        Some(Game::Gta6) => ".#pt",
        None => return false,
    };
    // a resource inside an archive, a plain file when it lies loose in a folder
    matches!(item.kind, ItemKind::Resource | ItemKind::File)
        && item.mark != Some(Mark::Removed)
        && item.name.to_ascii_lowercase().ends_with(extension)
}

/// Whether a double-click on a particle file opens its effects: not where it also holds textures and models to look
/// at (GTA V).
pub(crate) fn opens_effects(item: &Item) -> bool {
    is_particle_file(item) && !matches!(file_types::open_game(), Some(Game::Gta5(_)))
}

/// A GTA IV cutscene (`.cut`): plain text in sections, unlike GTA V's
/// binary metadata of the same extension.
pub(crate) fn is_gta4_cutscene(item: &Item) -> bool {
    item.name.to_ascii_lowercase().ends_with(".cut") && file_types::open_game() == Some(Game::Gta4)
}

/// Binary metadata files, shown as XML.
pub(crate) fn is_meta_file(item: &Item) -> bool {
    file_types::preview(item) == Some(Preview::Xml)
}

/// Double-click navigates into it (or, for search hits and changes, to it).
pub(crate) fn is_openable(item: &Item) -> bool {
    item.vpath.is_some()
        || item.kind.is_container()
        || (item.kind == ItemKind::Resource && browser::is_texture_dict(&item.name) && !opens_effects(item))
        || (item.kind == ItemKind::File && browser::is_audio(&item.name))
}

/// Context-menu entries plugins add for a file.
pub(crate) fn plugin_actions(item: &Item) -> ModelRc<SharedString> {
    let titles = match plugin_target(item) {
        Some(folder) => plugins::action_titles(&item.name, folder),
        None => Vec::new(),
    };
    if titles.is_empty() {
        return ModelRc::default();
    }
    ModelRc::new(VecModel::from(titles.into_iter().map(SharedString::from).collect::<Vec<_>>()))
}

/// Whether plugin actions apply to a list item: `Some(false)` for a file,
/// `Some(true)` for a folder or archive (batch actions), `None` otherwise.
pub(crate) fn plugin_target(item: &Item) -> Option<bool> {
    if item.mark == Some(Mark::Removed) {
        return None;
    }
    match item.kind {
        ItemKind::File | ItemKind::Resource | ItemKind::Ped => Some(false),
        ItemKind::Dir | ItemKind::Archive => Some(true),
        _ => None,
    }
}

pub(crate) fn file_row(item: &Item) -> FileRow {
    let (icon, tint) = badges::icon(&item.name, item.kind);
    let info = file_list::row_info(item);
    let type_name = badges::type_name(&item.name, item.kind);
    FileRow {
        mark: mark_index(item.mark),
        mark_tip: legend::mark_tip(item.mark).into(),
        kind_tip: legend::kind_tip(item, &type_name).into(),
        info_tip: legend::info_tip(item).into(),
        dim: item.mark == Some(Mark::Removed),
        name: item.name.clone().into(),
        icon: icon.into(),
        tint,
        has_picture: false,
        picture: Default::default(),
        opening: false,
        can_open: is_openable(item),
        other_way: container_window::other_way(item),
        can_view: is_viewable(item),
        exports: ModelRc::default(),
        imports: ModelRc::default(),
        is_video: item.kind == ItemKind::File && browser::is_video(&item.name),
        is_folder: item.kind == ItemKind::Dir,
        can_defragment: false,
        can_edit_text: file_types::edit(item) == Edit::Text,
        can_edit_particles: is_particle_file(item),
        is_meta: is_meta_file(item) || file_types::edit(item) == Edit::Xml,
        can_edit_xml: file_types::edit(item) == Edit::Xml,
        can_duplicate: false,
        marked: false,
        inside_exports: ModelRc::default(),
        on_disk: false,
        can_reveal: false,
        plugin_actions: plugin_actions(item),
        kind: file_list::row_kind(item, type_name),
        size: file_list::row_size(item),
        info: info.into(),
    }
}

/// Shows `vpath` in the address bar, as text and as clickable breadcrumbs.
pub(crate) fn set_location(ui: &AppWindow, vpath: &str) {
    ui.set_address(vpath.into());
    ui.set_address_editing(false);
    ui.set_crumbs(ModelRc::new(VecModel::from(crumbs(vpath))));
    search_ui::folder_shown();
}

/// The arrow after a place of the address bar was clicked: lists the folders and archives in it, folders first.
pub(crate) fn show_crumb_children(ui: &AppWindow, vpath: &str) {
    let children = with_app(|a| {
        let game = a.game_dir.clone()?;
        Some(browser::containers(&game, vpath, a.keys.clone(), a.overlay))
    });
    let children: Vec<CrumbChild> = children
        .unwrap_or_default()
        .into_iter()
        .map(|(name, kind)| CrumbChild {
            path: browser::join(vpath, &name).into(),
            label: name.into(),
            archive: kind != ItemKind::Dir,
        })
        .collect();
    ui.set_crumb_children(ModelRc::new(VecModel::from(children)));
}

pub(crate) fn crumbs(vpath: &str) -> Vec<Crumb> {
    let crumb = |label: &str, path: &str| Crumb { label: label.into(), path: path.into() };
    let mut out = vec![crumb(&game_label(), "")];
    if let Some(q) = browser::search_query(vpath) {
        out.push(crumb(&format!("Search: {q}"), vpath));
        return out;
    }
    match vpath.trim() {
        browser::CHANGES_PATH => out.push(crumb("Mod changes", vpath)),
        browser::HISTORY_PATH => out.push(crumb("History", vpath)),
        _ => {
            let mut acc = String::new();
            for part in vpath.split('/').filter(|p| !p.is_empty()) {
                if !acc.is_empty() {
                    acc.push('/');
                }
                acc.push_str(part);
                out.push(crumb(part, &acc));
            }
        }
    }
    // Deep paths: keep the root and the last levels; "…" goes to the hidden parent.
    const KEEP: usize = 5;
    if out.len() > KEEP + 2 {
        let hidden = out[out.len() - KEEP - 1].path.clone();
        let tail = out.split_off(out.len() - KEEP);
        out.truncate(1);
        out.push(crumb("…", &hidden));
        out.extend(tail);
    }
    out
}

/// Heading of the file list: the folder's name, or what the list shows.
pub(crate) fn location_title(l: &Listing) -> String {
    match &l.location {
        Location::Search { query, .. } => format!("Search: {query}"),
        Location::Changes { .. } => "Mod changes".into(),
        Location::History => "History".into(),
        _ => l.vpath.rsplit('/').next().filter(|n| !n.is_empty()).map_or_else(game_label, str::to_owned),
    }
}

thread_local! {
    /// The game's short name, set when browsing starts (read while `APP` may be borrowed).
    static GAME_LABEL: std::cell::RefCell<String> = std::cell::RefCell::new("Game".to_owned());
}

/// Sets the name of the open game for this thread.
pub(crate) fn set_game_label(label: &str) {
    GAME_LABEL.with(|l| *l.borrow_mut() = label.to_owned());
}

/// The game's short name ("GTA V Enhanced", "RDR2"), for the address bar and headings.
pub(crate) fn game_label() -> String {
    GAME_LABEL.with(|l| l.borrow().clone())
}

/// Fills the info panel header and metadata table.
pub(crate) fn set_info(ui: &AppWindow, title: &str, path: &str, meta: &Meta, icon: (&str, slint::Color)) {
    ui.set_info_title(title.into());
    ui.set_info_path(path.into());
    set_meta(ui, meta);
    ui.set_info_icon(icon.0.into());
    ui.set_info_tint(icon.1);
}

pub(crate) fn set_meta(ui: &AppWindow, meta: &Meta) {
    // (A row without a key is a note.)
    let value = |k: &str, v: &str| if k.is_empty() { text(v) } else { v.to_owned() };
    let row = |(k, v): &(String, String)| InfoRow { key: text(k).into(), value: value(k, v).into() };
    let rows: Vec<InfoRow> = meta.iter().map(row).collect();
    ui.set_info_rows(ModelRc::new(VecModel::from(rows)));
}

/// Title, path, rows and icon of the info panel.
type FolderInfo = (String, String, Meta, (&'static str, slint::Color));

/// What a location shows: the whole info panel, or just its own rows (the common
/// title, path, icon and source rows are added around them).
enum Place {
    Whole(FolderInfo),
    Rows(Meta),
}

pub(crate) fn show_folder_info(ui: &AppWindow) {
    // Read before `with_app` below: it would borrow the app state twice.
    let overlay = overlay_name();
    // Whatever the preview showed or was still loading goes: a picture, a model, a sound, a video.
    with_app(|a| a.preview_generation.fetch_add(1, Ordering::SeqCst));
    preview::reset_preview(ui);
    let info = with_app(|a| folder_info(a.listing.as_ref()?, overlay));
    let (title, path, meta, icon) =
        info.unwrap_or_else(|| (String::new(), String::new(), Meta::new(), ("folder", slint::Color::default())));
    ui.set_location_title(title.clone().into());
    set_info(ui, &title, &path, &meta, icon);
}

fn folder_info(l: &Listing, overlay: &str) -> Option<FolderInfo> {
    let name = location_title(l);
    let folder_icon = if l.vpath.to_ascii_lowercase().ends_with(".rpf") {
        badges::icon(&name, ItemKind::Archive)
    } else {
        badges::icon(&name, ItemKind::Dir)
    };
    let mut meta = match place_info(l, &name, overlay) {
        Place::Whole(info) => return Some(info),
        Place::Rows(meta) => meta,
    };
    match l.origin {
        Origin::Mods => meta.push(kv("Source", format!("{} folder (replaces the game's version)", overlay))),
        Origin::Merged => meta.push(kv("Source", "game folder merged with its mods counterpart")),
        Origin::Base => {}
    }
    Some((name, l.vpath.clone(), meta, folder_icon))
}

fn place_info(l: &Listing, name: &str, overlay: &str) -> Place {
    match &l.location {
        Location::Search { query, summary } => {
            Place::Whole((format!("Search: {query}"), String::new(), vec![note(summary)], ("search", badges::NEUTRAL)))
        }
        Location::Changes { summary } => {
            Place::Whole(("Mod changes".into(), String::new(), vec![note(summary)], badges::icon("", ItemKind::Dir)))
        }
        Location::History => Place::Whole((
            "History".into(),
            String::new(),
            vec![note(format!(
                "Every change OpenRAGE made to the {} folder. Select a package entry to uninstall the whole package.",
                overlay
            ))],
            ("history", badges::NEUTRAL),
        )),
        Location::Textures { dict, .. } => Place::Whole(textures_info(l, dict, name)),
        Location::Audio { awc } => {
            Place::Whole((name.to_owned(), l.vpath.clone(), audio_rows(awc), ("audio", badges::NEUTRAL)))
        }
        other => Place::Rows(archive_rows(other)),
    }
}

fn textures_info(l: &Listing, dict: &rage_formats::ytd::TextureDictionary, name: &str) -> FolderInfo {
    // `…/x.wdr/textures`: the textures inside a GTA IV model.
    if let Some(model) = browser::model_of_textures(&l.vpath) {
        let model_name = model.rsplit('/').next().unwrap_or(model);
        return (
            format!("{model_name} — textures"),
            l.vpath.clone(),
            vec![
                kv("Type", "Textures inside a model"),
                kv("Textures", dict.textures.len()),
                note(if openrage_app::textures::is_gta4_model(model) {
                    "Replace a texture to change the model's look. Textures its shaders use \
                     cannot be removed."
                } else {
                    "Replace a texture to change the model's look. The same size (or smaller) \
                     always fits; a larger one only if the model has room for it."
                }),
            ],
            badges::icon(name, ItemKind::Resource),
        );
    }
    (
        name.to_owned(),
        l.vpath.clone(),
        vec![
            kv("Type", text("Texture dictionary")),
            kv("Textures", dict.textures.len()),
            note(
                "Export to DDS… saves the textures as the game has them, with all mipmaps (Extract… does the same); \
                 Export to PNG… saves pictures.",
            ),
        ],
        badges::icon(name, ItemKind::Resource),
    )
}

fn audio_rows(awc: &rage_formats::awc::Awc) -> Meta {
    let mut meta = vec![kv("Type", text("Audio container"))];
    match &awc.stream_format {
        Some(f) => {
            meta.push(kv("Content", format!("one stream with {} channels", f.channels)));
            if let Some(s) = awc.sounds.first() {
                meta.push(kv("Duration", browser::seconds(s.duration_secs())));
            }
        }
        None => meta.push(kv("Sounds", awc.sounds.len())),
    }
    if awc.encrypted {
        meta.push(kv("Encrypted", "yes"));
    }
    meta.push(note("Double-click a sound to play it; Extract… saves WAV files."));
    meta
}

/// The rows of a folder on disk or inside an archive (the other locations show their own panel).
fn archive_rows(location: &Location) -> Meta {
    match location {
        Location::Disk(p) => vec![kv("Type", text("Folder")), kv("On disk", p.display())],
        Location::Rpf8(rpf, _) => {
            let h = rpf.header();
            vec![
                kv("Type", "Inside a Red Dead Redemption 2 archive"),
                kv("Archive", rpf.display_name().rsplit('/').next().unwrap_or_default()),
                kv("Entries", grouped(h.entry_count as usize)),
                note(
                    "Changes go into lml/replace (Lenny's Mod Loader), never into the game's archives. \
                     Names are collected from the game on first use; unnamed files are under hash/.",
                ),
            ]
        }
        Location::Rpf9(rpf, _) => {
            let mut meta = vec![
                kv("Type", if rpf.is_native() { "Inside a GTA VI archive" } else { "Recovered from a GTA VI archive" }),
                kv("Archive", rpf.display_name().rsplit('/').next().unwrap_or_default()),
            ];
            meta.extend(crate::preview::rpf9_archive_info(rpf));
            meta.push(note(
                "The archive is never changed. Imported and replaced files are kept in the mods folder and shown \
                 here in place of the game's; no mod loader is known yet, so the game does not load them.",
            ));
            meta
        }
        Location::Gta4(a, _) => {
            let mut meta = vec![kv("Type", "Inside a GTA IV archive")];
            meta.extend(gta4_archive_info(a));
            meta.push(note(
                "Changes go into the update folder, or into the archive itself with its original kept, as chosen in \
                 Settings. Extract… saves files as stored (resources as RSC5 files, like OpenIV).",
            ));
            meta
        }
        Location::Archive(rpf, _) => vec![
            kv("Type", "Inside an archive"),
            kv("Archive", rpf.name()),
            kv("Encryption", format!("{:?}", rpf.encryption())),
            kv("Entries", grouped(rpf.entries().len())),
        ],
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests;
