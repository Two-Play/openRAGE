//! Debug snapshots of the window (`OPENRAGE_DEBUG_*`), for checking the UI without a screen.

#[cfg(debug_assertions)]
use crate::*;

/// Development aid (debug builds only): `OPENRAGE_SNAPSHOT=out.png` saves an
/// image of this window after a few seconds and quits; `OPENRAGE_THEME`
/// (`light`/`dark`), `OPENRAGE_VIEWER`, `OPENRAGE_EDIT`, `OPENRAGE_UNLOCK` and
/// `OPENRAGE_ABOUT` set up the state to capture.
#[cfg(debug_assertions)]
pub(crate) fn debug_snapshot(ui: &AppWindow) {
    if let Ok(theme) = std::env::var("OPENRAGE_THEME") {
        ui.set_theme_mode(theme_mode(Some(&theme)));
    }
    let Ok(path) = std::env::var("OPENRAGE_SNAPSHOT") else { return };
    // `OPENRAGE_OPEN_MODEL=<path>` opens that model in a viewer (give a long `OPENRAGE_SNAPSHOT_DELAY`).
    if let Ok(model) = std::env::var("OPENRAGE_OPEN_MODEL") {
        open_model(ui, model, None);
    }
    // `OPENRAGE_SECTION=<n>` shows that area of the navigation bar (10 = vehicles);
    // `OPENRAGE_ASSET=<n>` opens the details of that card once it is there.
    if let Some(section) = std::env::var("OPENRAGE_SECTION").ok().and_then(|s| s.parse().ok()) {
        ui.invoke_section_chosen(section);
    }
    let weak = ui.as_weak();
    // `OPENRAGE_SNAPSHOT_DELAY=<seconds>`: for folders that open slowly.
    let delay = std::env::var("OPENRAGE_SNAPSHOT_DELAY").ok().and_then(|s| s.parse().ok()).unwrap_or(5);
    slint::Timer::single_shot(Duration::from_secs(delay), move || {
        let Some(ui) = weak.upgrade() else { return };
        debug_viewer(&ui);
        debug_set_state(&ui);
        if let Some(card) = std::env::var("OPENRAGE_ASSET").ok().and_then(|s| s.parse().ok()) {
            ui.invoke_asset_card_chosen(card);
        }
        // `OPENRAGE_ASSET_3D` (with `OPENRAGE_ASSET`): opens that asset in the 3D view and captures it.
        if std::env::var("OPENRAGE_ASSET_3D").is_ok() {
            ui.invoke_asset_open_3d();
            slint::Timer::single_shot(Duration::from_secs(20), move || {
                save_snapshot_and_quit(viewer::newest().map(|v| v.window().take_snapshot()), &path);
            });
            return;
        }
        debug_open_dialogs(&ui);
        debug_select_file(&ui);
        // `OPENRAGE_CLICK=x,y[,right]` clicks there, e.g. to capture a context menu.
        debug_click(ui.window(), "OPENRAGE_CLICK");
        debug_wait_then_snapshot(&ui, path);
    });
}

