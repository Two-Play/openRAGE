//! Extracting files to disk.

use std::thread::JoinHandle;

use crate::*;

pub(crate) fn start_extract(ui: &AppWindow) {
    if batch_ui::extract_marked(ui) {
        return;
    }
    if with_app(|a| matches!(a.listing.as_ref().map(|l| &l.location), Some(Location::Textures { .. }))) {
        export_textures(ui, false);
        return;
    }
    if with_app(|a| matches!(a.listing.as_ref().map(|l| &l.location), Some(Location::Audio { .. }))) {
        export_sounds(ui);
        return;
    }
    if extract_gta4(ui) || extract_rdr2(ui) || extract_gta6(ui) {
        return;
    }
    match with_app(|a| archive_target(a)) {
        Some((rpf, id)) => extract_archive_entry(ui, rpf, id),
        // What is on disk, and hits from anywhere, by their paths.
        None => batch_ui::extract_as(ui, "raw"),
    }
}

/// GTA IV: the selected entry, or the whole folder. True when it handled the request.
fn extract_gta4(ui: &AppWindow) -> bool {
    let gta4 = with_app(|a| {
        let listing = a.listing.as_ref()?;
        let item = a.selected.map(|s| &listing.items[s]);
        match (&listing.location, item) {
            (Location::Gta4(arc, dir), Some(item)) => arc.find_child(*dir, &item.name).map(|i| (Arc::clone(arc), i)),
            (Location::Gta4(arc, dir), None) => Some((Arc::clone(arc), *dir)),
            _ => None,
        }
    });
    let Some((arc, id)) = gta4 else { return false };
    spawn_extract(ui, move |out, cancel, progress| openrage_app::gta4::extract(&arc, id, out, cancel, progress));
    true
}

/// Red Dead Redemption 2: the selected file or folder, or the whole folder. True when it handled the request.
fn extract_rdr2(ui: &AppWindow) -> bool {
    let rdr2 = with_app(|a| {
        let listing = a.listing.as_ref()?;
        let Location::Rpf8(rpf, dir) = &listing.location else { return None };
        let item = a.selected.map(|s| &listing.items[s]);
        Some(match item {
            Some(item) if item.kind == ItemKind::Dir => (Arc::clone(rpf), browser::join(dir, &item.name), None),
            Some(item) => (Arc::clone(rpf), dir.clone(), rpf.find(&browser::join(dir, &item.name))),
            None => (Arc::clone(rpf), dir.clone(), None),
        })
    });
    let Some((rpf, dir, file)) = rdr2 else { return false };
    spawn_extract(ui, move |out, cancel, progress| {
        openrage_app::extract::extract_rpf8(&rpf, &dir, file, out, cancel, progress)
    });
    true
}

/// GTA VI: the selected file or folder of the recovery view, or the whole folder. True when it handled the request.
fn extract_gta6(ui: &AppWindow) -> bool {
    let gta6 = with_app(|a| {
        let listing = a.listing.as_ref()?;
        let Location::Rpf9(rpf, dir) = &listing.location else { return None };
        let item = a.selected.map(|s| &listing.items[s]);
        let find = |name: &str| rpf.loaded().and_then(|entries| rpf.find(&entries, &browser::join(dir, name)));
        Some(match item {
            Some(item) if item.kind == ItemKind::Dir => (Arc::clone(rpf), browser::join(dir, &item.name), None),
            Some(item) => (Arc::clone(rpf), dir.clone(), find(&item.name)),
            None => (Arc::clone(rpf), dir.clone(), None),
        })
    });
    let Some((rpf, dir, file)) = gta6 else { return false };
    spawn_extract(ui, move |out, cancel, progress| {
        openrage_app::rpf9::extract(&rpf, &dir, file, out, false, cancel, progress)
    });
    true
}

/// The open archive and the selected entry in it, or the open folder.
fn archive_target(a: &App) -> Option<(Arc<Rpf7>, EntryId)> {
    let listing = a.listing.as_ref()?;
    let Location::Archive(rpf, dir) = &listing.location else { return None };
    let id = a.selected.map_or(*dir, |s| listing.items[s].entry.expect("archive item"));
    Some((Arc::clone(rpf), id))
}

/// Takes the busy state for a task the Cancel button stops, and hands out its cancel flag. `None` if
/// another task runs. Called once the folder or file dialog is answered: one may have started meanwhile,
/// and its cancel flag must not be reset either.
pub(crate) fn begin_cancellable(ui: &AppWindow, status: String) -> Option<Arc<AtomicBool>> {
    if mods_ui::refuse_while_writing(ui) {
        return None;
    }
    let cancel = with_app(|a| {
        a.cancel.store(false, Ordering::Relaxed);
        Arc::clone(&a.cancel)
    });
    set_busy_cancellable(ui, status);
    Some(cancel)
}

