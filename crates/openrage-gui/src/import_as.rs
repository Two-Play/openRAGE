//! "Import XML…" and "Import text…" of a file's context menu: the way back of "Export to XML…" and
//! "Export to text…" ([`crate::exports`]), which leaves out what says the same as the file.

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

/// Why a file is not imported into.
const ONLY_READ: &str = "files of this kind can be read but not written yet";

/// How a file of the list is edited with an export in `format`; `None` for one that is replaced with it instead
/// ([`crate::callbacks`]). The list goes by the name alone; whether this very file can be written is found out when
/// it is read.
pub(crate) fn of(item: &Item, format: Format) -> Option<ImportAs> {
    if !file_types::imports(item).contains(&format) {
        return None;
    }
    let text = text_file(&item.name).is_some();
    match format {
        Format::Text => text.then_some(ImportAs::Text),
        // A model has its own window for that.
        Format::Xml if text => Some(ImportAs::Xml),
        Format::Xml if openrage_app::obj::replace::can_replace(&item.name) => None,
        Format::Xml => Some(ImportAs::Xml),
        _ => None,
    }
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
            // Path nodes, navigation meshes, records, GTA VI's collisions and the like: XML too, but no metadata.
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
            Self::Xml(Original::Form(form, original)) => form.from_text(text, original),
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
    let title = text_with("Import into {}", &name);
    std::thread::spawn(move || {
        let (kind, ext) = target.filter();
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
    let lights = match how {
        ImportAs::Xml => {
            openrage_app::rdr2::light_check::of_file(file_types::open_game().unwrap_or(file_types::GTA5), &vpath, &file)
        }
        ImportAs::Text => Vec::new(),
    };
    match edited {
        Ok(None) => ui.set_status(told(format!("{source} says the same as {name}; nothing changed")).into()),
        Ok(Some(data)) => {
            let weak = ui.as_weak();
            save_file(ui, vpath, data, format!("Imported {source} into {name}"), move |result| {
                let Some(ui) = weak.upgrade() else { return };
                match result {
                    Ok(message) => match editor::check::with_lights(&message, &lights) {
                        Some(warning) => show_warning(&ui, warning),
                        None => ui.set_status(told(message).into()),
                    },
                    Err(e) => show_error(&ui, format!("Cannot import {source} into {name}: {e}")),
                }
            });
        }
        Err(e) => show_error(ui, format!("Cannot import {source} into {name}: {e:#}")),
    }
}

#[cfg(test)]
mod tests;
