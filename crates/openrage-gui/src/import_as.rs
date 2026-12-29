//! "Import XML…" and "Import text…" of a file's context menu: the way back of "Export to XML…" and
//! "Export to text…" ([`crate::exports`]).

use crate::editor::Original;
use anyhow::Context;
use openrage_app::textfile::TextFile;

use crate::*;

/// What a file's content can be imported from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ImportAs {
    Xml,
    Text,
}

impl ImportAs {
    /// The value of the row's `import-as`, which titles the menu entry.
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Xml => "xml",
            Self::Text => "text",
        }
    }
}

/// Why a file is not imported into.
const ONLY_READ: &str = "files of this kind can be read but not written yet";

/// What a file of the list can be imported from. The list goes by the name alone; whether this very file can be
/// written is found out when it is read.
pub(crate) fn of(listing: &Listing, item: &Item) -> Option<ImportAs> {
    use exports::Export;
    let exports = exports::of(listing, item);
    // The app state is borrowed while rows are made, so the game is told by its label.
    let metadata = ["GTA V", "GTA V Enhanced", "RDR2", "GTA VI"].contains(&game_label().as_str());
    if exports.contains(&Export::Xml) && metadata {
        return Some(ImportAs::Xml);
    }
    let text = exports.contains(&Export::Text) && text_file(&item.name).is_some_and(TextFile::can_import);
    text.then_some(ImportAs::Text)
}

/// A file as it is now, with the way to put new content into it.
enum Target {
    Xml(Original),
    Text(TextFile, Vec<u8>),
}

impl Target {
    /// Reads the file, and refuses one that cannot be written before anyone picks a file for it.
    fn read(ui: &AppWindow, vpath: &str, how: ImportAs) -> anyhow::Result<Self> {
        match how {
            // GTA V's path nodes and navigation meshes, GTA VI's collisions: XML too, but no metadata.
            ImportAs::Xml if let Some(kind) = text_file(vpath) => {
                Ok(Self::Text(kind, read_text_original(ui, kind, vpath)?))
            }
            ImportAs::Xml if is_gta6() => {
                anyhow::ensure!(xmlview::gta6_can_edit(vpath), ONLY_READ);
                Ok(Self::Xml(Original::Gta6(read_gta6_file(vpath)?)))
            }
            ImportAs::Xml => {
                let original = read_metadata(vpath)?;
                anyhow::ensure!(original.is_writable(), ONLY_READ);
                Ok(Self::Xml(Original::File(original)))
            }
            ImportAs::Text => {
                let kind = text_file(vpath).ok_or_else(|| anyhow::anyhow!("it has no text form"))?;
                Ok(Self::Text(kind, read_text_original(ui, kind, vpath)?))
            }
        }
    }

    /// The file with the content of `source`; `None` if that changes nothing.
    fn edited(&self, source: &[u8]) -> anyhow::Result<Option<Vec<u8>>> {
        // Lossy would write replacement characters into the game's file.
        let text = std::str::from_utf8(source).map_err(|_| anyhow::anyhow!("it is not UTF-8 text"))?;
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        match self {
            Self::Xml(Original::File(original)) => original.edited(text),
            Self::Xml(Original::Gta6(original)) => {
                let (data, changes) = openrage_app::metadata::edit_gta6(original, text)?;
                Ok((!changes.is_empty()).then_some(data))
            }
            Self::Text(kind, original) => kind.from_text(text, original),
        }
    }

    /// Name and extension of the files the dialog lists.
    fn filter(&self) -> (&'static str, &'static str) {
        match self {
            Self::Xml(_) => ("XML", "xml"),
            Self::Text(kind, _) => (kind.name(), kind.text_extension()),
        }
    }
}

/// Asks for an edited export and puts its content into the file at `vpath`, in the overlay folder (undoable).
pub(crate) fn import(ui: &AppWindow, vpath: String, how: ImportAs) {
    // Also before the read: the file may be half rewritten.
    if mods_ui::refuse_while_writing(ui) {
        return;
    }
    let name = vpath.rsplit('/').next().unwrap_or(&vpath).to_owned();
    let target = match Target::read(ui, &vpath, how) {
        Ok(t) => t,
        Err(e) => return show_error(ui, format!("Cannot import into {name}: {e:#}")),
    };
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let (kind, ext) = target.filter();
        let title = format!("Import into {name}");
        let Some(file) = rfd::FileDialog::new().set_title(title).add_filter(kind, &[ext]).pick_file() else { return };
        let _ = weak.upgrade_in_event_loop(move |ui| import_file(&ui, vpath, how, file));
    });
}

/// Puts the content of `file` into the file at `vpath`, which is read again: it may have changed while the dialog
/// was open.
pub(crate) fn import_file(ui: &AppWindow, vpath: String, how: ImportAs, file: PathBuf) {
    if mods_ui::refuse_while_writing(ui) {
        return;
    }
    let name = vpath.rsplit('/').next().unwrap_or(&vpath).to_owned();
    let source = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let edited = Target::read(ui, &vpath, how)
        .and_then(|t| t.edited(&std::fs::read(&file).with_context(|| format!("reading {source}"))?));
    match edited {
        Ok(None) => ui.set_status(format!("{source} says the same as {name}; nothing changed").into()),
        Ok(Some(data)) => {
            let weak = ui.as_weak();
            save_file(ui, vpath, data, format!("Imported {source} into {name}"), move |result| {
                let Some(ui) = weak.upgrade() else { return };
                match result {
                    Ok(message) => ui.set_status(message.into()),
                    Err(e) => show_error(&ui, format!("Cannot import {source} into {name}: {e}")),
                }
            });
        }
        Err(e) => show_error(ui, format!("Cannot import {source} into {name}: {e:#}")),
    }
}

#[cfg(test)]
mod tests;
