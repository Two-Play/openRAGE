//! The icons of Windows programs (`.exe`) in the file list: read from the programs in the background, kept for
//! the session, and shown in place of the type's icon.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use openrage_app::pictures;
use slint::Model;

use crate::*;

type Picture = slint::SharedPixelBuffer<slint::Rgba8Pixel>;
/// The programs of the list: the rows whose icon was read, and the places still to read.
type Programs = (Vec<(usize, Picture)>, Vec<(String, preview::PreviewSource)>);

thread_local! {
    /// The icons read so far, by place; `None` for a program without one (or one that cannot be read).
    static CACHE: RefCell<HashMap<String, Option<Picture>>> = RefCell::new(HashMap::new());
    /// The places being read.
    static READING: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

/// Where a program is: the game and its path there.
fn key(game: Option<&Path>, listing: &Listing, item: &Item) -> String {
    let vpath = item.vpath.clone().unwrap_or_else(|| browser::join(&listing.vpath, &item.name));
    format!("{}|{vpath}", game.map(|g| g.display().to_string()).unwrap_or_default())
}

/// The rows of the list that show a program: their icon if it was read, and the places still to read.
fn programs(a: &App) -> Programs {
    let (mut known, mut wanted) = (Vec::new(), Vec::new());
    let Some(listing) = &a.listing else { return (known, wanted) };
    for (row, &i) in a.visible.iter().enumerate() {
        let item = &listing.items[i];
        if item.kind != ItemKind::File || !pictures::is_program(&item.name) {
            continue;
        }
        let key = key(a.game_dir.as_deref(), listing, item);
        match CACHE.with(|c| c.borrow().get(&key).cloned()) {
            Some(Some(picture)) => known.push((row, picture)),
            Some(None) => {}
            None if READING.with(|r| r.borrow().contains(&key)) => {}
            None => {
                if let Some(source) = preview::preview_source(listing, item, i, &a.game_dir, a.overlay) {
                    wanted.push((key, source));
                }
            }
        }
    }
    (known, wanted)
}

/// Reads a program's icon.
fn read(source: &preview::PreviewSource) -> Option<Picture> {
    let (width, height, rgba) = preview::image::program_icon(source)?;
    Some(Picture::clone_from_slice(&rgba, width, height))
}

/// Shows the icons of the programs in the list that were read, and reads the others in the background.
pub(crate) fn show(ui: &AppWindow) {
    let (known, wanted) = with_app(|a| programs(a));
    let files = ui.get_files();
    for (row, picture) in known {
        if let Some(data) = files.row_data(row).filter(|d| !d.has_picture) {
            files.set_row_data(row, FileRow { has_picture: true, picture: slint::Image::from_rgba8(picture), ..data });
        }
    }
    if wanted.is_empty() {
        return;
    }
    READING.with(|r| r.borrow_mut().extend(wanted.iter().map(|(key, _)| key.clone())));
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let read: Vec<(String, Option<Picture>)> = wanted.into_iter().map(|(key, s)| (key, read(&s))).collect();
        let _ = weak.upgrade_in_event_loop(move |ui| {
            for (key, picture) in read {
                READING.with(|r| r.borrow_mut().remove(&key));
                CACHE.with(|c| c.borrow_mut().insert(key, picture));
            }
            show(&ui);
        });
    });
}

#[cfg(test)]
mod tests;
