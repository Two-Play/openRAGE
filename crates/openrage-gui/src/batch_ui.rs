//! Extracting everything selected in the file list at once, and "Export to":
//! the same with texture dictionaries written as images and metadata as XML.

use std::thread::JoinHandle;

use openrage_app::batch::{self, Conversions, Source, Step};

use crate::*;

/// What a batch extraction of the current selection takes.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Selection {
    /// These virtual paths.
    Paths(Vec<String>),
    /// The open listing shows the inside of a file (textures, sounds), which has its own export.
    Inside,
    /// Nothing that can be extracted.
    Nothing,
}

/// The virtual paths of the marked items, else of the selected item, else the open folder.
pub(crate) fn selection(a: &App) -> Selection {
    let Some(listing) = &a.listing else { return Selection::Nothing };
    if matches!(listing.location, Location::Textures { .. } | Location::Audio { .. }) {
        return Selection::Inside;
    }
    let picked = marks::picked(a);
    let paths = if picked.is_empty() { open_folder(listing) } else { item_paths(listing, &picked) };
    if paths.is_empty() { Selection::Nothing } else { Selection::Paths(paths) }
}

/// The open folder itself, unless the listing is a list of hits or the top of the game folder.
fn open_folder(listing: &Listing) -> Vec<String> {
    let listed = matches!(listing.location, Location::Search { .. } | Location::Changes { .. } | Location::History);
    if listed || listing.vpath.is_empty() { Vec::new() } else { vec![listing.vpath.clone()] }
}

/// The virtual paths of the items `picked`, without those that are gone.
fn item_paths(listing: &Listing, picked: &[usize]) -> Vec<String> {
    picked
        .iter()
        .map(|&i| &listing.items[i])
        .filter(|item| item.mark != Some(Mark::Removed))
        .map(|item| item.vpath.clone().unwrap_or_else(|| browser::join(&listing.vpath, &item.name)))
        .collect()
}

/// The paths "Extract…" takes when rows are selected by Ctrl or Shift.
pub(crate) fn marked_paths(a: &App) -> Option<Vec<String>> {
    let listing = a.listing.as_ref()?;
    if a.marks.items(listing).is_empty() {
        return None;
    }
    match selection(a) {
        Selection::Paths(paths) => Some(paths),
        _ => None,
    }
}

/// "Extract…" with rows selected by Ctrl or Shift: all of them go into one folder.
/// False when there is no such selection and the usual extraction applies.
pub(crate) fn extract_marked(ui: &AppWindow) -> bool {
    match with_app(|a| marked_paths(a)) {
        Some(paths) => run(ui, paths, Conversions::default()),
        None => return false,
    }
    true
}

/// "Export to" for several files: `png`, `dds`, `xml` or `all`.
pub(crate) fn extract_as(ui: &AppWindow, format: &str) {
    let Some(conversions) = Conversions::parse(format) else { return };
    match with_app(|a| selection(a)) {
        Selection::Paths(paths) => run(ui, paths, conversions),
        // Inside a dictionary the textures themselves are exported.
        Selection::Inside if conversions.textures.is_some() => {
            export_textures(ui, conversions.textures == Some(batch::TextureFormat::Png));
        }
        _ => ui.set_status(told("Select what to extract first.").into()),
    }
}

/// The status line while a batch runs.
pub(crate) fn progress_text(step: &Step) -> String {
    if step.converting {
        format!("Converting… {} files — {}", step.files, step.path)
    } else {
        format!("Extracting… {} files, {} — {}", step.files, human_size(step.bytes), step.path)
    }
}

/// Asks for a folder and extracts `paths` there in the background; the cancel button stops it.
fn run(ui: &AppWindow, paths: Vec<String>, conversions: Conversions) {
    let Some(source) =
        with_app(|a| Some(Source { game_dir: a.game_dir.clone()?, keys: a.keys.clone(), overlay: a.overlay }))
    else {
        return ui.set_status(told("Open a game folder first.").into());
    };
    let title = text("Export to folder");
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let Some(out) = rfd::FileDialog::new().set_title(title).pick_folder() else { return };
        let _ = weak.upgrade_in_event_loop(move |ui| {
            extract_into(&ui, source, paths, out, conversions);
        });
    });
}

/// Extracts `paths` into `out` in the background, unless another task runs.
fn extract_into(
    ui: &AppWindow,
    source: Source,
    paths: Vec<String>,
    out: PathBuf,
    conversions: Conversions,
) -> Option<JoinHandle<()>> {
    let cancel = begin_cancellable(ui, "Extracting…".into())?;
    let weak = ui.as_weak();
    Some(std::thread::spawn(move || {
        let mut last = Instant::now();
        let result = batch::extract_batch(&source, &paths, &out, conversions, &cancel, &mut |step| {
            if last.elapsed() > Duration::from_millis(100) {
                last = Instant::now();
                let msg = progress_text(&step);
                let _ = weak.upgrade_in_event_loop(move |ui| ui.set_status(told(msg).into()));
            }
        });
        let msg = match result {
            Ok(summary) => summary.message(),
            Err(e) => failed(format!("Extraction failed: {e:#}")),
        };
        let _ = weak.upgrade_in_event_loop(move |ui| set_busy(&ui, false, msg));
    }))
}

#[cfg(test)]
mod tests;