/// `OPENRAGE_FLY`, `OPENRAGE_EDIT`, `OPENRAGE_PICK_GAME` and `OPENRAGE_CONFIRM_PLUGIN`.
#[cfg(debug_assertions)]
fn debug_set_state(ui: &AppWindow) {
    if std::env::var("OPENRAGE_FLY").is_ok()
        && let Some(v) = viewer::newest()
    {
        v.invoke_toggle_fly();
    }
    // `OPENRAGE_VIEWER_OPTS=edges,points,geometry,bounds,skeleton,help,export,export-picture` switches those on in the viewer
    // (`geometry` switches it off).
    if let Ok(opts) = std::env::var("OPENRAGE_VIEWER_OPTS")
        && let Some(v) = viewer::newest()
    {
        for o in opts.split(',') {
            match o {
                "edges" => v.set_edges(true),
                "points" => v.set_points(true),
                "geometry" => v.set_geometry(false),
                "bounds" => v.set_bounds(true),
                "skeleton" => v.set_skeleton(true),
                "help" => v.set_help_visible(true),
                "export" => v.set_export_open(true),
                "export-picture" => {
                    v.set_export_kind(1);
                    v.set_export_open(true);
                }
                "lod" => v.invoke_lod_next(),
                "lod3" => (0..3).for_each(|_| v.invoke_lod_next()),
                _ => {}
            }
        }
        v.invoke_options_changed();
    }
    if std::env::var("OPENRAGE_EDIT").is_ok() {
        ui.set_edit_mode(true);
    }
    if let Ok(i) = std::env::var("OPENRAGE_PICK_GAME") {
        ui.set_game_chooser_visible(false);
        ui.invoke_game_chosen(i.parse().unwrap_or(0), false);
    }
    // `OPENRAGE_CONFIRM_PLUGIN=1`: press Install in the plugin package dialog.
    if std::env::var("OPENRAGE_CONFIRM_PLUGIN").is_ok() && ui.get_plugin_pkg_visible() {
        ui.invoke_plugin_pkg_confirm();
    }
}

/// `OPENRAGE_FIELD`, `OPENRAGE_SETTINGS`, `OPENRAGE_FAVOURITES`, `OPENRAGE_SETUP` and `OPENRAGE_ABOUT`.
#[cfg(debug_assertions)]
fn debug_open_dialogs(ui: &AppWindow) {
    // `OPENRAGE_FIELD=search|filter`: unfold that field.
    match std::env::var("OPENRAGE_FIELD").as_deref() {
        Ok("search") => ui.invoke_open_search(),
        Ok("filter") => ui.invoke_open_filter(),
        _ => {}
    }
    if let Ok(page) = std::env::var("OPENRAGE_SETTINGS") {
        let tab = ["appearance", "game", "behaviour", "plugins"].iter().position(|t| *t == page).unwrap_or(0);
        ui.invoke_open_settings_at(tab as i32);
    }
    // `OPENRAGE_LIST_FILTER=<text>` filters the file list; `OPENRAGE_PREVIEW=off` hides the preview pane.
    if let Ok(text) = std::env::var("OPENRAGE_LIST_FILTER") {
        ui.set_filter(text.as_str().into());
        ui.invoke_filter_edited(text.into());
    }
    if std::env::var("OPENRAGE_PREVIEW").as_deref() == Ok("off") {
        ui.set_preview_visible(false);
    }
    // `OPENRAGE_LEGEND=<tab>` opens the legend window on that tab (0–3).
    if let Ok(tab) = std::env::var("OPENRAGE_LEGEND") {
        legend::open(ui);
        if let Some(win) = legend::window() {
            win.set_tab(tab.parse().unwrap_or(0));
        }
    }
    // `OPENRAGE_SEARCH=<text>` opens the search window and searches for the text.
    if let Ok(text) = std::env::var("OPENRAGE_SEARCH") {
        search_ui::open(ui, &text);
    }
    // `OPENRAGE_FAVOURITES=1` opens the window that manages the favourites.
    if std::env::var("OPENRAGE_FAVOURITES").is_ok() {
        favourites_ui::open_window(ui);
    }
    // `OPENRAGE_OPEN_WINDOW=<path>` opens a texture dictionary or audio container in its own window.
    if let Ok(vpath) = std::env::var("OPENRAGE_OPEN_WINDOW") {
        if browser::is_audio(&vpath) {
            sound_window::open(ui, &vpath);
        } else {
            texture_window::open(ui, &vpath);
        }
    }
    // `OPENRAGE_SETUP=magic` shows the setup as it is when the game needs a key blob; `running` while it works.
    let setup = std::env::var("OPENRAGE_SETUP").unwrap_or_default();
    if setup == "running" {
        ui.set_setup_visible(true);
        ui.set_setup_running(true);
    }
    if setup == "magic" {
        ui.set_setup_visible(true);
        ui.set_setup_can_cancel(true);
        ui.set_setup_magic_needed(true);
        ui.set_setup_log("GTA5_Enhanced.exe does not contain the NG keys in plain form.\nChoose a CodeWalker key blob (magic.dat) with Browse and press Open, or click Download to get it; the game then opens on its own.".into());
        ui.set_status_error("Cannot open x64e.rpf: the archive is damaged".into());
        ui.set_status("Cannot open x64e.rpf: the archive is damaged".into());
    }
    // `OPENRAGE_ABOUT=<tab>` opens the About dialog on that tab (0–2).
    if let Ok(tab) = std::env::var("OPENRAGE_ABOUT") {
        ui.invoke_about_open();
        ui.set_about_tab(tab.parse().unwrap_or(0));
    }
}

