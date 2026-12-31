//! Following a link from metadata to the file it names: the file is looked
//! up in the search index (off the UI thread) and opened the way the main
//! window opens it; several or no matches run a search in the main window.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use openrage_app::xmltree::explain::{Link, LinkKind, Names, hash_of};
use slint::ComponentHandle;

use crate::{AppWindow, XmlWindow};

/// What to do with a link.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LinkAction {
    Open,
    ShowInFolder,
    Search,
}

impl LinkAction {
    /// The action names the window's callbacks use.
    pub(crate) fn parse(action: &str) -> Option<Self> {
        match action {
            "open" => Some(Self::Open),
            "show-in-folder" => Some(Self::ShowInFolder),
            "search" => Some(Self::Search),
            _ => None,
        }
    }
}

/// Follows a link for a window.
pub(crate) type Opener = Rc<dyn Fn(&XmlWindow, &Link, LinkAction)>;

/// What a window needs from the rest of the app: names for hashes, and
/// following links. Tests pass stubs.
#[derive(Clone)]
pub(crate) struct Services {
    pub(crate) names: Rc<dyn Names>,
    pub(crate) opener: Opener,
}

impl Services {
    /// The names the app knows (built in, and those learned from the search
    /// index) and files found through the search index.
    pub(crate) fn of(ui: &AppWindow) -> Self {
        let main = ui.as_weak();
        let opener: Opener = Rc::new(move |win: &XmlWindow, link: &Link, action| {
            if let Some(ui) = main.upgrade() {
                follow(&ui, win, link, action);
            }
        });
        Services { names: Rc::new(known_name), opener }
    }
}

/// The name behind a hash, if the app knows one.
fn known_name(hash: u32) -> Option<String> {
    let name = rage_formats::names::value(hash);
    (!name.is_empty() && hash_of(&name).is_none()).then_some(name)
}

/// What looking for a linked file came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Found {
    /// One file (the first copy if several archives have it).
    One(String),
    /// Several different files (e.g. a `.ydr` and a `.yft` of that name).
    Several(usize),
    None,
}

/// Sorts it out: copies of one file count once (the first, base game before updates).
pub(crate) fn decide(vpaths: &[String]) -> Found {
    let mut names: Vec<String> =
        vpaths.iter().map(|v| v.rsplit('/').next().unwrap_or(v).to_ascii_lowercase()).collect();
    names.sort_unstable();
    names.dedup();
    match names.len() {
        0 => Found::None,
        1 => Found::One(vpaths[0].clone()),
        n => Found::Several(n),
    }
}

/// Whether `file` is `name` (or a name with the hash `0x…`) with one of the extensions.
pub(crate) fn is_named(file: &str, name: &str, extensions: &[&str]) -> bool {
    let lower = file.to_ascii_lowercase();
    let Some(ext) = extensions.iter().find(|e| lower.ends_with(*e)) else { return false };
    let stem = &lower[..lower.len() - ext.len()];
    match name.strip_prefix("0x").and_then(|h| u32::from_str_radix(h, 16).ok()) {
        Some(hash) => rage_core::hash::joaat(stem) == hash,
        None => stem.eq_ignore_ascii_case(name),
    }
}

/// The files of the index at `index` named `name` with one of `extensions`,
/// base game first (slow: call it off the UI thread).
pub(crate) fn find(index: &Path, name: &str, extensions: &[&str]) -> Result<Vec<String>, String> {
    if !index.exists() {
        return Err("the search index has not been built yet".into());
    }
    let index = rage_index::Index::open(index).map_err(|e| e.to_string())?;
    let results = index.search(name, 400, None).map_err(|e| e.to_string())?;
    let mut out: Vec<String> =
        results.hits.into_iter().filter(|h| is_named(&h.name, name, extensions)).map(|h| h.vpath).collect();
    out.sort_by_key(|v| (v.starts_with("update"), v.len()));
    Ok(out)
}

/// Follows a link: a search right away, else finding the file first.
fn follow(ui: &AppWindow, win: &XmlWindow, link: &Link, action: LinkAction) {
    if action == LinkAction::Search || link.kind.extensions().is_empty() {
        win.set_status(crate::told(format!("Searching for {} in the main window …", link.name)).into());
        crate::start_search(ui, link.name.clone(), true);
        return;
    }
    let what = format!("{} {}", crate::file_types::text(link.kind.label()), link.name);
    let index: Option<PathBuf> = crate::with_app(|a| a.game_dir.clone()).and_then(|d| openrage_app::index_path(&d));
    let Some(index) = index else {
        win.set_status(crate::told(format!("Cannot look for the {what}: no game folder is open.")).into());
        return;
    };
    win.set_status(crate::told(format!("Looking for the {what} …")).into());
    let (main, w, link) = (ui.as_weak(), win.as_weak(), link.clone());
    std::thread::spawn(move || {
        let found = find(&index, &link.name, link.kind.extensions());
        let _ = main.upgrade_in_event_loop(move |ui| {
            if let Some(win) = w.upgrade() {
                let msg = arrive(&ui, &link, action, found);
                win.set_status(crate::told(msg).into());
            }
        });
    });
}

/// Acts on what was found and says what happened.
fn arrive(ui: &AppWindow, link: &Link, action: LinkAction, found: Result<Vec<String>, String>) -> String {
    let what = format!("{} {}", crate::file_types::text(link.kind.label()), link.name);
    match found.map(|v| decide(&v)) {
        Err(e) => format!("Cannot look for the {what}: {e}."),
        Ok(Found::One(vpath)) => open_found(ui, &vpath, action),
        Ok(Found::Several(n)) => {
            crate::start_search(ui, link.name.clone(), true);
            format!("{n} files are named {}: the main window lists them.", link.name)
        }
        Ok(Found::None) => {
            crate::start_search(ui, link.name.clone(), true);
            format!("No file found for the {what}; the main window searches for the name.")
        }
    }
}

/// Opens a found file like the main window does, or shows it there.
fn open_found(ui: &AppWindow, vpath: &str, action: LinkAction) -> String {
    let lower = vpath.to_ascii_lowercase();
    let mut model = LinkKind::Model.extensions().iter().chain(LinkKind::DrawableDictionary.extensions());
    if action == LinkAction::ShowInFolder {
        crate::show_in_folder(ui, vpath);
        return format!("Showing {vpath} in the main window.");
    }
    if super::shows_as_map(vpath) {
        crate::scene::open_map(ui, vpath.to_owned());
    } else if openrage_app::metadata::is_metadata(&lower) {
        crate::open_xml_view(ui, vpath.to_owned());
    } else if crate::browser::is_texture_dict(&lower) {
        crate::navigate(ui, vpath, true);
    } else if model.any(|e| lower.ends_with(e)) {
        crate::open_model(ui, vpath.to_owned(), None);
    } else {
        crate::show_in_folder(ui, vpath);
        return format!("Showing {vpath} in the main window.");
    }
    format!("Opened {vpath}.")
}
