//! The window that says a game file is being copied before its first change: the archive copied into the
//! overlay folder (so the game's own files stay untouched), or its original kept before it is changed in place.
//! Copying a large archive takes a while; the copy runs in the background with the change, and the window shows
//! how far it is by the size of the file being written. It closes when the change is done ([`hide`], from
//! [`set_busy`]).

use openrage_app::install::{self, Dest, FirstCopy};

use crate::*;

thread_local! {
    /// The copies on show and the timer that follows them.
    static WATCH: RefCell<Option<(Vec<FirstCopy>, slint::Timer)>> = const { RefCell::new(None) };
}

/// How often the progress is read from the file being written.
const POLL: Duration = Duration::from_millis(150);

/// The copies the first changes to the top-level archives of `vpaths` at `dest` make (each archive once).
pub(crate) fn first_copies<'a>(
    game_dir: &Path,
    vpaths: impl IntoIterator<Item = &'a str>,
    dest: Dest,
) -> Vec<FirstCopy> {
    let mut archives: Vec<String> = Vec::new();
    for vpath in vpaths {
        if let Some(t) = install::split(game_dir, vpath)
            && !archives.iter().any(|a| a.eq_ignore_ascii_case(&t.archive))
        {
            archives.push(t.archive);
        }
    }
    archives.iter().filter_map(|a| install::first_copy(game_dir, a, dest)).collect()
}

/// Opens the window for `copies` (nothing when there are none) and follows their progress.
pub(crate) fn show(ui: &AppWindow, copies: Vec<FirstCopy>) {
    let Some(first) = copies.first() else { return };
    let total: u64 = copies.iter().map(|c| c.size).sum();
    let name = first.rel.rsplit('/').next().unwrap_or(&first.rel).to_owned();
    ui.set_copy_name(name.into());
    ui.set_copy_more((copies.len() - 1) as i32);
    ui.set_copy_size(human_size(total).into());
    ui.set_copy_to_overlay(first.to_overlay);
    ui.set_copy_progress(0.0);
    ui.set_copy_visible(true);
    let timer = slint::Timer::default();
    let weak = ui.as_weak();
    timer.start(slint::TimerMode::Repeated, POLL, move || {
        if let Some(ui) = weak.upgrade() {
            refresh(&ui);
        }
    });
    WATCH.with(|w| *w.borrow_mut() = Some((copies, timer)));
}

/// How far the copies are, 0..1: the bytes written so far (a finished copy no longer has its partial file and
/// counts as done once anything after it has started).
pub(crate) fn progress(copies: &[FirstCopy]) -> f32 {
    let total: u64 = copies.iter().map(|c| c.size).sum();
    if total == 0 {
        return 0.0;
    }
    let written: u64 = copies.iter().map(|c| c.partial.metadata().map_or(0, |m| m.len().min(c.size))).sum();
    written as f32 / total as f32
}

/// Reads the progress again; it never goes back (a finished copy's partial file is renamed).
pub(crate) fn refresh(ui: &AppWindow) {
    let Some(now) = WATCH.with(|w| w.borrow().as_ref().map(|(copies, _)| progress(copies))) else { return };
    if now > ui.get_copy_progress() {
        ui.set_copy_progress(now);
    }
}

/// Closes the window (the change it was copying for is done or failed).
pub(crate) fn hide(ui: &AppWindow) {
    WATCH.with(|w| w.borrow_mut().take());
    ui.set_copy_visible(false);
}

#[cfg(test)]
mod tests;