/// `OPENRAGE_SELECT=<name>` selects that file, then `OPENRAGE_PLAY` / `OPENRAGE_PLUGIN_RUN` act on it.
#[cfg(debug_assertions)]
fn debug_select_file(ui: &AppWindow) {
    let Ok(name) = std::env::var("OPENRAGE_SELECT") else { return };
    let row = with_app(|a| {
        let l = a.listing.as_ref()?;
        a.visible.iter().position(|&i| l.items[i].name.eq_ignore_ascii_case(&name))
    });
    let Some(row) = row else { return };
    select_row(ui, row);
    // `OPENRAGE_PLAY=1` plays the selected sound or video.
    if std::env::var("OPENRAGE_PLAY").is_ok() {
        with_app(|a| a.play_when_ready = true);
    }
    // `OPENRAGE_PLUGIN_RUN=<n>` runs the selected file's n-th plugin action.
    if let Ok(i) = std::env::var("OPENRAGE_PLUGIN_RUN") {
        row_action(ui, row, &format!("plugin:{i}"));
    }
}

/// Wait (up to a minute) until the models for a clip dictionary are found, then take the snapshot.
#[cfg(debug_assertions)]
fn debug_wait_then_snapshot(ui: &AppWindow, path: String) {
    let waiting = std::rc::Rc::new(slint::Timer::default());
    let started = Instant::now();
    let (weak, timer) = (ui.as_weak(), std::rc::Rc::clone(&waiting));
    waiting.start(slint::TimerMode::Repeated, Duration::from_millis(250), move || {
        let loading =
            std::env::var("OPENRAGE_NO_WAIT").is_err() && weak.upgrade().is_some_and(|ui| ui.get_preview_loading());
        if (with_app(|a| a.suggest_pending || a.busy) || loading) && started.elapsed() < Duration::from_secs(60) {
            return;
        }
        timer.stop();
        if let Some(ui) = weak.upgrade() {
            debug_snapshot_rest(&ui, path.clone());
        }
    });
}

