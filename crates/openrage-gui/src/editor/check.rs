//! The check of a text that is to be XML, while it is typed and before it is saved, and the bar below the text
//! that says what is wrong where. After saving, the bar names lights of Red Dead Redemption 2 that the game would
//! put elsewhere.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use openrage_app::rdr2::light_check::{Ignored, LightWarning, light_warnings};
use openrage_app::xml_check::{self, Fault, Problem};
use slint::ComponentHandle;

use super::{Document, Original};
use crate::EditorWindow;
use crate::file_types::text;

/// How long after the last key the text is checked.
const PAUSE: Duration = Duration::from_millis(400);

/// `note-kind` of the window.
const NOTHING: i32 = 0;
const FAULT: i32 = 1;
const WARNING: i32 = 2;

/// The status after saving a text with a fault, until the fault is gone.
pub(super) const NOT_SAVED: &str = "Not saved: the text is not valid XML.";

impl Document {
    /// Whether the text has to be XML: that of metadata and other files shown as XML or a page, and a text file
    /// that looks like it.
    fn holds_xml(&self) -> bool {
        self.needs_xml()
            || (self.converted.is_none() && self.table.is_none() && self.text_form.is_none() && looks_like_xml(self))
    }

    /// Whether a text that is no XML cannot be saved: it is made into a file of another format.
    fn needs_xml(&self) -> bool {
        self.metadata.is_some()
            || self.text_form.as_ref().is_some_and(|(kind, _)| matches!(kind.text_extension(), "xml" | "html"))
    }

    /// Whether it is metadata of Red Dead Redemption 2.
    fn is_rdr2(&self) -> bool {
        matches!(&self.metadata, Some(Original::File(file)) if file.rdr2)
    }
}

/// A text file that starts like XML. (A web page is written less strictly.)
fn looks_like_xml(doc: &Document) -> bool {
    let name = doc.name.to_ascii_lowercase();
    let mut start = doc.text.trim_start().chars();
    !name.ends_with(".html")
        && !name.ends_with(".htm")
        && start.next() == Some('<')
        && start.next().is_some_and(|c| c.is_alphabetic() || matches!(c, '?' | '!' | '_'))
}

/// What is wrong, in the window's language.
fn problem_text(problem: &Problem) -> String {
    match problem {
        Problem::Open(name) => fill("<{}> is not closed", &[name]),
        Problem::WrongEnd { found, expected, opened } => {
            fill("</{}> closes nothing here; <{}> of line {} is still open", &[found, expected, &opened.to_string()])
        }
        Problem::Other(what) => what.clone(),
    }
}

/// What the game does with a light, in the window's language.
pub(crate) fn light_text(warning: &LightWarning) -> String {
    let name = &warning.extension;
    match &warning.what {
        Ignored::Position { light, used: [x, y, z] } => fill(
            "Light {} of “{}”: the game places it at hash_30ECA388 ({}), not at posn. Give both the same value.",
            &[&light.to_string(), name, &format!("{x} {y} {z}")],
        ),
        Ignored::Offset => fill(
            "Light extension “{}”: the game does not add offsetPosition to its lights. Move them with hash_30ECA388.",
            &[name],
        ),
    }
}

/// A text of `FileTexts` with the values in place of its `{}`, in order.
fn fill(en: &str, values: &[&str]) -> String {
    let text = text(en);
    let mut parts = text.split("{}");
    let mut out = parts.next().unwrap_or_default().to_owned();
    for (i, part) in parts.enumerate() {
        out.push_str(values.get(i).copied().unwrap_or("{}"));
        out.push_str(part);
    }
    out
}

/// `message` of a change with the first of the lights in it that the game would put elsewhere, and how many more.
pub(crate) fn with_lights(message: &str, warnings: &[LightWarning]) -> Option<String> {
    let first = warnings.first()?;
    let more = match warnings.len() - 1 {
        0 => String::new(),
        n => format!(" {}", fill("({} more like it)", &[&n.to_string()])),
    };
    let line = fill("Line {}: {}", &[&first.line.to_string(), &light_text(first)]);
    Some(format!("{message} — {line}{more}"))
}

/// The check of one editor window.
pub(super) struct Check {
    doc: Rc<RefCell<Document>>,
    timer: slint::Timer,
}

