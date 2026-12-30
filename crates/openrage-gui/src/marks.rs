//! Selecting several rows of the file list: Ctrl+click adds or removes a row,
//! Shift+click takes everything from the last clicked row up to it, Ctrl+A
//! takes all. The preview stays on the row selected by a plain click.

use std::collections::BTreeSet;

use crate::*;

/// The rows selected together, as indices into the listing's items.
#[derive(Debug, Default)]
pub(crate) struct Marks {
    set: BTreeSet<usize>,
    /// The visible row a Shift+click starts from.
    anchor: Option<usize>,
    /// The listing the marks belong to (its path and size): marks of a
    /// listing that was replaced since are ignored.
    stamp: (String, usize),
}

impl Marks {
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    fn stamp(listing: &Listing) -> (String, usize) {
        (listing.vpath.clone(), listing.items.len())
    }

    /// Forgets marks made on another listing.
    fn adopt(&mut self, listing: &Listing) {
        if self.stamp != Self::stamp(listing) {
            *self = Self { stamp: Self::stamp(listing), ..Self::default() };
        }
    }

    /// The marked items of `listing`, in item order.
    pub(crate) fn items(&self, listing: &Listing) -> Vec<usize> {
        if self.stamp != Self::stamp(listing) {
            return Vec::new();
        }
        self.set.iter().copied().filter(|&i| i < listing.items.len()).collect()
    }

    /// Ctrl+click on visible row `row`: adds it to the selection or takes it
    /// out. The first one also takes the row selected so far (`primary`) along.
    pub(crate) fn toggle(&mut self, listing: &Listing, visible: &[usize], row: usize, primary: Option<usize>) {
        self.adopt(listing);
        let Some(&idx) = visible.get(row) else { return };
        if self.set.is_empty() {
            self.set.extend(primary.filter(|&p| p != idx));
            self.set.insert(idx);
        } else if !self.set.remove(&idx) {
            self.set.insert(idx);
        }
        self.anchor = Some(row);
    }

    /// Shift+click on visible row `row`: selects everything from the row
    /// clicked before (or the selected row `primary_row`) up to it.
    pub(crate) fn range(&mut self, listing: &Listing, visible: &[usize], row: usize, primary_row: Option<usize>) {
        self.adopt(listing);
        if row >= visible.len() {
            return;
        }
        let from = self.anchor.or(primary_row).filter(|&a| a < visible.len()).unwrap_or(row);
        self.anchor = Some(from);
        self.set = visible[from.min(row)..=from.max(row)].iter().copied().collect();
    }

    /// Ctrl+A: every visible row.
    pub(crate) fn all(&mut self, listing: &Listing, visible: &[usize]) {
        self.adopt(listing);
        self.set = visible.iter().copied().collect();
    }
}

/// The items an action on "the selection" works on: the marked ones, or the selected one.
pub(crate) fn picked(a: &App) -> Vec<usize> {
    let Some(listing) = &a.listing else { return Vec::new() };
    let marked = a.marks.items(listing);
    if marked.is_empty() { a.selected.into_iter().collect() } else { marked }
}

/// What "Export to" converts of an item: the formats of a file, or for folders and archives, which may hold any
/// type, all of the game's. Inside a texture dictionary, an audio container or the history there is nothing to
/// convert this way.
pub(crate) fn offers(listing: &Listing, item: &Item) -> Vec<Format> {
    if matches!(listing.location, Location::Textures { .. } | Location::Audio { .. } | Location::History)
        || item.mark == Some(Mark::Removed)
    {
        return Vec::new();
    }
    if item.kind.is_container() { file_types::all_exports() } else { file_types::exports(item).to_vec() }
}

/// The entries of an "Export to" menu for several files: the formats, and everything at once.
pub(crate) fn export_menu(formats: &[Format]) -> ModelRc<SharedString> {
    if formats.is_empty() {
        return ModelRc::default();
    }
    let all = (formats.len() > 1).then_some("all");
    let keys: Vec<SharedString> = formats.iter().map(|f| f.key()).chain(all).map(SharedString::from).collect();
    ModelRc::new(VecModel::from(keys))
}

/// Ctrl+click (`range` false) or Shift+click on visible row `row`.
pub(crate) fn mark_row(ui: &AppWindow, row: usize, range: bool) {
    with_app(|a| {
        let Some(listing) = &a.listing else { return };
        let primary_row = a.selected.and_then(|s| a.visible.iter().position(|&v| v == s));
        if range {
            a.marks.range(listing, &a.visible, row, primary_row);
        } else {
            a.marks.toggle(listing, &a.visible, row, a.selected);
        }
    });
    show(ui, true);
}

/// Ctrl+A.
pub(crate) fn mark_all(ui: &AppWindow) {
    with_app(|a| {
        if let Some(listing) = &a.listing {
            a.marks.all(listing, &a.visible);
        }
    });
    show(ui, true);
}

/// Drops the selection of several rows (a plain click, or an action on one row).
pub(crate) fn drop_marks(ui: &AppWindow) {
    let had = with_app(|a| {
        let had = a.listing.as_ref().is_some_and(|l| !a.marks.items(l).is_empty());
        a.marks.clear();
        had
    });
    if had {
        show(ui, false);
    }
}

/// What the window shows of the marks.
#[derive(Debug, Default, PartialEq, Eq)]
struct Shown {
    /// Per visible row: whether it is marked.
    rows: Vec<bool>,
    count: usize,
    /// What "Export to" offers for the marked files together.
    formats: Vec<Format>,
}

fn shown(a: &App) -> Shown {
    let Some(listing) = &a.listing else { return Shown::default() };
    let marked: BTreeSet<usize> = a.marks.items(listing).into_iter().collect();
    let offered: Vec<Vec<Format>> = marked.iter().map(|&i| offers(listing, &listing.items[i])).collect();
    Shown {
        rows: a.visible.iter().map(|i| marked.contains(i)).collect(),
        count: marked.len(),
        formats: Format::ALL.into_iter().filter(|f| offered.iter().any(|o| o.contains(f))).collect(),
    }
}

/// Shows the marks in the file list; `announce` also says how many there are.
pub(crate) fn show(ui: &AppWindow, announce: bool) {
    let shown = with_app(|a| shown(a));
    groups::show_selection(ui);
    if shown.count == 0 && ui.get_marked_count() == 0 && !announce {
        return; // nothing was marked and nothing is: the rows are as they should be
    }
    let files = ui.get_files();
    for (row, &marked) in shown.rows.iter().enumerate() {
        if let Some(data) = slint::Model::row_data(&files, row).filter(|d| d.marked != marked) {
            slint::Model::set_row_data(&files, row, FileRow { marked, ..data });
        }
    }
    ui.set_marked_count(shown.count as i32);
    ui.set_marked_exports(export_menu(&shown.formats));
    if shown.count > 0 {
        ui.set_can_extract(true);
    }
    if announce {
        ui.set_status(format!("{} selected", plural(shown.count)).into());
    }
}

fn plural(n: usize) -> String {
    if n == 1 { "1 item".into() } else { format!("{n} items") }
}

#[cfg(test)]
mod tests;