/// The viewer part of [`debug_snapshot`]: `OPENRAGE_VIEWER` opens the selected
/// model, then the viewer hooks run.
#[cfg(debug_assertions)]
pub(crate) fn debug_viewer(ui: &AppWindow) {
    if std::env::var("OPENRAGE_VIEWER").is_ok() {
        open_viewer(ui);
    }
    if let Some(v) = viewer::newest() {
        if let Ok(tab) = std::env::var("OPENRAGE_TAB") {
            v.set_panel_tab(tab.parse().unwrap_or(0));
        }
        // `OPENRAGE_OUTFIT=<n>`: an RDR2 ped's outfit (loads in the background).
        if let Ok(n) = std::env::var("OPENRAGE_OUTFIT") {
            let n = n.parse().unwrap_or(0);
            v.set_outfit_index(n);
            v.invoke_outfit_selected(n);
        }
        // `OPENRAGE_ANIM_SEARCH=<text or .ycd path>` fills the clip dictionary results first.
        if let Ok(text) = std::env::var("OPENRAGE_ANIM_SEARCH") {
            v.invoke_anim_search(text.into());
        }
        if let Ok(spec) = std::env::var("OPENRAGE_ANIM") {
            use slint::Model;
            let (result, clip) = spec.split_once(':').unwrap_or(("0", "walk"));
            v.invoke_anim_open(result.parse().unwrap_or(0));
            let rows = v.get_anim_clips();
            if let Some(i) = (0..rows.row_count()).find(|&i| rows.row_data(i).is_some_and(|r| r.name == clip)) {
                v.invoke_anim_select(i as i32);
            }
            // `OPENRAGE_ANIM_AT=<0..1>`: pause there (a share of the clip).
            if let Ok(at) = std::env::var("OPENRAGE_ANIM_AT") {
                v.invoke_anim_toggle();
                v.invoke_anim_seek(at.parse().unwrap_or(0.0));
            }
        }
        if let Ok(hex) = std::env::var("OPENRAGE_PAINT") {
            use slint::Model;
            let rows = v.get_materials();
            for i in 0..rows.row_count() {
                if rows.row_data(i).is_some_and(|r| r.label == "Primary paint") {
                    v.invoke_material_hex(i as i32, hex.clone().into());
                }
            }
        }
    }
}

/// Writes `snap` as a PNG to `path` (if it was taken) and quits.
#[cfg(debug_assertions)]
fn save_snapshot_and_quit<E>(snap: Option<Result<slint::SharedPixelBuffer<slint::Rgba8Pixel>, E>>, path: &str) {
    if let Some(Ok(img)) = snap {
        let _ = rage_formats::png(img.width(), img.height(), img.as_bytes()).map(|png| std::fs::write(path, png));
    }
    let _ = slint::quit_event_loop();
}

/// The part of [`debug_snapshot`] after selecting a file.
#[cfg(debug_assertions)]
pub(crate) fn debug_snapshot_rest(ui: &AppWindow, path: String) {
    if debug_tool(ui, &path) || debug_asi(ui, &path) {
        return;
    }
    // A file selected by `OPENRAGE_SELECT` opens in the viewer only now.
    if viewer::newest().is_none() && std::env::var("OPENRAGE_SELECT").is_ok() {
        debug_viewer(ui);
    }
    debug_open_windows(ui);
    if debug_cast(&path) || debug_map(ui, &path) || debug_scene(ui, &path) {
        return;
    }
    debug_final_snapshot(ui, path);
}

/// `OPENRAGE_TOOL=<n>`: the n-th plugin tool's window (`OPENRAGE_TOOL_SET=<i>=<value>`
/// types into its i-th field first).
#[cfg(debug_assertions)]
fn debug_tool(ui: &AppWindow, path: &str) -> bool {
    let Ok(n) = std::env::var("OPENRAGE_TOOL") else { return false };
    open_tool(ui, n.parse().unwrap_or(0));
    if let Some(win) = newest_tool_window()
        && let Ok(set) = std::env::var("OPENRAGE_TOOL_SET")
        && let Some((i, value)) = set.split_once('=')
    {
        win.invoke_changed(i.parse().unwrap_or(0), value.into());
    }
    let path = path.to_owned();
    slint::Timer::single_shot(Duration::from_millis(2500), move || {
        save_snapshot_and_quit(newest_tool_window().map(|w| w.window().take_snapshot()), &path);
    });
    true
}

/// `OPENRAGE_ASI`: the ASI mods window instead of the explorer.
#[cfg(debug_assertions)]
fn debug_asi(ui: &AppWindow, path: &str) -> bool {
    if std::env::var("OPENRAGE_ASI").is_err() {
        return false;
    }
    open_asi_window(ui);
    let path = path.to_owned();
    slint::Timer::single_shot(Duration::from_millis(800), move || {
        save_snapshot_and_quit(asi_window().map(|w| w.window().take_snapshot()), &path);
    });
    true
}

