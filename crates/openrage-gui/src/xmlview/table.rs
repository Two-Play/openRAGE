//! A list of structures of one type as a table beside the tree: a row per
//! item, a column per simple field they share, sortable and filterable.
//! Rows are made when the list view asks for them, so lists of tens of
//! thousands of items stay quick; names behind hashes are resolved only for
//! the rows shown (sorting and filtering use the values as written).

use std::cell::RefCell;
use std::rc::Rc;

use openrage_app::xmltree::explain::{Matcher, Names, hash_of, resolve_text};
use openrage_app::xmltree::humanize;
use openrage_app::xmltree::table::{self, Column, Item};
use slint::{ComponentHandle, Model, ModelRc, ModelTracker, SharedString, VecModel};

use super::fields::{explained, link_labels};
use super::{Entry, LinkAction, Services, State};
use crate::{XmlCell, XmlColumn, XmlTableRow, XmlWindow};

/// The list shown as a table.
pub(super) struct Table {
    /// The list's entry.
    array: usize,
    /// The items' entries, in list order.
    items: Vec<usize>,
    columns: Vec<Column>,
    /// What is shown: indices into `items`, filtered and sorted.
    rows: Vec<usize>,
    /// Column and whether descending.
    sort: Option<(usize, bool)>,
    filter: Matcher,
}

type Shared = Rc<RefCell<Option<Table>>>;

/// Whether an entry is a list of structures of one type with simple fields.
pub(super) fn is_table(s: &State, id: usize) -> bool {
    let e = &s.entries[id];
    let Some(&first) = e.children.first() else { return false };
    let ty = &s.entries[first].ty;
    s.entries[first].keys.iter().any(|k| k != "Item")
        && e.children.iter().all(|&c| s.entries[c].tag == "Item" && s.entries[c].ty == *ty)
}

fn item(e: &Entry) -> Item<'_> {
    Item { keys: &e.keys, fields: &e.fields, ty: e.ty.as_deref() }
}

impl Table {
    /// The table of entry `id`, if its items make one.
    pub(super) fn of(s: &State, id: usize) -> Option<Self> {
        let items = s.entries[id].children.clone();
        let rows: Vec<Item> = items.iter().map(|&i| item(&s.entries[i])).collect();
        let columns = table::columns(&rows)?;
        let rows = (0..items.len()).collect();
        Some(Table { array: id, items, columns, rows, sort: None, filter: Matcher::default() })
    }

    /// Filters and sorts the rows again.
    pub(super) fn update(&mut self, s: &State) {
        let rows: Vec<Item> = self.items.iter().map(|&i| item(&s.entries[i])).collect();
        self.rows = table::filter(&rows, &self.columns, &self.filter);
        if let Some((col, descending)) = self.sort {
            table::sort(&rows, &mut self.rows, &self.columns[col].key, descending);
        }
    }

    /// The entry of a shown row.
    pub(super) fn entry_of(&self, row: i32) -> Option<usize> {
        usize::try_from(row).ok().and_then(|r| self.rows.get(r)).map(|&i| self.items[i])
    }
}

/// A column's title: humanized, with the name behind a hash.
fn column_title(c: &Column, names: &dyn Names) -> SharedString {
    match hash_of(&c.key).and_then(|h| names.name(h)) {
        Some(name) => format!("{} ({})", humanize(&name), c.key).into(),
        None => c.title.clone().into(),
    }
}

/// One cell: the explained value on one line.
fn cell(e: &Entry, key: &str, names: &dyn Names) -> XmlCell {
    let Some(i) = e.keys.iter().position(|k| k == key) else { return XmlCell::default() };
    let f = explained(e, i, names);
    let (link, can_open) = link_labels(f.link.as_ref());
    XmlCell { text: f.value.replace('\n', ", ").into(), note: f.note.into(), link, can_open }
}

/// The rows of the table, made when shown.
pub(super) struct Rows {
    state: Rc<RefCell<State>>,
    table: Shared,
    names: Rc<dyn Names>,
}

impl Model for Rows {
    type Data = XmlTableRow;

    fn row_count(&self) -> usize {
        self.table.borrow().as_ref().map_or(0, |t| t.rows.len())
    }

    fn row_data(&self, row: usize) -> Option<XmlTableRow> {
        let t = self.table.borrow();
        let t = t.as_ref()?;
        let index = *t.rows.get(row)?;
        let s = self.state.borrow();
        let e = &s.entries[t.items[index]];
        let cells: Vec<XmlCell> = t.columns.iter().map(|c| cell(e, &c.key, self.names.as_ref())).collect();
        Some(XmlTableRow { number: index as i32 + 1, cells: ModelRc::new(VecModel::from(cells)) })
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &()
    }
}

/// Puts the table's rows (anew) into the window.
fn show_rows(win: &XmlWindow, state: &Rc<RefCell<State>>, table: &Shared, names: &Rc<dyn Names>) {
    let rows = Rows { state: Rc::clone(state), table: Rc::clone(table), names: Rc::clone(names) };
    let (shown, all) = table.borrow().as_ref().map_or((0, 0), |t| (t.rows.len(), t.items.len()));
    win.set_table_count(if shown == all { format!("{all} rows") } else { format!("{shown} of {all} rows") }.into());
    win.set_table_rows(ModelRc::new(rows));
    win.set_table_selected(-1);
}

