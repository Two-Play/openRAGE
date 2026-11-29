use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openrage_app::metadata::{Encoding, Xml};
use openrage_app::xmltree::explain::{Link, LinkKind};
use slint::Model;

use crate::xmlview::{LinkAction, Services, newest, open_with};
use crate::{AppWindow, XmlWindow};

pub(super) const MAP: &str = "<CMapData>\n  <name>test map</name>\n  <entities>\n    <Item>\n      <archetypeName>alpha</archetypeName>\n      <flags value=\"16\"/>\n    </Item>\n    <Item>\n      <archetypeName>beta</archetypeName>\n    </Item>\n  </entities>\n</CMapData>\n";

/// A map whose first entity is named by a hash (`0xF00D` = `alpha_tree` for [`names`]).
pub(super) const HASHED_MAP: &str = r#"<CMapData>
  <name>test map</name>
  <parent>hash_0000BEEF</parent>
  <flags value="1572864" />
  <physicsDictionaries>
    <Item>test_col</Item>
  </physicsDictionaries>
  <entities>
    <Item type="CEntityDef">
      <archetypeName>hash_0000F00D</archetypeName>
      <flags value="16" />
      <lodDist value="150" />
      <lodLevel>LODTYPES_DEPTH_HD</lodLevel>
      <position x="1" y="2" z="3" />
    </Item>
    <Item type="CEntityDef">
      <archetypeName>beta</archetypeName>
      <flags value="0" />
      <lodDist value="20" />
      <lodLevel>LODTYPES_DEPTH_LOD</lodLevel>
      <position x="-5" y="0" z="0" />
    </Item>
  </entities>
  <entitiesExtentsMin x="-5" y="0" z="0" />
  <entitiesExtentsMax x="1" y="2" z="3" />
</CMapData>
"#;

pub(super) fn xml(text: &str, encoding: Encoding) -> Xml {
    Xml { text: text.into(), encoding, root: None, errors: Vec::new() }
}

/// The names the stubbed lookup knows.
pub(super) fn names(hash: u32) -> Option<String> {
    match hash {
        0xBEEF => Some("parent_map".into()),
        0xF00D => Some("alpha_tree".into()),
        _ => None,
    }
}

/// What the stubbed opener was asked to do.
pub(super) type Calls = Rc<RefCell<Vec<(LinkKind, String, LinkAction)>>>;

/// Services with [`names`] and an opener that only records its calls.
pub(super) fn stubs() -> (Services, Calls) {
    let calls: Calls = Rc::default();
    let c = Rc::clone(&calls);
    let opener = Rc::new(move |_: &XmlWindow, link: &Link, action: LinkAction| {
        c.borrow_mut().push((link.kind, link.name.clone(), action));
    });
    (Services { names: Rc::new(names), opener }, calls)
}

/// Services whose name lookup counts its calls.
pub(super) fn counting() -> (Services, Rc<Cell<usize>>) {
    let count = Rc::new(Cell::new(0));
    let c = Rc::clone(&count);
    let lookup = move |hash: u32| {
        c.set(c.get() + 1);
        names(hash)
    };
    (Services { names: Rc::new(lookup), opener: Rc::new(|_: &XmlWindow, _: &Link, _| {}) }, count)
}

/// Opens a window with stubbed services.
pub(super) fn opened_with(ui: &AppWindow, vpath: &str, text: &str, services: Services) -> XmlWindow {
    open_with(ui, vpath.into(), xml(text, Encoding::Pso), services);
    newest().expect("an XML window")
}

pub(super) fn labels(win: &XmlWindow) -> Vec<String> {
    let nodes = win.get_nodes();
    (0..nodes.row_count()).filter_map(|i| nodes.row_data(i)).map(|r| r.label.to_string()).collect()
}

/// The field rows as (key, value, note, link).
pub(super) fn fields(win: &XmlWindow) -> Vec<(String, String, String, String)> {
    let f = win.get_fields();
    (0..f.row_count())
        .filter_map(|i| f.row_data(i))
        .map(|r| (r.key.to_string(), r.value.to_string(), r.note.to_string(), r.link.to_string()))
        .collect()
}

pub(super) fn facts(win: &XmlWindow) -> Vec<(String, String)> {
    let f = win.get_overview_facts();
    (0..f.row_count()).filter_map(|i| f.row_data(i)).map(|r| (r.key.to_string(), r.value.to_string())).collect()
}

/// The table rows as (number, cell texts).
pub(super) fn table_rows(win: &XmlWindow) -> Vec<(i32, Vec<String>)> {
    let rows = win.get_table_rows();
    (0..rows.row_count())
        .filter_map(|i| rows.row_data(i))
        .map(|r| (r.number, r.cells.iter().map(|c| c.text.to_string()).collect()))
        .collect()
}