#[cfg(debug_assertions)]
fn debug_open_windows(ui: &AppWindow) {
    if let Ok(i) = std::env::var("OPENRAGE_SUGGEST") {
        ui.invoke_suggestion_open(i.parse().unwrap_or(0));
    }
    if std::env::var("OPENRAGE_HISTORY").is_ok() {
        history::open(ui);
    }
    if let Ok(path) = std::env::var("OPENRAGE_EDITOR") {
        open_editor(ui, path);
    }
    if let Ok(path) = std::env::var("OPENRAGE_TEXT") {
        open_text_file(ui, path);
    }
    if let Ok(path) = std::env::var("OPENRAGE_XML") {
        open_xml_view(ui, path);
    }
    if std::env::var("OPENRAGE_UNLOCK").is_ok() {
        ui.set_unlock_visible(true);
    }
}

/// `OPENRAGE_CAST=<row>` with `OPENRAGE_XML=<cut>`: press that actor's Play animation.
#[cfg(debug_assertions)]
fn debug_cast(path: &str) -> bool {
    let Ok(row) = std::env::var("OPENRAGE_CAST") else { return false };
    if let Some(x) = xmlview::newest() {
        x.invoke_play_actor(row.parse().unwrap_or(0));
    }
    let path = path.to_owned();
    slint::Timer::single_shot(Duration::from_secs(20), move || {
        save_snapshot_and_quit(viewer::newest().map(|v| v.window().take_snapshot()), &path);
    });
    true
}

/// `OPENRAGE_MAP=<ymap>` (GTA IV: `.wpl` or a map `.img`): the map file's 3D scene, once its models have loaded.
#[cfg(debug_assertions)]
fn debug_map(ui: &AppWindow, path: &str) -> bool {
    let Ok(map) = std::env::var("OPENRAGE_MAP") else { return false };
    let lower = map.to_ascii_lowercase();
    if lower.ends_with(".wpl") || lower.ends_with(".img") {
        scene::open_map(ui, map);
    } else if lower == "world" {
        scene::open_map(ui, String::new()); // GTA VI's whole map
    } else {
        open_xml_view(ui, map);
        if let Some(x) = xmlview::newest() {
            x.invoke_show_map();
        }
    }
    let path = path.to_owned();
    let waiting = std::rc::Rc::new(slint::Timer::default());
    let (started, timer) = (Instant::now(), std::rc::Rc::clone(&waiting));
    waiting.start(slint::TimerMode::Repeated, Duration::from_millis(500), move || {
        if !scene::ready() && started.elapsed() < Duration::from_secs(600) {
            return;
        }
        timer.stop();
        debug_map_snapshot(path.clone());
    });
    true
}

#[cfg(debug_assertions)]
fn debug_map_snapshot(path: String) {
    // `OPENRAGE_FLY_TO=x,y,z,yaw,pitch`, and `OPENRAGE_FLY_WAIT=<s>` for the details to load.
    let to: Vec<f32> = std::env::var("OPENRAGE_FLY_TO")
        .map(|t| t.split(',').filter_map(|v| v.parse().ok()).collect())
        .unwrap_or_default();
    // `OPENRAGE_MORE=interiors,0,-0,…`: the rows of "Load as well" switched on (`-`: off; `interiors`:
    // all of those) one after the other, `OPENRAGE_MORE_GAP` seconds apart.
    let rows: Vec<String> =
        std::env::var("OPENRAGE_MORE").map(|m| m.split(',').map(str::to_owned).collect()).unwrap_or_default();
    let gap: u64 = std::env::var("OPENRAGE_MORE_GAP").ok().and_then(|s| s.parse().ok()).unwrap_or(0);
    for (n, row) in rows.iter().cloned().enumerate() {
        slint::Timer::single_shot(Duration::from_secs(gap * n as u64), move || switch_row(&row));
    }
    let mut wait = 800 + gap * 1000 * rows.len().saturating_sub(1) as u64;
    let flies = <[f32; 5]>::try_from(to).map(scene::fly_to).is_ok();
    if flies || !rows.is_empty() {
        wait += std::env::var("OPENRAGE_FLY_WAIT").ok().and_then(|s| s.parse().ok()).unwrap_or(20) * 1000;
    }
    slint::Timer::single_shot(Duration::from_millis(wait), move || {
        // `OPENRAGE_BENCH=<pictures>`: how long they take.
        if let Some(n) = std::env::var("OPENRAGE_BENCH").ok().and_then(|n| n.parse().ok()) {
            scene::bench(n);
        }
        save_snapshot_and_quit(scene::newest().map(|w| w.window().take_snapshot()), &path);
    });
}