impl Check {
    /// The text changed: it is checked once nothing is typed for a moment. What the bar said until then may no
    /// longer be so, but a fault stays there: gone and back with every key, it would only flicker.
    pub(super) fn text_changed(self: &Rc<Self>, win: &EditorWindow) {
        if win.get_note_kind() == WARNING {
            win.set_note_kind(NOTHING);
        }
        let (check, win) = (Rc::downgrade(self), win.as_weak());
        self.timer.start(slint::TimerMode::SingleShot, PAUSE, move || {
            if let (Some(check), Some(win)) = (check.upgrade(), win.upgrade())
                && check.now(&win)
                && win.get_status() == text(NOT_SAVED)
            {
                win.set_status(crate::told(super::status_line(&check.doc.borrow())).into());
            }
        });
    }

    /// Checks the text and shows its fault; `false` if it has one.
    pub(super) fn now(&self, win: &EditorWindow) -> bool {
        self.timer.stop();
        // Saved again meanwhile, or read anew: what was said about it is over.
        win.set_note_kind(NOTHING);
        let doc = self.doc.borrow();
        if !doc.holds_xml() {
            return true;
        }
        // Tabs are shown as another character, which XML does not take for blank; the places stay the same.
        let Some(fault) = xml_check::fault(&doc.with_tabs(&win.get_text())) else { return true };
        let Fault { line, column, problem } = fault;
        show(win, FAULT, (line, column), &problem_text(&problem));
        false
    }

    /// Before saving: `false` if the text is no XML, but has to be. The fault is shown and selected.
    pub(super) fn may_save(&self, win: &EditorWindow) -> bool {
        if self.now(win) || !self.doc.borrow().needs_xml() {
            return true;
        }
        go(win);
        false
    }

    /// The writer refused the text: shows and selects the line it names, if it names one.
    pub(super) fn refused(&self, win: &EditorWindow, message: &str) {
        if let Some((line, what)) = xml_check::line_named(message) {
            show(win, FAULT, (line, 0), &what);
            go(win);
        }
    }

    /// The lights of a saved text that the game would put elsewhere.
    pub(super) fn lights(&self, saved: &str) -> Vec<LightWarning> {
        if self.doc.borrow().is_rdr2() { light_warnings(saved) } else { Vec::new() }
    }
}

/// Says in the bar what is wrong with the lights of the text just saved.
pub(super) fn show_lights(win: &EditorWindow, warnings: &[LightWarning]) {
    let Some(first) = warnings.first() else { return };
    show(win, WARNING, (first.line, 0), &light_text(first));
    win.set_note_more(i32::try_from(warnings.len() - 1).unwrap_or(i32::MAX));
}

/// Shows the bar. Column 0: only the line is known.
fn show(win: &EditorWindow, kind: i32, (line, column): (u32, u32), text: &str) {
    win.set_note_line(i32::try_from(line).unwrap_or(i32::MAX));
    win.set_note_column(i32::try_from(column).unwrap_or(i32::MAX));
    win.set_note_text(text.into());
    win.set_note_more(0);
    win.set_note_kind(kind);
}

/// Selects the place the bar names, up to the end of its line, and puts the cursor there.
fn go(win: &EditorWindow) {
    let text = win.get_text();
    let place = |n: i32| u32::try_from(n).unwrap_or_default();
    let (line, column) = (place(win.get_note_line()), place(win.get_note_column()));
    let from = xml_check::offset(&text, line, column.max(1));
    let end = xml_check::offset(&text, line, u32::MAX);
    let rest = &text[from..end];
    // Without a column, the line without what it is moved in by.
    let blank = |c: char| c.is_whitespace() || c == super::TAB_SHOWN;
    let from = if column == 0 { end - rest.trim_start_matches(blank).len() } else { from };
    let int = |n: usize| i32::try_from(n).unwrap_or(i32::MAX);
    win.invoke_go_to(int(from), int(end));
}

/// Wires the check of an editor window and runs it once.
pub(super) fn wire(win: &EditorWindow, doc: &Rc<RefCell<Document>>) -> Rc<Check> {
    let check = Rc::new(Check { doc: Rc::clone(doc), timer: slint::Timer::default() });
    let w = win.as_weak();
    win.on_go_to_note(move || {
        if let Some(win) = w.upgrade() {
            go(&win);
        }
    });
    check.now(win);
    check
}
