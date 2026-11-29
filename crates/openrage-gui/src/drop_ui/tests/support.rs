//! Helpers of the drop tests: dropping files on the window and waiting for the background copy.

use super::super::*;
use crate::util::test_support::*;

/// Drops `paths` on the file list, as the list's `DropArea` reports it.
pub(super) fn drop_on(ui: &AppWindow, paths: &[PathBuf]) {
    let mut transfer = slint::DataTransfer::default();
    transfer.set_file_paths(paths);
    ui.invoke_files_dropped(transfer);
}

/// Waits (up to ten seconds) until `done` holds; the copy runs on a worker thread.
pub(super) fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(10), "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Files to drop, outside the game folder: `drop/<rel>` for each `(rel, content)`.
pub(super) fn outside(s: &Scratch, files: &[(&str, &str)]) -> Vec<PathBuf> {
    files.iter().map(|(rel, data)| s.write(&format!("drop/{rel}"), data.as_bytes())).collect()
}

/// A GTA V game folder (see [`game_folder`]) open in a window, at `vpath`.
pub(super) fn window_at(s: &Scratch, vpath: &str) -> AppWindow {
    install_app(Some(&game_path(s)));
    let ui = headless();
    crate::callbacks::wire_archive(&ui);
    navigate_now(&ui, vpath, true);
    ui
}

/// The text of a file below the game folder, if it is there.
pub(super) fn game_file(s: &Scratch, rel: &str) -> Option<String> {
    std::fs::read_to_string(game_path(s).join(rel)).ok()
}

/// The newest journal entry's description, if any.
pub(super) fn newest_change(s: &Scratch) -> Option<String> {
    let journal = openrage_app::journal::Journal::new(&game_path(s).join("mods"));
    journal.entries().ok()?.into_iter().next().map(|e| e.description)
}
