//! The search, in a window of its own: it looks in every archive of the game and lists what it finds. A hit is
//! shown in its folder in the main window, where everything can be done with it.

use std::cell::RefCell;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, LazyLock};

use crate::*;

thread_local! {
    static WINDOW: RefCell<Option<SearchWindow>> = const { RefCell::new(None) };
    /// The path of every hit on show.
    static PATHS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Counts the searches of the window, so that only the newest one is shown.
static RUN: LazyLock<Arc<AtomicU64>> = LazyLock::new(|| Arc::new(AtomicU64::new(0)));

/// The search window, if it was opened.
pub(crate) fn window() -> Option<SearchWindow> {
    WINDOW.with(|w| w.borrow().as_ref().map(ComponentHandle::clone_strong))
}

/// Shows the search window and searches for `query` right away, unless it is empty.
pub(crate) fn open(ui: &AppWindow, query: &str) {
    let Some(win) = window().or_else(|| create(ui)) else { return };
    win.set_theme_mode(ui.get_theme_mode());
    accent::apply(&win);
    let query = query.trim();
    if !query.is_empty() {
        win.set_query(query.into());
        run(ui, &win, query);
    }
    let _ = win.show();
    win.invoke_focus_field();
}

fn create(ui: &AppWindow) -> Option<SearchWindow> {
    let win = SearchWindow::new().ok()?;
    let own = win.as_weak();
    win.on_close_window(move || {
        if let Some(win) = own.upgrade() {
            let _ = win.hide();
        }
    });
    let (main, own) = (ui.as_weak(), win.as_weak());
    win.on_search(move |text| {
        if let (Some(ui), Some(win)) = (main.upgrade(), own.upgrade()) {
            match with_filters(&win, &text) {
                Ok(query) => run(&ui, &win, &query),
                Err(e) => show(&win, text.trim(), Err(e), 0),
            }
        }
    });
    let main = ui.as_weak();
    win.on_open_hit(move |row| with_ui(&main, |ui| open_hit(ui, row)));
    let (main, own) = (ui.as_weak(), win.as_weak());
    win.on_show_in_main(move || {
        if let (Some(ui), Some(win)) = (main.upgrade(), own.upgrade()) {
            navigate(&ui, &format!("?{}", win.get_shown()), true);
            let _ = ui.show();
        }
    });
    WINDOW.with(|w| *w.borrow_mut() = Some(win.clone_strong()));
    Some(win)
}

/// The query with the window's filters added as operators (`ext:ydr in:x64e.rpf …`), or what is wrong with them.
fn with_filters(win: &SearchWindow, text: &str) -> Result<String, String> {
    let filters = Filters {
        ext: win.get_filter_ext().into(),
        within: win.get_filter_in().into(),
        kind: win.get_filter_kind(),
        scope: win.get_filter_match(),
        min_size: win.get_filter_min_size().into(),
        max_size: win.get_filter_max_size().into(),
    };
    filters.query(text)
}

/// The filters of the window, as typed.
#[derive(Default)]
struct Filters {
    ext: String,
    within: String,
    kind: i32,
    scope: i32,
    min_size: String,
    max_size: String,
}

impl Filters {
    /// The text followed by the filters as operators.
    fn query(&self, text: &str) -> Result<String, String> {
        let mut parts: Vec<String> = text.split_whitespace().map(str::to_owned).collect();
        list_operator(&mut parts, "ext", &self.ext);
        list_operator(&mut parts, "in", &self.within);
        if let Some(kind) =
            ["", "file", "resource", "archive", "folder"].get(self.kind as usize).filter(|k| !k.is_empty())
        {
            parts.push(format!("kind:{kind}"));
        }
        if let Some(scope) = ["", "name", "hash", "text"].get(self.scope as usize).filter(|s| !s.is_empty()) {
            parts.push(format!("only:{scope}"));
        }
        let size = |s: &str| -> Result<Option<String>, String> {
            let s = s.trim().replace(' ', "");
            if s.is_empty() {
                return Ok(None);
            }
            rage_index::parse_size(&s)
                .map(|_| Some(s.clone()))
                .ok_or_else(|| format!("\"{s}\" is no size (try 500, 10kb, 1.5mb)"))
        };
        match (size(&self.min_size)?, size(&self.max_size)?) {
            (None, None) => {}
            (min, max) => parts.push(format!("size:{}..{}", min.unwrap_or_default(), max.unwrap_or_default())),
        }
        Ok(parts.join(" "))
    }
}

/// `key:a,b` for the values of a list, and `-key:c,d` for those led by `-`.
fn list_operator(parts: &mut Vec<String>, key: &str, list: &str) {
    let values = list.split([',', ' ', ';']).map(str::trim).filter(|v| !v.is_empty() && *v != "-");
    let (not, yes): (Vec<&str>, Vec<&str>) = values.partition(|v| v.starts_with('-'));
    if !yes.is_empty() {
        parts.push(format!("{key}:{}", yes.join(",")));
    }
    if !not.is_empty() {
        let not: Vec<&str> = not.iter().map(|v| &v[1..]).collect();
        parts.push(format!("-{key}:{}", not.join(",")));
    }
}

/// Starts a search; its hits replace those on show when it is done.
fn run(ui: &AppWindow, win: &SearchWindow, query: &str) {
    if query.is_empty() {
        return;
    }
    win.set_busy(true);
    win.set_failed(false);
    win.set_summary(format!("Searching for \"{query}\"…").into());
    let started = search::search_then(ui, query.to_owned(), Arc::clone(&RUN), |_, query, found, ms| {
        if let Some(win) = window() {
            show(&win, &query, found, ms);
        }
    });
    if !started {
        show(win, query, Err("no game folder is open".into()), 0);
    }
}

/// Shows what a search found, or why it found nothing.
pub(crate) fn show(win: &SearchWindow, query: &str, found: search::Found, ms: u128) {
    win.set_busy(false);
    win.set_shown(query.into());
    win.set_selected(-1);
    let (items, summary) = match found {
        Ok((results, complete)) => {
            win.set_failed(false);
            search::found_items(query, &results, complete, ms)
        }
        Err(e) => {
            win.set_failed(true);
            (Vec::new(), format!("Search failed: {e}"))
        }
    };
    win.set_summary(summary.into());
    PATHS.with(|p| *p.borrow_mut() = items.iter().map(|i| i.vpath.clone().unwrap_or_default()).collect());
    win.set_hits(ModelRc::new(VecModel::from(items.iter().map(hit).collect::<Vec<_>>())));
}

/// The line of a hit: its name, what it is, and where.
fn hit(item: &Item) -> SearchHit {
    let (icon, tint) = badges::icon(&item.name, item.kind);
    let mut detail = Vec::new();
    if item.size > 0 {
        detail.push(openrage_app::extract::human_size(item.size));
    }
    detail.push(badges::type_name(&item.name, item.kind));
    if !item.info.is_empty() {
        detail.push(item.info.to_string());
    }
    let location = item.vpath.as_deref().and_then(browser::parent).unwrap_or_default();
    SearchHit {
        name: item.name.as_str().into(),
        icon: icon.into(),
        tint,
        detail: detail.join(" · ").into(),
        location: if location.is_empty() { "(game folder)".into() } else { location.into() },
    }
}

/// Shows a hit in its folder in the main window.
fn open_hit(ui: &AppWindow, row: i32) {
    let Some(path) = PATHS.with(|p| p.borrow().get(row as usize).cloned()) else { return };
    show_in_folder(ui, &path);
    let _ = ui.show();
}

/// The search window follows the main window's theme and accent.
pub(crate) fn set_theme(mode: i32) {
    if let Some(win) = window() {
        win.set_theme_mode(mode);
    }
}

pub(crate) fn set_accent() {
    if let Some(win) = window() {
        accent::apply(&win);
    }
}

#[cfg(test)]
mod tests;
