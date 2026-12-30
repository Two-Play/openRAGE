//! What the window knows about a listed file from the table of file types (`openrage_app::formats`), and the
//! words for it in the window's language.
//!
//! The table's names and sentences are English; `FileTexts` in `components/file_texts.slint` has each of them with
//! its translation, which [`load_texts`] reads whenever the language changes. The titles of file dialogs and the
//! status texts about them are in the same list.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use openrage_app::formats::{self, Edit, Format, Preview, Row};
use rage_core::game::{Game, Gta5Edition};
use slint::{ComponentHandle, Model};

use crate::browser::{Item, ItemKind};
use crate::{AppWindow, FileTexts, Mark, navigate};

type Texts = Arc<HashMap<String, String>>;

thread_local! {
    /// English text -> the same in the window's language.
    static TEXTS: RefCell<Texts> = RefCell::default();
}

/// Reads the texts in the language chosen last.
pub(crate) fn load_texts(ui: &AppWindow) {
    let texts = ui.global::<FileTexts>().get_all();
    let texts = texts.iter().map(|t| (t.en.into(), t.here.into())).collect();
    TEXTS.with(|t| *t.borrow_mut() = Arc::new(texts));
}

/// A text of `FileTexts` in the window's language.
pub(crate) fn text(en: &str) -> String {
    TEXTS.with(|t| t.borrow().get(en).cloned()).unwrap_or_else(|| en.to_owned())
}

/// A text of `FileTexts` with `value` in place of its `{}`.
pub(crate) fn text_with(en: &str, value: &str) -> String {
    text(en).replacen("{}", value, 1)
}

/// The title of a file dialog that an "Export to …" entry opens: what the entry says.
pub(crate) fn export_title(format: Format) -> String {
    let entry = match format {
        Format::Png => "Export to PNG…",
        Format::Dds => "Export to DDS…",
        Format::Gltf => "Export to glTF…",
        Format::Obj => "Export to OBJ…",
        Format::OpenFormats => "Export to openFormats…",
        Format::Wav => "Export to WAV…",
        Format::Xml => "Export to XML…",
        Format::Text => "Export to text…",
        Format::Swf => "Export to SWF…",
    };
    text(entry).trim_end_matches('…').to_owned()
}

/// The texts and the open game, for a thread that names files.
pub(crate) struct Words(Texts, String);

impl Words {
    pub(crate) fn here() -> Self {
        Self(TEXTS.with(|t| Arc::clone(&t.borrow())), navigate::game_label())
    }

    /// Makes them this thread's.
    pub(crate) fn enter(self) {
        TEXTS.with(|t| *t.borrow_mut() = self.0);
        navigate::set_game_label(&self.1);
    }
}

/// Taken for the open one while none is.
pub(crate) const GTA5: Game = Game::Gta5(Gta5Edition::Legacy);

/// The open game, told by its label: the app state is borrowed while the rows of the list are made.
pub(crate) fn open_game() -> Option<Game> {
    let label = navigate::game_label();
    formats::GAMES.iter().map(|(_, game)| *game).find(|game| game.name() == label)
}

/// What the file called `name` is in the open game; a file of another game is what it is there. (Without an
/// extension only the game says what a file is.)
pub(crate) fn row(name: &str) -> Option<&'static Row> {
    let elsewhere = || formats::in_any_game(name).next().filter(|_| !formats::extension(name).is_empty());
    open_game().and_then(|game| formats::of(game, name)).or_else(elsewhere)
}

/// What can be done with a listed file in the open game (in any without one); `None` for what is not a
/// file of its own, for a removed one and for one of another game.
fn usable(item: &Item) -> Option<&'static Row> {
    let file = matches!(item.kind, ItemKind::File | ItemKind::Resource | ItemKind::Ped);
    let row = match open_game() {
        Some(game) => formats::of(game, &item.name),
        None => formats::of(GTA5, &item.name).or_else(|| formats::in_any_game(&item.name).next()),
    };
    row.filter(|_| file && item.mark != Some(Mark::Removed))
}

/// The formats a listed file can be exported to.
pub(crate) fn exports(item: &Item) -> &'static [Format] {
    usable(item).map_or(&[], |r| r.exports)
}

/// The formats a listed file's contents can be imported from.
pub(crate) fn imports(item: &Item) -> &'static [Format] {
    usable(item).map_or(&[], |r| r.imports)
}

/// Every format something of the open game can be exported to.
pub(crate) fn all_exports() -> Vec<Format> {
    let game = open_game().unwrap_or(GTA5);
    let exported = |f: &Format| formats::TABLE.iter().any(|r| r.games.has(game) && r.exports.contains(f));
    Format::ALL.into_iter().filter(exported).collect()
}

/// How a listed file's contents are changed.
pub(crate) fn edit(item: &Item) -> Edit {
    usable(item).map_or(Edit::No, |r| r.edit)
}

/// How a listed file is shown.
pub(crate) fn preview(item: &Item) -> Option<Preview> {
    usable(item).map(|r| r.preview)
}

/// What cannot be done with a listed file and why, or how it is done elsewhere, in the window's language ("" if
/// there is nothing to say).
pub(crate) fn limit(item: &Item) -> String {
    let limit = usable(item).map_or("", |r| r.limit);
    if limit.is_empty() { String::new() } else { text(limit) }
}

/// Which formats other files of this kind have and this one not, one reason a line: "openFormats, XML: …". `imports`
/// is what is offered for it.
pub(crate) fn not_offered(item: &Item, imports: &[Format]) -> String {
    let mut reasons: Vec<(&str, Vec<String>)> = Vec::new();
    for missing in usable(item).map(|r| r.missing(imports)).unwrap_or_default() {
        let what = if missing.import_only { import_title(missing.format) } else { format_name(missing.format) };
        match reasons.iter_mut().find(|(why, _)| *why == missing.why) {
            Some((_, formats)) => formats.push(what),
            None => reasons.push((missing.why, vec![what])),
        }
    }
    let lines: Vec<String> = reasons.iter().map(|(why, what)| format!("{}: {}", what.join(", "), text(why))).collect();
    lines.join("\n")
}

fn format_name(format: Format) -> String {
    if format == Format::Text { text("Text") } else { format.name().to_owned() }
}

/// "Import XML", in the window's language.
fn import_title(format: Format) -> String {
    text_with("Import {}", &format_name(format))
}

#[cfg(test)]
mod tests;
