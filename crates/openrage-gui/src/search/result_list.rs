//! The items and summaries of the search results and of the list of changes made by mods, and showing either list.

use super::{ModFiles, mod_mark};
use crate::*;

/// The item of a search hit, marked when it comes from the mods folder.
pub(super) fn hit_item(h: &rage_index::Hit, mods: &ModFiles) -> Item {
    Item {
        name: h.name.clone(),
        kind: match h.kind {
            EntryTag::Dir => ItemKind::Dir,
            EntryTag::Archive => ItemKind::Archive,
            EntryTag::File => ItemKind::File,
            EntryTag::Resource => ItemKind::Resource,
        },
        size: h.size,
        info: hit_info(&h.reason).into(),
        entry: None,
        vpath: Some(h.vpath.clone()),
        mark: mod_mark(mods, &h.vpath),
        detail: None,
    }
}

/// Why a hit was found, for its info column.
fn hit_info(reason: &HitReason) -> &'static str {
    match reason {
        HitReason::Name => legend::HIT_NAME,
        HitReason::NameHash => legend::HIT_HASH,
        HitReason::Content => legend::HIT_TEXT,
    }
}

/// What was searched for: the hash and its known names, or the text and its hash.
fn query_summary(text: &str, results: &rage_index::SearchResults) -> String {
    match results.hash {
        Some(hash) => {
            let names = if results.dictionary.is_empty() {
                "no known name".to_owned()
            } else {
                results.dictionary.iter().map(|s| format!("\"{s}\"")).collect::<Vec<_>>().join(", ")
            };
            format!("Hash 0x{hash:08X} ({hash} / {}) = {names}", hash as i32)
        }
        None if results.pattern => format!("Names like \"{text}\""),
        None if text.is_empty() => format!("Everything with {}", results.filter.describe()),
        None => format!("\"{text}\" · joaat 0x{:08X} ({})", results.query_hash, results.query_hash as i32),
    }
}

/// The search summary line: the query, how many hits in how long, and whether the index is complete.
pub(super) fn search_summary(
    query: &str,
    results: &rage_index::SearchResults,
    hits: usize,
    complete: bool,
    ms: u128,
) -> String {
    let text = rage_index::Query::parse(query).text;
    let mut summary = query_summary(&text, results);
    if !text.is_empty() && !results.filter.is_empty() {
        summary.push_str(&format!(" · {}", results.filter.describe()));
    }
    let more = if results.limited { " (there are more)" } else { "" };
    summary.push_str(&format!(" · {hits} hits{more} in {ms} ms"));
    if !complete {
        summary.push_str(" · the index is still being built, there may be more");
    }
    summary
}

/// The mark of a change made by mods.
fn change_mark(kind: ChangeKind) -> Mark {
    match kind {
        ChangeKind::Added => Mark::Added,
        ChangeKind::NewFile => Mark::New,
        ChangeKind::Removed => Mark::Removed,
        ChangeKind::Modified => Mark::Changed,
        ChangeKind::ReplacedFile | ChangeKind::IdenticalCopy => Mark::Replaced,
    }
}

/// The item of a change; `in_game` for a change made to the game's own files (its path led by `!`).
pub(super) fn change_item(c: &rage_mods::Change) -> Item {
    let in_game = c.vpath.strip_prefix('!');
    let (vpath, in_game) = (in_game.unwrap_or(&c.vpath), in_game.is_some());
    Item {
        name: vpath.rsplit('/').next().unwrap_or_default().to_owned(),
        kind: if c.is_dir {
            ItemKind::Dir
        } else if vpath.to_ascii_lowercase().ends_with(".rpf") {
            ItemKind::Archive
        } else {
            ItemKind::File
        },
        size: c.size,
        // The mark shows the kind; the info says where the change is.
        info: if in_game { legend::IN_THE_GAME.into() } else { c.kind.label().into() },
        entry: None,
        vpath: Some(vpath.to_owned()),
        mark: Some(change_mark(c.kind)),
        detail: None,
    }
}

/// The summary line of the changes: how many from how many files, in the game files, and unchanged copies.
pub(super) fn changes_summary(changes: &[rage_mods::Change], items: usize, files: usize, ms: u128) -> String {
    let identical = changes.iter().filter(|c| c.kind == ChangeKind::IdenticalCopy).count();
    let in_game = changes.iter().filter(|c| c.vpath.starts_with('!')).count();
    let mut summary =
        format!("{} changes from {} files in the {} folder · {ms} ms", items - in_game, files, overlay_name());
    if in_game > 0 {
        summary.push_str(&format!(" · {in_game} in the game files"));
    }
    if identical > 0 {
        let noun = if identical == 1 { "copy" } else { "copies" };
        summary.push_str(&format!(" · {identical} unchanged {noun} of game files (can be deleted)"));
    }
    summary
}

/// Shows a list of search results or changes in the file list, recording it in the history when `record`.
pub(super) fn show_list(ui: &AppWindow, listing: Listing, summary: String, record: bool, show_language: bool) {
    let vpath = listing.vpath.clone();
    with_app(|a| {
        if record {
            a.history.push(&vpath);
        }
        a.listing = Some(listing);
        a.selected = None;
        a.filter.clear();
    });
    ui.set_filter(SharedString::new());
    set_location(ui, &vpath);
    ui.set_search_mode(true);
    ui.set_show_language(show_language);
    ui.set_search_summary(told(summary).into());
    ui.set_tree_selected(-1);
    refresh_files(ui, None);
    show_folder_info(ui);
    ui.set_status(SharedString::new());
    update_nav_buttons(ui);
}