/// Opens the table of the selected node.
fn open_table(win: &XmlWindow, state: &Rc<RefCell<State>>, table: &Shared, names: &Rc<dyn Names>) {
    let built = {
        let s = state.borrow();
        let id = usize::try_from(win.get_selected_node()).ok().and_then(|r| s.shown.get(r).copied());
        id.and_then(|id| Table::of(&s, id).map(|t| (t, resolve_text(&s.entries[id].label, names.as_ref()))))
    };
    let Some((t, title)) = built else {
        win.set_status(crate::told("This node is not a list of structures of one kind.").into());
        return;
    };
    let columns: Vec<XmlColumn> =
        t.columns.iter().map(|c| XmlColumn { title: column_title(c, names.as_ref()) }).collect();
    *table.borrow_mut() = Some(t);
    win.set_table_title(title.into());
    win.set_table_columns(ModelRc::new(VecModel::from(columns)));
    win.set_table_sort_column(-1);
    win.set_table_sort_descending(false);
    win.set_table_filter(SharedString::new());
    show_rows(win, state, table, names);
    win.set_table_open(true);
}

/// Sorts by a column; the same column again reverses the order.
fn sort_table(win: &XmlWindow, state: &Rc<RefCell<State>>, table: &Shared, col: i32) -> Option<()> {
    let col = usize::try_from(col).ok()?;
    let mut t = table.borrow_mut();
    let t = t.as_mut().filter(|t| col < t.columns.len())?;
    let descending = t.sort.is_some_and(|(c, d)| c == col && !d);
    t.sort = Some((col, descending));
    t.update(&state.borrow());
    win.set_table_sort_column(col as i32);
    win.set_table_sort_descending(descending);
    Some(())
}

/// Selects the item of a table row in the tree (opening its list there).
fn select_in_tree(
    win: &XmlWindow,
    state: &Rc<RefCell<State>>,
    table: &Shared,
    (refresh, show_fields): (&dyn Fn(), &dyn Fn(i32)),
    row: i32,
) {
    let Some((array, id)) = table.borrow().as_ref().and_then(|t| Some((t.array, t.entry_of(row)?))) else { return };
    win.set_table_selected(row);
    state.borrow_mut().expanded.insert(array);
    refresh();
    let pos = state.borrow().shown.iter().position(|&s| s == id);
    match pos {
        Some(pos) => {
            show_fields(pos as i32);
            win.invoke_reveal_node(pos as i32);
        }
        None => win.set_status(crate::told("The filter of the tree hides this item.").into()),
    }
}

/// "Open …", "Show in folder" and "Search for this name" on a cell.
fn cell_action(win: &XmlWindow, state: &Rc<RefCell<State>>, table: &Shared, services: &Services, at: (i32, i32, &str)) {
    let (row, col, action) = at;
    let Some(action) = LinkAction::parse(action) else { return };
    let link = {
        let (t, s) = (table.borrow(), state.borrow());
        let Some(t) = t.as_ref() else { return };
        let (Some(id), Some(c)) = (t.entry_of(row), usize::try_from(col).ok().and_then(|c| t.columns.get(c))) else {
            return;
        };
        let e = &s.entries[id];
        e.keys.iter().position(|k| *k == c.key).and_then(|i| explained(e, i, services.names.as_ref()).link)
    };
    match link {
        Some(link) => (services.opener)(win, &link, action),
        None => win.set_status(crate::told("This value does not name a file.").into()),
    }
}

/// Wires the table's callbacks.
pub(super) fn wire(
    win: &XmlWindow,
    state: &Rc<RefCell<State>>,
    services: &Services,
    (refresh, show_fields): (&(impl Fn() + Clone + 'static), &(impl Fn(i32) + Clone + 'static)),
) {
    let table: Shared = Rc::new(RefCell::new(None));
    let names = Rc::clone(&services.names);
    let (w, st, t, n) = (win.as_weak(), Rc::clone(state), Rc::clone(&table), Rc::clone(&names));
    win.on_open_table(move || {
        if let Some(win) = w.upgrade() {
            open_table(&win, &st, &t, &n);
        }
    });
    let (w, st, t, n) = (win.as_weak(), Rc::clone(state), Rc::clone(&table), Rc::clone(&names));
    win.on_table_sort(move |col| {
        if let Some(win) = w.upgrade()
            && sort_table(&win, &st, &t, col).is_some()
        {
            show_rows(&win, &st, &t, &n);
        }
    });
    let (w, st, t, n) = (win.as_weak(), Rc::clone(state), Rc::clone(&table), Rc::clone(&names));
    win.on_table_filter_edited(move |text: SharedString| {
        let Some(win) = w.upgrade() else { return };
        if let Some(tb) = t.borrow_mut().as_mut() {
            tb.filter = Matcher::new(&text);
            tb.update(&st.borrow());
        }
        show_rows(&win, &st, &t, &n);
    });
    let (w, st, t, r, f) = (win.as_weak(), Rc::clone(state), Rc::clone(&table), refresh.clone(), show_fields.clone());
    win.on_table_select(move |row| {
        if let Some(win) = w.upgrade() {
            select_in_tree(&win, &st, &t, (&r, &f), row);
        }
    });
    let (w, st, t, services) = (win.as_weak(), Rc::clone(state), table, services.clone());
    win.on_table_cell_action(move |row, col, action: SharedString| {
        if let Some(win) = w.upgrade() {
            cell_action(&win, &st, &t, &services, (row, col, action.as_str()));
        }
    });
}