/// Switches a row of "Load as well" as [`debug_map_snapshot`] reads it.
#[cfg(debug_assertions)]
fn switch_row(row: &str) {
    use slint::Model;
    let Some(win) = scene::newest() else { return };
    let (name, on) = row.strip_prefix('-').map_or((row, true), |off| (off, false));
    // The interiors are the rows from the one headed so.
    let rows: Vec<crate::ViewExtra> = win.get_view_extras().iter().collect();
    let first = rows.iter().position(|r| !r.head.is_empty()).unwrap_or(rows.len());
    for i in 0..rows.len() {
        if name.parse() == Ok(i) || (name == "interiors" && i >= first) {
            win.invoke_view_extra_toggled(i as i32, on);
        }
    }
}

/// Takes the picture of the scene window after `delay`, then quits.
#[cfg(debug_assertions)]
fn scene_snapshot_after(delay: Duration, path: String) {
    slint::Timer::single_shot(delay, move || {
        save_snapshot_and_quit(scene::newest().map(|w| w.window().take_snapshot()), &path);
    });
}

/// `OPENRAGE_SCENE=<cut>` (+ `OPENRAGE_SCENE_TIME`, `OPENRAGE_FREE`): the whole cutscene.
/// `OPENRAGE_SCENE_SNAP_AT=<ms>` takes the picture that soon (while loading);
/// `OPENRAGE_SCENE_PLAY=<s>` plays that long and quits without a picture.
#[cfg(debug_assertions)]
fn debug_scene(ui: &AppWindow, path: &str) -> bool {
    let Ok(cut) = std::env::var("OPENRAGE_SCENE") else { return false };
    if with_app(|a| a.game_dir.as_deref().is_some_and(openrage_app::gta4::is_gta4_dir)) {
        scene::open_gta4(ui, cut);
    } else {
        open_xml_view(ui, cut);
        if let Some(x) = xmlview::newest() {
            x.invoke_play_scene();
        }
    }
    if let Ok(at) = std::env::var("OPENRAGE_SCENE_SNAP_AT") {
        scene_snapshot_after(Duration::from_millis(at.parse().unwrap_or(1000)), path.to_owned());
        return true;
    }
    let path = path.to_owned();
    let waiting = std::rc::Rc::new(slint::Timer::default());
    let (started, timer) = (Instant::now(), std::rc::Rc::clone(&waiting));
    waiting.start(slint::TimerMode::Repeated, Duration::from_millis(500), move || {
        if !scene::ready() && started.elapsed() < Duration::from_secs(180) {
            return;
        }
        timer.stop();
        debug_scene_ready(&path);
    });
    true
}

#[cfg(debug_assertions)]
fn debug_scene_ready(path: &str) {
    if let Ok(secs) = std::env::var("OPENRAGE_SCENE_PLAY") {
        slint::Timer::single_shot(Duration::from_secs(secs.parse().unwrap_or(10)), || {
            let _ = slint::quit_event_loop();
        });
        return;
    }
    let time = std::env::var("OPENRAGE_SCENE_TIME").ok().and_then(|t| t.parse().ok()).unwrap_or(0.0);
    scene::debug_pose(time, std::env::var("OPENRAGE_FREE").is_ok());
    scene_snapshot_after(Duration::from_millis(800), path.to_owned());
}

