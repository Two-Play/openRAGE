//! The fields of the selected node with what their values mean, the summary
//! of the file, and following the links of fields.

use std::cell::RefCell;
use std::rc::Rc;

use openrage_app::xmltree::Node;
use openrage_app::xmltree::explain::{self, Context, Link, LinkKind, Names, resolve_text};
use openrage_app::xmltree::summary;
use slint::{ComponentHandle, Model, ModelRc, ModelTracker, SharedString, VecModel};

use super::{Entry, LinkAction, Services, State};
use crate::{InfoRow, XmlField, XmlNodeRow, XmlWindow};

/// The rows of the tree, with the names behind hashes in their labels
/// resolved when a row is shown.
pub(super) struct Labels {
    pub(super) rows: Vec<XmlNodeRow>,
    pub(super) names: Rc<dyn Names>,
}

impl Model for Labels {
    type Data = XmlNodeRow;

    fn row_count(&self) -> usize {
        self.rows.len()
    }

    fn row_data(&self, row: usize) -> Option<XmlNodeRow> {
        let mut r = self.rows.get(row)?.clone();
        r.label = resolve_text(&r.label, self.names.as_ref()).into();
        Some(r)
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &()
    }
}

/// Field `i` of an entry, explained.
pub(super) fn explained(e: &Entry, i: usize, names: &dyn Names) -> explain::Field {
    let ctx = Context { tag: &e.tag, ty: e.ty.as_deref() };
    let (key, value) = &e.fields[i];
    explain::explain(ctx, e.keys.get(i).map_or("", String::as_str), key, value, names)
}

/// A link as the window shows it: what it is, and whether there is a file to open.
pub(super) fn link_labels(link: Option<&Link>) -> (SharedString, bool) {
    match link {
        Some(l) => (l.kind.label().into(), l.kind != LinkKind::Audio),
        None => (SharedString::new(), false),
    }
}

/// The rows of the field list of an entry.
pub(super) fn rows(e: &Entry, names: &dyn Names) -> Vec<XmlField> {
    (0..e.fields.len())
        .map(|i| {
            let f = explained(e, i, names);
            let (link, can_open) = link_labels(f.link.as_ref());
            XmlField { key: f.key.into(), value: f.value.into(), note: f.note.into(), link, can_open }
        })
        .collect()
}

/// Selects a row and shows the fields of its node (names resolved now, for this node only).
pub(super) fn shower(win: &XmlWindow, state: &Rc<RefCell<State>>, services: &Services) -> impl Fn(i32) + Clone + use<> {
    let (w, state, names) = (win.as_weak(), Rc::clone(state), Rc::clone(&services.names));
    move |row: i32| {
        let Some(win) = w.upgrade() else { return };
        let s = state.borrow();
        let Some(e) = s.entry_at(row) else { return };
        win.set_selected_node(row);
        win.set_node_title(resolve_text(&e.label, names.as_ref()).into());
        win.set_fields(ModelRc::new(VecModel::from(rows(e, names.as_ref()))));
        win.set_table_available(super::table::is_table(&s, s.shown[row as usize]));
    }
}

/// The summary panel under the header.
pub(super) fn show_summary(win: &XmlWindow, tree: &Node, names: &dyn Names) {
    let s = summary::summarize(tree, names);
    win.set_overview_title(s.title.into());
    let facts: Vec<InfoRow> = s.facts.into_iter().map(|(k, v)| InfoRow { key: k.into(), value: v.into() }).collect();
    win.set_overview_facts(ModelRc::new(VecModel::from(facts)));
}

/// "Open …", "Show in folder" and "Search for this name" on a field row.
pub(super) fn wire_actions(win: &XmlWindow, state: &Rc<RefCell<State>>, services: &Services) {
    let (w, st, services) = (win.as_weak(), Rc::clone(state), services.clone());
    win.on_field_action(move |row, action: SharedString| {
        let Some(win) = w.upgrade() else { return };
        let Some(action) = LinkAction::parse(&action) else { return };
        let link = {
            let s = st.borrow();
            let Some(e) = s.entry_at(win.get_selected_node()) else { return };
            let Some(i) = usize::try_from(row).ok().filter(|&i| i < e.fields.len()) else { return };
            explained(e, i, services.names.as_ref()).link
        };
        match link {
            Some(link) => (services.opener)(&win, &link, action),
            None => win.set_status(crate::told("This value does not name a file.").into()),
        }
    });
}
