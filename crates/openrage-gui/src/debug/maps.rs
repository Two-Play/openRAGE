//! Debug hooks for map files and cutscenes: open them and capture their 3D scene.

use super::*;

/// `OPENRAGE_MAP=<ymap>` (GTA IV: `.wpl` or a map `.img`): the map file's 3D scene, once its models have loaded.
#[cfg(debug_assertions)]
pub(super) fn debug_map(ui: &AppWindow, path: &str) -> bool {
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
    let (path, main) = (path.to_owned(), ui.as_weak());
    let waiting = std::rc::Rc::new(slint::Timer::default());
    let (started, timer) = (Instant::now(), std::rc::Rc::clone(&waiting));
    waiting.start(slint::TimerMode::Repeated, Duration::from_millis(500), move || {
        if !scene::ready() && started.elapsed() < Duration::from_secs(600) {
            return;
        }
        timer.stop();
        if let Some(ui) = main.upgrade() {
            debug_map_snapshot(&ui, path.clone());
        }
    });
    true
}

#[cfg(debug_assertions)]
fn debug_map_snapshot(ui: &AppWindow, path: String) {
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
    debug_scene_look();
    let flown = debug_route(&to);
    let mut wait = flown + 800 + gap * 1000 * rows.len().saturating_sub(1) as u64;
    let flies = <[f32; 5]>::try_from(to).map(scene::fly_to).is_ok();
    if flies || !rows.is_empty() {
        wait += std::env::var("OPENRAGE_FLY_WAIT").ok().and_then(|s| s.parse().ok()).unwrap_or(20) * 1000;
    }
    let main = ui.as_weak();
    slint::Timer::single_shot(Duration::from_millis(wait), move || {
        // `OPENRAGE_MAP_GLB=<file>`: exports what is shown.
        if let (Some(file), Some(ui)) = (std::env::var_os("OPENRAGE_MAP_GLB"), main.upgrade()) {
            scene::debug_export(&ui, file.into());
        }
        // `OPENRAGE_BENCH=<pictures>`: how long they take.
        if let Some(n) = std::env::var("OPENRAGE_BENCH").ok().and_then(|n| n.parse().ok()) {
            scene::bench(n);
        }
        if let Some(wait) = std::env::var("OPENRAGE_CLOSE").ok().and_then(|s| s.parse().ok()) {
            return debug_close(wait);
        }
        save_snapshot_and_quit(scene::newest().map(|w| w.window().take_snapshot()), &path);
    });
}

/// `OPENRAGE_ROUTE=<x>,<y>,<steps>,<ms>`: from `OPENRAGE_FLY_TO` on, moves the camera by so many metres in so many
/// steps, each that long apart, the second half of them back: for measuring what a flight over the map keeps in memory. How long it takes.
#[cfg(debug_assertions)]
fn debug_route(from: &[f32]) -> u64 {
    let route: Vec<f32> = std::env::var("OPENRAGE_ROUTE")
        .map(|r| r.split(',').filter_map(|v| v.parse().ok()).collect())
        .unwrap_or_default();
    let (&[dx, dy, steps, gap], &[x, y, z, yaw, pitch]) = (route.as_slice(), from) else { return 0 };
    for step in 1..=steps as u64 {
        let away = (step as f32).min(steps - step as f32);
        let place = [x + dx * away, y + dy * away, z, yaw, pitch];
        slint::Timer::single_shot(Duration::from_millis(step * gap as u64), move || scene::fly_to(place));
    }
    (steps * gap) as u64
}

/// `OPENRAGE_CLOSE=<seconds>`: closes the scene as a click on its X does, logs what stays on the
/// graphics card until then, and quits without a picture.
#[cfg(debug_assertions)]
fn debug_close(wait: u64) {
    log::info!("graphics card before closing: {}", crate::gpu::held());
    if let Some(win) = scene::newest() {
        win.window().dispatch_event(slint::platform::WindowEvent::CloseRequested);
    }
    slint::Timer::single_shot(Duration::from_secs(wait), || {
        log::info!("graphics card after closing: {}", crate::gpu::held());
        let _ = slint::quit_event_loop();
    });
}

/// `OPENRAGE_SHADING=<n>`: the n-th way of showing surfaces (1: realistic).
/// `OPENRAGE_SCENE_EXPORT`: the export dialog is open.
#[cfg(debug_assertions)]
fn debug_scene_look() {
    let Some(win) = scene::newest() else { return };
    if let Some(mode) = std::env::var("OPENRAGE_SHADING").ok().and_then(|m| m.parse().ok()) {
        win.set_view_shading(mode);
        win.invoke_view_changed();
    }
    win.set_export_open(std::env::var("OPENRAGE_SCENE_EXPORT").is_ok());
    // `OPENRAGE_TOUR=map:<step>`: the map's tour at that step.
    if let Some(step) = std::env::var("OPENRAGE_TOUR").ok().and_then(|t| t.strip_prefix("map:")?.parse().ok()) {
        win.invoke_start_tour();
        win.set_tour_index(step);
    }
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
pub(super) fn debug_scene(ui: &AppWindow, path: &str) -> bool {
    let Ok(cut) = std::env::var("OPENRAGE_SCENE") else { return false };
    if crate::current_game(&["gta4"]) == Some(openrage_app::batch::Game::Gta4) {
        scene::open_gta4(ui, cut);
    } else if crate::current_game(&["rdr2"]) == Some(openrage_app::batch::Game::Rdr2) {
        scene::open_rdr2(ui, cut);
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