/// The snapshot of whichever window is in front, after a short wait.
#[cfg(debug_assertions)]
fn debug_final_snapshot(ui: &AppWindow, path: String) {
    let weak = ui.as_weak();
    // An outfit loading in the background needs a few more seconds.
    // `OPENRAGE_FINAL_WAIT=<seconds>`: for windows that open slowly.
    let asked = std::env::var("OPENRAGE_FINAL_WAIT").ok().and_then(|s| s.parse().ok());
    let wait = asked.unwrap_or(if std::env::var("OPENRAGE_OUTFIT").is_ok() { 30 } else { 2 });
    slint::Timer::single_shot(Duration::from_secs(wait), move || {
        let Some(ui) = weak.upgrade() else { return };
        match front_window_snapshot(&ui) {
            Ok(img) => {
                let _ =
                    rage_formats::png(img.width(), img.height(), img.as_bytes()).map(|png| std::fs::write(&path, png));
            }
            Err(e) => log::error!("snapshot failed: {e}"),
        }
        let _ = slint::quit_event_loop();
    });
}

#[cfg(debug_assertions)]
fn front_window_snapshot(ui: &AppWindow) -> Result<slint::SharedPixelBuffer<slint::Rgba8Pixel>, slint::PlatformError> {
    match (viewer::newest(), editor::newest(), history::window()) {
        _ if let Some(l) = legend::window().filter(|l| l.window().is_visible()) => l.window().take_snapshot(),
        _ if let Some(s) = search_ui::window().filter(|s| s.window().is_visible()) => s.window().take_snapshot(),
        _ if let Some(s) = settings_ui::window().filter(|s| s.window().is_visible()) => s.window().take_snapshot(),
        _ if let Some(f) = favourites_ui::window().filter(|f| f.window().is_visible()) => {
            debug_click(f.window(), "OPENRAGE_WINDOW_CLICK");
            f.window().take_snapshot()
        }
        _ if let Some(t) = texture_window::newest() => {
            // `OPENRAGE_TEXTURE_VIEW=grid,original,alpha` switches those on first.
            let view = std::env::var("OPENRAGE_TEXTURE_VIEW").unwrap_or_default();
            t.set_grid(view.contains("grid"));
            t.set_original_size(view.contains("original"));
            t.set_alpha_background(view.contains("alpha"));
            debug_click(t.window(), "OPENRAGE_WINDOW_CLICK");
            t.window().take_snapshot()
        }
        _ if let Some(s) = sound_window::newest() => {
            debug_click(s.window(), "OPENRAGE_WINDOW_CLICK");
            s.window().take_snapshot()
        }
        _ if let Some(p) = player::newest() => p.window().take_snapshot(),
        _ if let Some(x) = xmlview::newest() => debug_xml_snapshot(&x),
        (Some(v), ..) => {
            debug_click(v.window(), "OPENRAGE_WINDOW_CLICK");
            v.window().take_snapshot()
        }
        (None, Some(e), _) => {
            debug_click(e.window(), "OPENRAGE_WINDOW_CLICK");
            e.window().take_snapshot()
        }
        (None, None, Some(h)) => h.window().take_snapshot(),
        (None, None, None) => ui.window().take_snapshot(),
    }
}

