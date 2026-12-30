//! Shared set-up of the unit tests: the headless Slint backend, the thread-local app state and scratch folders.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::{APP, AppWindow, Config, initial_app};

thread_local! {
    static HEADLESS: Cell<bool> = const { Cell::new(false) };
}

/// Selects Slint's testing backend for this thread (no window, no GPU).
pub(crate) fn headless() {
    if !HEADLESS.with(|h| h.replace(true)) {
        i_slint_backend_testing::init_no_event_loop();
    }
}

/// Fresh app state with default settings, no game folder and no keys.
pub(crate) fn fresh_app() {
    APP.with(|a| *a.borrow_mut() = Some(initial_app(Config::default(), None, None)));
}

/// A main window on the testing backend, with fresh app state.
pub(crate) fn main_window() -> AppWindow {
    headless();
    fresh_app();
    let ui = AppWindow::new().expect("the main window builds");
    slint::select_bundled_translation("en").expect("English source language");
    ui
}

/// A folder of its own below the workspace's target directory, removed again when dropped.
pub(crate) struct Scratch(PathBuf);

impl Scratch {
    pub(crate) fn new(name: &str) -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("target")
            .join("tmp")
            .join("openrage-gui-tests")
            .join(format!("{name}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch folder");
        Scratch(dir)
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }

    /// Writes `data` to `rel` below the scratch folder (creating the folders) and returns the path.
    pub(crate) fn write(&self, rel: &str, data: &[u8]) -> PathBuf {
        let path = self.0.join(rel);
        std::fs::create_dir_all(path.parent().expect("a parent folder")).expect("folders");
        std::fs::write(&path, data).expect("file");
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A PSO file as GTA V and Red Dead Redemption 2 have them: a structure with the number 2.5.
pub(crate) fn pso() -> Vec<u8> {
    let word = |text: &[u8; 4]| u32::from_be_bytes(*text);
    let fill = word(b"pppp");
    let data = [word(b"PSIN"), 32, fill, fill, 2.5f32.to_bits(), 0, 0, 0];
    let map = [word(b"PMAP"), 40, 1, 0, 0x0001_7070, fill, 0x1234_5678, 16, 0, 16];
    let schema = [word(b"PSCH"), 44, 1, 0x1234_5678, 20, 1, 16, 0, 0x2345_6789, 0x0700_0000, 0];
    [&data[..], &map, &schema].concat().iter().flat_map(|v| v.to_be_bytes()).collect()
}
