//! Audio data files (`.rel`) in the preview: a summary, the entries as a list to search, and the picked entry.

use openrage_app::audiodata::{self, Query, Row};
use rage_formats::audio::rel::Rel;

use crate::*;

/// More rows than this are not put into the list; the search narrows them down.
const SHOWN: usize = 2000;

/// The audio data file shown in the preview.
pub(crate) struct View {
    rel: Rel,
    rows: Vec<Row>,
    /// The entries the list shows, as indices into the file's entries.
    shown: Vec<usize>,
}

/// Selecting an audio data file: what it holds, and its entries to search and pick.
/// A file that cannot be read (another game's, or damaged) is shown as bytes with the reason.
pub(crate) fn show_audio_data(ui: &AppWindow, vpath: &str, mut info: Meta) {
    let data = match read_file(ui, vpath) {
        Ok(data) => data,
        Err(e) => {
            info.push(kv("Error", format!("{e:#}")));
            set_meta(ui, &info);
            return;
        }
    };
    if let Some((dir, keys)) = with_app(|a| a.game_dir.clone().map(|d| (d, a.keys.clone()))) {
        audiodata::register_names(&dir, keys, vpath);
    }
    match Rel::parse(&data) {
        Ok(rel) => {
            info.extend(audiodata::summary(&rel).into_iter().map(|(k, v)| kv(&k, v)));
            info.push(note("Search the entries below and click one to see what it holds."));
            set_meta(ui, &info);
            let rows = audiodata::rows(&rel);
            with_app(|a| a.audio_data = Some(View { rel, rows, shown: Vec::new() }));
            ui.set_audio_data_query(SharedString::new());
            ui.set_audio_data_mode(true);
            search(ui, "");
        }
        Err(e) => {
            info.push(kv("Audio data", format!("{e}")));
            set_meta(ui, &info);
            ui.set_preview_text(crate::preview::render(&data).into());
        }
    }
}

/// Forgets the shown file (another item is selected).
pub(crate) fn reset(ui: &AppWindow) {
    ui.set_audio_data_mode(false);
    ui.set_audio_data_rows(ModelRc::default());
    ui.set_audio_data_title(SharedString::new());
    ui.set_audio_data_detail(SharedString::new());
    ui.set_audio_data_selected(-1);
    with_app(|a| a.audio_data = None);
}

fn title(matches: usize, total: usize, searching: bool) -> String {
    let cut = if matches > SHOWN {
        format!(" · showing the first {SHOWN}, search to narrow them down")
    } else {
        String::new()
    };
    if searching { format!("{matches} of {total} entries match{cut}") } else { format!("{total} entries{cut}") }
}

/// Fills the list with the entries matching `text` (all of them for an empty search).
pub(crate) fn search(ui: &AppWindow, text: &str) {
    let query = Query::new(text);
    let found = with_app(|a| {
        let view = a.audio_data.as_mut()?;
        let matching: Vec<&Row> = view.rows.iter().filter(|r| query.matches(&view.rel, r)).collect();
        let rows: Vec<ClipRow> = matching
            .iter()
            .take(SHOWN)
            .map(|r| ClipRow { name: r.name.as_str().into(), info: r.info.as_str().into() })
            .collect();
        view.shown = matching.iter().take(SHOWN).map(|r| r.index).collect();
        Some((rows, title(matching.len(), view.rows.len(), !text.trim().is_empty())))
    });
    let Some((rows, title)) = found else { return };
    ui.set_audio_data_rows(ModelRc::new(VecModel::from(rows)));
    ui.set_audio_data_title(told(title).into());
    ui.set_audio_data_selected(-1);
    ui.set_audio_data_detail(SharedString::new());
}

/// Shows the entry in row `row` of the list.
pub(crate) fn pick(ui: &AppWindow, row: i32) {
    let text = with_app(|a| {
        let view = a.audio_data.as_ref()?;
        let index = *view.shown.get(usize::try_from(row).ok()?)?;
        Some(audiodata::entry_text(&view.rel, index))
    });
    if let Some(text) = text {
        ui.set_audio_data_selected(row);
        ui.set_audio_data_detail(text.into());
    }
}

#[cfg(test)]
mod tests;