#[cfg(debug_assertions)]
fn debug_xml_snapshot(x: &XmlWindow) -> Result<slint::SharedPixelBuffer<slint::Rgba8Pixel>, slint::PlatformError> {
    if let Ok(tab) = std::env::var("OPENRAGE_TAB") {
        x.set_tab(tab.parse().unwrap_or(0));
    }
    if let Ok(filter) = std::env::var("OPENRAGE_FILTER") {
        x.set_filter(filter.clone().into());
        x.invoke_filter_edited(filter.into());
    }
    // `OPENRAGE_NODE_ACTION=row,action` runs a tree row's menu action.
    if let Ok(spec) = std::env::var("OPENRAGE_NODE_ACTION")
        && let Some((row, action)) = spec.split_once(',')
    {
        if action == "select" {
            x.invoke_select(row.parse().unwrap_or(0));
        } else {
            x.invoke_node_action(row.parse().unwrap_or(0), action.into());
        }
    }
    // `OPENRAGE_WINDOW_CLICK=x,y[,right]` clicks into this window first.
    debug_click(x.window(), "OPENRAGE_WINDOW_CLICK");
    x.window().take_snapshot()
}

/// Clicks into a window at `x,y[,right]` read from the environment variable `var`.
#[cfg(debug_assertions)]
pub(crate) fn debug_click(w: &slint::Window, var: &str) {
    let Ok(at) = std::env::var(var) else { return };
    let parts: Vec<&str> = at.split(',').map(str::trim).collect();
    if let [x, y, rest @ ..] = parts.as_slice()
        && let (Ok(x), Ok(y)) = (x.parse::<f32>(), y.parse::<f32>())
    {
        use slint::platform::{PointerEventButton, WindowEvent};
        let button = if rest.first() == Some(&"right") { PointerEventButton::Right } else { PointerEventButton::Left };
        let position = slint::LogicalPosition::new(x, y);
        w.dispatch_event(WindowEvent::PointerMoved { position });
        w.dispatch_event(WindowEvent::PointerPressed { position, button });
        w.dispatch_event(WindowEvent::PointerReleased { position, button });
    }
}

/// The start window in debug builds: `OPENRAGE_LAUNCHER_PICK=<n>` chooses the
/// n-th game after a second; otherwise, with `OPENRAGE_SNAPSHOT=<png>` set, a
/// picture of it is saved there and the program quits.
#[cfg(debug_assertions)]
pub(crate) fn debug_launcher(win: &LauncherWindow) {
    let pick = std::env::var("OPENRAGE_LAUNCHER_PICK").ok();
    let snapshot = std::env::var("OPENRAGE_SNAPSHOT").ok();
    if pick.is_none() && snapshot.is_none() {
        return;
    }
    let w = win.as_weak();
    slint::Timer::single_shot(Duration::from_secs(1), move || {
        let Some(win) = w.upgrade() else { return };
        if let Some(i) = &pick {
            // As a click does: the window shows that it is opening the game.
            // A number, or part of the game's name ("Enhanced"): the list's order is not always the same.
            let games = win.get_games();
            // The name itself first: "GTA V" is part of "GTA VI" and of "GTA V Enhanced".
            let named = |same: &dyn Fn(&str) -> bool| {
                (0..slint::Model::row_count(&games))
                    .find(|&k| slint::Model::row_data(&games, k).is_some_and(|g| same(g.name.as_str())))
            };
            let by_name = named(&|n| n == i.as_str()).or_else(|| named(&|n| n.contains(i.as_str())));
            let i: i32 = i.parse().unwrap_or_else(|_| by_name.unwrap_or(0) as i32);
            let name = slint::Model::row_data(&win.get_games(), i.max(0) as usize).map(|g| g.name).unwrap_or_default();
            win.set_loading(format!("Opening {name}…").into());
            win.invoke_chosen(i, false);
        } else if let Some(path) = &snapshot {
            // `OPENRAGE_LAUNCHER_LOADING=<text>`: the window as it looks after a click.
            if let Ok(text) = std::env::var("OPENRAGE_LAUNCHER_LOADING") {
                win.set_loading(text.into());
            }
            if let Ok(img) = win.window().take_snapshot() {
                let _ =
                    rage_formats::png(img.width(), img.height(), img.as_bytes()).map(|png| std::fs::write(path, png));
            }
            crate::gpu::shutdown();
            std::process::exit(0);
        }
    });
}
