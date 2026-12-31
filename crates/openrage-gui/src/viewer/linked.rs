//! The Animation tab's first list: the clip dictionaries the game's own data
//! links to the model (looked up in the background), the default one opened.

use std::time::Duration;

use openrage_app::model_anims::{self, Link, Linked, ModelRef};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{SharedState, anim_search_rows};
use crate::{ClipRow, ViewerWindow};

/// Looks up the model's animations off the UI thread, then lists them and
/// opens the default one.
pub(super) fn start(win: &ViewerWindow, state: &SharedState) {
    let Some((game_dir, keys)) = crate::with_app(|a| a.game_dir.clone().map(|d| (d, a.keys.clone()))) else {
        return;
    };
    let vpath = win.get_path().to_string();
    let ped = state.borrow().model().and_then(|m| m.loaded.ped.as_ref().map(|p| p.name.clone()));
    win.set_anim_status(crate::told("Looking up the animations the game links to this model …").into());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let model = ModelRef { vpath: &vpath, ped: ped.as_deref() };
        let _ = tx.send(model_anims::lookup(&game_dir, keys, model));
    });
    let (w, s) = (win.as_weak(), state.clone());
    state.borrow().links_timer.start(slint::TimerMode::Repeated, Duration::from_millis(50), move || {
        let Ok(linked) = rx.try_recv() else { return };
        s.borrow().links_timer.stop();
        s.borrow_mut().links = Some(linked);
        let Some(win) = w.upgrade() else { return };
        if show(&win, &s) {
            open_default(&win, &s);
        }
    });
}

/// Lists the linked dictionaries (again); whether the first can be opened.
pub(super) fn show(win: &ViewerWindow, state: &SharedState) -> bool {
    let Some(linked) = state.borrow().links.clone() else { return false };
    let (rows, results, sources) = rows(&linked.links);
    win.set_anim_status(crate::told(status(&linked)).into());
    win.set_anim_results(ModelRc::new(VecModel::from(rows)));
    win.set_anim_dictionary("".into());
    let openable = results.first().is_some_and(|v| v.contains('/'));
    let mut st = state.borrow_mut();
    st.results = results;
    st.sources = sources;
    openable
}

/// Opens the default dictionary; plays the clip the data names, if any.
fn open_default(win: &ViewerWindow, state: &SharedState) {
    let clip = state.borrow().links.as_ref().and_then(|l| l.links.first()?.clip.clone());
    win.invoke_anim_open(0);
    let Some(clip) = clip else { return };
    let index = state.borrow().anim.as_ref().and_then(|a| a.dict.clips.iter().position(|c| c.name == clip));
    if let Some(i) = index {
        win.invoke_anim_select(i as i32);
    }
}

/// The list rows, what opening each one opens (a virtual path, or the
/// dictionary's name when it was not found) and where each comes from.
pub(super) fn rows(links: &[Link]) -> (Vec<ClipRow>, Vec<String>, Vec<String>) {
    let mut rows = Vec::new();
    let mut results = Vec::new();
    let mut sources = Vec::new();
    for (i, link) in links.iter().enumerate() {
        let default = if i == 0 { "Default · " } else { "" };
        let missing = if link.vpath.is_none() { " · not in the game's files" } else { "" };
        let name = link.vpath.as_deref().map_or(link.dictionary.as_str(), |v| v.rsplit('/').next().unwrap_or(v));
        let info = format!("{default}from {}{missing}", link.source);
        rows.push(ClipRow { name: name.into(), info: crate::told(info).into() });
        results.push(link.vpath.clone().unwrap_or_else(|| link.dictionary.clone()));
        sources.push(link.source.clone());
    }
    (rows, results, sources)
}

/// The status line under the list.
pub(super) fn status(linked: &Linked) -> String {
    let count = linked.links.len();
    let found = match count {
        0 => String::new(),
        1 => "1 clip dictionary is linked to this model by the game's data.".to_owned(),
        n => format!("{n} clip dictionaries are linked to this model by the game's data."),
    };
    let search = if count == 0 {
        "Search above for others."
    } else {
        "Search above for others; an empty search lists these again."
    };
    [found.as_str(), linked.note.as_str(), search]
        .into_iter()
        .filter(|s| !s.is_empty())
        .map(crate::told)
        .collect::<Vec<_>>()
        .join(" ")
}

/// An empty search lists the linked dictionaries again; anything else searches.
pub(super) fn search(w: &slint::Weak<ViewerWindow>, state: &SharedState, text: &str) {
    let Some(win) = w.upgrade() else { return };
    if text.trim().is_empty() && state.borrow().links.is_some() {
        show(&win, state);
        return;
    }
    state.borrow_mut().sources.clear();
    anim_search_rows(&win, state, text);
}
