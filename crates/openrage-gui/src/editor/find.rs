//! Find and replace in the text editor (Ctrl+F, Ctrl+H): where a text occurs, which occurrence is next, and
//! the text with occurrences replaced.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use slint::{ComponentHandle, SharedString};

use crate::EditorWindow;

/// How many bytes at the start of `text` are `query`, if it starts with it. Without `match_case`, letters are
/// compared in lower case one by one, so the length is that of the text's own letters (it can differ from the
/// query's: "İ" and "i̇").
fn match_len(text: &str, query: &str, match_case: bool) -> Option<usize> {
    if match_case {
        return text.starts_with(query).then_some(query.len());
    }
    let mut letters = text.chars();
    let mut len = 0;
    for wanted in query.chars() {
        let letter = letters.next()?;
        if letter != wanted && !letter.to_lowercase().eq(wanted.to_lowercase()) {
            return None;
        }
        len += letter.len_utf8();
    }
    Some(len)
}

/// Every place `query` occurs in `text`, as byte ranges in order; they do not overlap. None for an empty query.
pub fn matches(text: &str, query: &str, match_case: bool) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    if query.is_empty() {
        return found;
    }
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        match match_len(rest, query, match_case) {
            Some(len) if len > 0 => {
                found.push(at..at + len);
                at += len;
            }
            _ => at += rest.chars().next().map_or(1, char::len_utf8),
        }
    }
    found
}

/// The match to go to from byte `from`: forwards the first that starts there or later, backwards the last that
/// starts before it; past the last or the first one it goes round. `None` without matches.
pub fn step(found: &[Range<usize>], from: usize, forwards: bool) -> Option<usize> {
    if found.is_empty() {
        return None;
    }
    let later = found.partition_point(|m| m.start < from);
    Some(if forwards { later % found.len() } else { later.checked_sub(1).unwrap_or(found.len() - 1) })
}

/// `text` with every match replaced by `with`, and how many there were.
pub fn replace_all(text: &str, query: &str, with: &str, match_case: bool) -> (String, usize) {
    let found = matches(text, query, match_case);
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    for m in &found {
        out.push_str(&text[copied..m.start]);
        out.push_str(with);
        copied = m.end;
    }
    out.push_str(&text[copied..]);
    (out, found.len())
}

/// Where byte `at` of `before` is in `after`, a text that differs from it in one place (what was typed, pasted
/// or cut): where it was for a change behind it, moved along for one before it, and the start of a change
/// that goes over it.
pub fn moved(before: &str, after: &str, at: usize) -> usize {
    let (before, after) = (before.as_bytes(), after.as_bytes());
    let start = before.iter().zip(after).take_while(|(a, b)| a == b).count();
    let rest = before.len().min(after.len()) - start;
    let end = before.iter().rev().zip(after.iter().rev()).take(rest).take_while(|(a, b)| a == b).count();
    if at >= before.len() - end { at + after.len() - before.len() } else { at.min(start) }
}