/// Asks for a folder and extracts one archive entry there in the background.
fn extract_archive_entry(ui: &AppWindow, rpf: Arc<Rpf7>, id: EntryId) {
    let weak = ui.as_weak();
    let title = crate::file_types::text("Extract to folder");
    std::thread::spawn(move || {
        let Some(out) = rfd::FileDialog::new().set_title(title).pick_folder() else { return };
        let _ = weak.upgrade_in_event_loop(move |ui| {
            extract_entry_into(&ui, rpf, id, out);
        });
    });
}

/// Extracts one archive entry into `out` in the background, unless another task runs.
fn extract_entry_into(ui: &AppWindow, rpf: Arc<Rpf7>, id: EntryId, out: PathBuf) -> Option<JoinHandle<()>> {
    let cancel = begin_cancellable(ui, "Extracting…".into())?;
    let weak = ui.as_weak();
    Some(std::thread::spawn(move || {
        let mut last = Instant::now();
        let result = extract_entry(&rpf, id, &out, false, &cancel, &mut |s, path| {
            if last.elapsed() > Duration::from_millis(100) {
                last = Instant::now();
                let msg = format!("Extracting… {} files, {} — {path}", s.files, human_size(s.bytes));
                let _ = weak.upgrade_in_event_loop(move |ui| ui.set_status(told(msg).into()));
            }
        });
        let msg = extract_message(result);
        let _ = weak.upgrade_in_event_loop(move |ui| set_busy(&ui, false, msg));
    }))
}

pub(crate) type ExtractProgress<'a> = &'a mut dyn FnMut(&openrage_app::extract::ExtractSummary, &str);

/// Asks for a target folder, then runs `job` in the background with progress
/// in the status bar; the cancel button stops it.
pub(crate) fn spawn_extract(
    ui: &AppWindow,
    job: impl FnOnce(&Path, &AtomicBool, ExtractProgress) -> anyhow::Result<openrage_app::extract::ExtractSummary>
    + Send
    + 'static,
) {
    let weak = ui.as_weak();
    let title = crate::file_types::text("Extract to folder");
    std::thread::spawn(move || {
        let Some(out) = rfd::FileDialog::new().set_title(title).pick_folder() else { return };
        let _ = weak.upgrade_in_event_loop(move |ui| {
            extract_into(&ui, out, job);
        });
    });
}

/// Runs `job` with the chosen folder in the background, unless another task runs.
fn extract_into(
    ui: &AppWindow,
    out: PathBuf,
    job: impl FnOnce(&Path, &AtomicBool, ExtractProgress) -> anyhow::Result<openrage_app::extract::ExtractSummary>
    + Send
    + 'static,
) -> Option<JoinHandle<()>> {
    let cancel = begin_cancellable(ui, "Extracting…".into())?;
    let weak = ui.as_weak();
    Some(std::thread::spawn(move || {
        let mut last = Instant::now();
        let result = job(&out, &cancel, &mut |s, path| {
            if last.elapsed() > Duration::from_millis(100) {
                last = Instant::now();
                let msg = format!("Extracting… {} files, {} — {path}", s.files, human_size(s.bytes));
                let _ = weak.upgrade_in_event_loop(move |ui| ui.set_status(told(msg).into()));
            }
        });
        let msg = match result {
            Ok(s) if s.cancelled => format!("Cancelled after {} files.", s.files),
            Ok(s) => {
                let mut m = format!("Extracted {} files ({}) to {}", s.files, human_size(s.bytes), out.display());
                if !s.failures.is_empty() {
                    m.push_str(&format!(" — {} could not be read", s.failures.len()));
                }
                m
            }
            Err(e) => failed(format!("Extraction failed: {e:#}")),
        };
        let _ = weak.upgrade_in_event_loop(move |ui| set_busy(&ui, false, msg));
    }))
}

/// The status line for a finished extraction.
fn extract_message(result: anyhow::Result<openrage_app::extract::ExtractSummary>) -> String {
    match result {
        Ok(s) if s.cancelled => format!("Cancelled after {} files.", s.files),
        Ok(s) => {
            let mut m = format!("Extracted {} files ({}) to {}", s.files, human_size(s.bytes), s.target.display());
            if !s.failures.is_empty() {
                m.push_str(&format!(" — {} failures, first: {}", s.failures.len(), s.failures[0]));
            }
            m
        }
        Err(e) => failed(format!("Extraction failed: {e:#}")),
    }
}

#[cfg(test)]
mod tests;
