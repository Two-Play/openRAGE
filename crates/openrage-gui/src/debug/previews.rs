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
