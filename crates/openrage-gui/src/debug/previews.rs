//! `OPENRAGE_PREVIEW_PROBE=<file>`: how each file of a list is shown.

use crate::*;

/// Writes one line (separated by tabs) for every virtual path in the file `OPENRAGE_PREVIEW_PROBE` names to that file with
/// `.out` behind its name, and quits: the path, how its preview shows it, and the start of what is shown.
/// `false` if nothing was asked for.
pub(super) fn debug_previews() -> bool {
    let Ok(list) = std::env::var("OPENRAGE_PREVIEW_PROBE") else { return false };
    // (The game opens in the background.)
    slint::Timer::single_shot(Duration::from_secs(8), move || {
        if let Err(e) = probe_list(&list) {
            eprintln!("preview probe: {e:#}");
        }
        let _ = slint::quit_event_loop();
    });
    true
}

fn probe_list(list: &str) -> anyhow::Result<()> {
    use std::io::Write;
    let (game_dir, keys) = with_app(|a| (a.game_dir.clone(), a.keys.clone()));
    let game_dir = game_dir.ok_or_else(|| anyhow::anyhow!("no game folder is open"))?;
    let mut out = File::create(format!("{list}.out"))?;
    for vpath in std::fs::read_to_string(list)?.lines() {
        let (shown, detail) = preview::probe(&game_dir, vpath, keys.clone());
        writeln!(out, "{vpath}\t{shown}\t{}", detail.escape_debug())?;
    }
    Ok(())
}

/// `OPENRAGE_PARTICLES=<particle file>` (+ `OPENRAGE_PARTICLES_EFFECT=<name>`, `OPENRAGE_PARTICLES_TIME=<ms>`): the
/// window of its effects, with that one playing since so long.
pub(super) fn debug_particles(ui: &crate::AppWindow, path: &str) -> bool {
    use slint::{ComponentHandle, Model};
    let Ok(file) = std::env::var("OPENRAGE_PARTICLES") else { return false };
    crate::docs::open_effects(ui, file);
    let Some(win) = crate::particles_ui::newest() else {
        log::error!("no particle window: {}", ui.get_status());
        return false;
    };
    if let Ok(name) = std::env::var("OPENRAGE_PARTICLES_EFFECT") {
        let at = win.get_effects().iter().position(|e| e.title == name.as_str());
        win.invoke_pick_effect(at.unwrap_or(0) as i32);
    }
    let after = std::env::var("OPENRAGE_PARTICLES_TIME").ok().and_then(|s| s.parse().ok()).unwrap_or(1000);
    let path = path.to_owned();
    slint::Timer::single_shot(std::time::Duration::from_millis(after), move || {
        super::save_snapshot_and_quit(Some(win.window().take_snapshot()), &path);
    });
    true
}