/// A byte offset or a count as the window takes it.
fn int(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

/// The last replace, to take it back: the text and its unsaved mark before it, and where the search stood.
struct Undo {
    text: SharedString,
    modified: bool,
    at: usize,
}

/// The find and replace bar of one editor window.
pub(super) struct Search {
    /// Where the match the search stands on starts, or else where it goes on from. The text field does not
    /// tell where its cursor is, so a search starts at the top and then walks from match to match.
    at: Cell<usize>,
    /// The search stands on a match: Replace changes that one, and the next is looked for behind it.
    on_match: Cell<bool>,
    /// The text as the search last saw it, to tell where it was typed into since.
    seen: RefCell<SharedString>,
    /// The last replace, while it can be taken back.
    undo: RefCell<Option<Undo>>,
}

impl Search {
    /// Tells the bar how many matches there are and which one the search stands on, if any ("3 of 12").
    fn show(&self, win: &EditorWindow, found: &[Range<usize>], current: Option<usize>) {
        self.on_match.set(current.is_some());
        win.set_find_replaced(0);
        win.set_find_total(int(found.len()));
        win.set_find_current(current.map_or(0, |i| int(i + 1)));
    }

    /// Selects the match to go to from `from` and names it in the bar; the bar says so when there is none.
    fn go(&self, win: &EditorWindow, from: usize, forwards: bool) {
        let text = win.get_text();
        let query = win.get_find_text();
        let found = matches(&text, &query, win.get_find_match_case());
        let current = step(&found, from, forwards);
        match current {
            Some(i) => win.invoke_select_range(int(found[i].start), int(found[i].end)),
            None if query.is_empty() => {}
            None => win.invoke_select_range(0, 0),
        }
        self.at.set(current.map_or(0, |i| found[i].start));
        self.show(win, &found, current);
        *self.seen.borrow_mut() = text;
    }

    /// The next match (forwards) or the one before. A match the search does not stand on is not passed over:
    /// one at the very start is the next one after "Replace all".
    fn step(&self, win: &EditorWindow, forwards: bool) {
        let from = self.at.get() + usize::from(forwards && self.on_match.get());
        self.go(win, from, forwards);
    }

    /// The text was typed into. What was replaced before can no longer be taken back: Ctrl+Z is the text
    /// field's own again. The search stays on its match where that is still one, and the bar counts again;
    /// nothing is selected, which would take the cursor away.
    pub(super) fn text_edited(&self, win: &EditorWindow, text: &SharedString) {
        self.undo.take();
        win.set_replace_undoable(false);
        let before = self.seen.replace(text.clone());
        self.at.set(moved(&before, text, self.at.get()));
        let query = win.get_find_text();
        // A bar that is not shown counts again when it is.
        if !win.get_find_shown() || query.is_empty() {
            return;
        }
        let found = matches(text, &query, win.get_find_match_case());
        let current = found.iter().position(|m| self.on_match.get() && m.start == self.at.get());
        self.show(win, &found, current);
    }

    /// Another text is in the window (reloaded, another view, tabs shown another way): the search starts over
    /// at its top, and the bar counts again. Nothing is selected until a match is asked for.
    fn text_set(&self, win: &EditorWindow) {
        let text = win.get_text();
        self.at.set(0);
        // A bar that is not shown counts again when it is.
        let found = if win.get_find_shown() {
            matches(&text, &win.get_find_text(), win.get_find_match_case())
        } else {
            Vec::new()
        };
        self.show(win, &found, None);
        *self.seen.borrow_mut() = text;
    }

    /// Shows what a replace made of the text and keeps what it was, to take the replace back once.
    fn replaced(&self, win: &EditorWindow, before: SharedString, changed: &str) {
        let undo = Undo { text: before, modified: win.get_modified(), at: self.at.get() };
        super::set_text(win, changed);
        win.set_modified(true);
        *self.undo.borrow_mut() = Some(undo);
        win.set_replace_undoable(true);
    }

    fn replace_one(&self, win: &EditorWindow) {
        let text = win.get_text();
        let with = win.get_replace_text();
        let found = matches(&text, &win.get_find_text(), win.get_find_match_case());
        // The match the search stands on; one it does not stand on (any more) is only selected.
        let Some(m) = found.iter().find(|m| self.on_match.get() && m.start == self.at.get()) else {
            self.go(win, self.at.get(), true);
            return;
        };
        let changed = [&text[..m.start], &with, &text[m.end..]].concat();
        let after = m.start + with.len();
        self.replaced(win, text, &changed);
        self.go(win, after, true);
    }

    fn replace_all(&self, win: &EditorWindow) {
        let text = win.get_text();
        let (changed, count) =
            replace_all(&text, &win.get_find_text(), &win.get_replace_text(), win.get_find_match_case());
        if count == 0 {
            self.go(win, 0, true);
            return;
        }
        self.replaced(win, text, &changed);
        self.at.set(0);
        self.show(win, &[], None);
        win.invoke_select_range(0, 0);
        win.set_find_replaced(int(count));
        *self.seen.borrow_mut() = win.get_text();
    }

    /// Takes the last replace back: the text and its unsaved mark are as before it, and the search stands
    /// where it stood.
    fn undo_replace(&self, win: &EditorWindow) {
        let Some(undo) = self.undo.take() else { return };
        // Another text was shown since (reloaded, or another view of the file).
        if !win.get_replace_undoable() {
            return;
        }
        // Saved since the replace: the text brought back is not the one in the file.
        let modified = undo.modified || !win.get_modified();
        // Tabs look the way they are shown now.
        let text =
            if win.get_has_tabs() { super::show_tabs(&undo.text, win.get_tabs_shown()) } else { undo.text.into() };
        super::set_text(win, &text);
        win.set_modified(modified);
        self.go(win, undo.at, true);
    }
}

/// Wires the find and replace bar of an editor window.
pub(super) fn wire(win: &EditorWindow) -> Rc<Search> {
    let search = Rc::new(Search {
        at: Cell::new(0),
        on_match: Cell::new(false),
        seen: RefCell::new(win.get_text()),
        undo: RefCell::new(None),
    });

    let (w, s) = (win.as_weak(), Rc::clone(&search));
    win.on_text_set(move || {
        if let Some(win) = w.upgrade() {
            s.text_set(&win);
        }
    });

    let (w, s) = (win.as_weak(), Rc::clone(&search));
    win.on_find_edited(move || {
        let Some(win) = w.upgrade() else { return };
        // The match the search stands on stays selected while more of it is typed.
        s.go(&win, s.at.get(), true);
    });

    let (w, s) = (win.as_weak(), Rc::clone(&search));
    win.on_find_step(move |forwards| {
        if let Some(win) = w.upgrade() {
            s.step(&win, forwards);
        }
    });

    let (w, s) = (win.as_weak(), Rc::clone(&search));
    win.on_replace_one(move || {
        if let Some(win) = w.upgrade() {
            s.replace_one(&win);
        }
    });

    let (w, s) = (win.as_weak(), Rc::clone(&search));
    win.on_replace_all(move || {
        if let Some(win) = w.upgrade() {
            s.replace_all(&win);
        }
    });

    let (w, s) = (win.as_weak(), Rc::clone(&search));
    win.on_undo_replace(move || {
        if let Some(win) = w.upgrade() {
            s.undo_replace(&win);
        }
    });

    search
}
