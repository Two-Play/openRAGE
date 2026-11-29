use openrage_app::xmltree::explain::LinkKind;
use slint::Model;

use super::support::*;
use crate::XmlWindow;
use crate::test_env::main_window;
use crate::xmlview::LinkAction;

const ENTITIES_ROW: i32 = 2;

fn columns(win: &XmlWindow) -> Vec<String> {
    win.get_table_columns().iter().map(|c| c.title.to_string()).collect()
}

fn numbers(win: &XmlWindow) -> Vec<i32> {
    table_rows(win).into_iter().map(|(n, _)| n).collect()
}

fn table_of_entities() -> (XmlWindow, Calls) {
    let ui = main_window();
    let (services, calls) = stubs();
    let win = opened_with(&ui, "x/test.ymap", HASHED_MAP, services);
    win.invoke_select(ENTITIES_ROW);
    assert!(win.get_table_available());
    win.invoke_open_table();
    assert!(win.get_table_open());
    (win, calls)
}

#[test]
fn only_lists_of_one_kind_of_structure_offer_a_table() {
    let ui = main_window();
    let (services, _) = stubs();
    let win = opened_with(&ui, "x/test.ymap", HASHED_MAP, services);
    assert!(!win.get_table_available());
    win.invoke_select(3);
    assert!(!win.get_table_available());
    win.invoke_select(1);
    assert!(!win.get_table_available());
    win.invoke_open_table();
    assert!(!win.get_table_open());
    assert_eq!(win.get_status(), "This node is not a list of structures of one kind.");
}

#[test]
fn the_table_has_a_column_per_shared_field_and_a_row_per_item() {
    let (win, _) = table_of_entities();
    assert_eq!(win.get_table_title(), "Entities (2)");
    assert_eq!(win.get_table_count(), "2 rows");
    assert_eq!(columns(&win), ["Archetype name", "Flags", "Lod dist", "Lod level", "Position"]);
    assert_eq!(
        table_rows(&win),
        [
            (1, ["alpha_tree", "16  (0x10)", "150", "LODTYPES_DEPTH_HD", "1, 2, 3"].map(String::from).to_vec()),
            (2, ["beta", "0", "20", "LODTYPES_DEPTH_LOD", "-5, 0, 0"].map(String::from).to_vec()),
        ]
    );
    let first = win.get_table_rows().row_data(0).expect("a row");
    let cell = first.cells.row_data(0).expect("a cell");
    assert_eq!((cell.link.as_str(), cell.can_open), ("model", true));
    assert_eq!(cell.note, "name of hash_0000F00D · model");
}

#[test]
fn clicking_a_header_sorts_by_number_and_again_reverses() {
    let (win, _) = table_of_entities();
    win.invoke_table_sort(2);
    assert_eq!(numbers(&win), [2, 1]);
    assert_eq!((win.get_table_sort_column(), win.get_table_sort_descending()), (2, false));
    win.invoke_table_sort(2);
    assert_eq!(numbers(&win), [1, 2]);
    assert!(win.get_table_sort_descending());
    win.invoke_table_sort(4);
    assert_eq!(numbers(&win), [2, 1]);
    win.invoke_table_sort(9);
    assert_eq!(win.get_table_sort_column(), 4);
}

#[test]
fn the_filter_keeps_matching_rows_and_the_sort_order() {
    let (win, _) = table_of_entities();
    win.invoke_table_sort(2);
    win.invoke_table_filter_edited("LOD".into());
    assert_eq!(numbers(&win), [2, 1]);
    win.invoke_table_filter_edited("beta".into());
    assert_eq!(numbers(&win), [2]);
    assert_eq!(win.get_table_count(), "1 of 2 rows");
    win.invoke_table_filter_edited("".into());
    assert_eq!(win.get_table_count(), "2 rows");
}

#[test]
fn selecting_a_row_selects_its_item_in_the_tree_and_keeps_the_table() {
    let (win, _) = table_of_entities();
    win.invoke_table_sort(2);
    win.invoke_table_select(0);
    assert_eq!(win.get_table_selected(), 0);
    assert_eq!(win.get_selected_node(), 4);
    assert_eq!(win.get_node_title(), "CEntityDef #2 · beta");
    assert!(win.get_table_open());
    win.invoke_table_select(7);
    assert_eq!(win.get_selected_node(), 4);
}

#[test]
fn selecting_a_row_opens_its_list_in_the_tree() {
    let (win, _) = table_of_entities();
    win.invoke_toggle(ENTITIES_ROW);
    assert_eq!(labels(&win).len(), 3);
    win.invoke_table_select(0);
    assert_eq!(labels(&win).len(), 5);
    assert_eq!(win.get_selected_node(), 3);
}

#[test]
fn a_link_cell_hands_its_name_to_the_opener() {
    let (win, calls) = table_of_entities();
    win.invoke_table_cell_action(1, 0, "open".into());
    win.invoke_table_cell_action(0, 0, "search".into());
    assert_eq!(
        *calls.borrow(),
        [
            (LinkKind::Model, "beta".to_owned(), LinkAction::Open),
            (LinkKind::Model, "alpha_tree".to_owned(), LinkAction::Search)
        ]
    );
    win.invoke_table_cell_action(0, 2, "open".into());
    assert_eq!(win.get_status(), "This value does not name a file.");
    win.invoke_table_cell_action(0, 9, "open".into());
    win.invoke_table_cell_action(5, 0, "open".into());
    win.invoke_table_cell_action(0, 0, "bogus".into());
    assert_eq!(calls.borrow().len(), 2);
}

#[test]
fn a_large_table_makes_only_the_rows_asked_for() {
    let ui = main_window();
    let (services, count) = counting();
    let items: String = (0..5_000)
        .map(|i| {
            format!(
                "<Item type=\"CEntityDef\"><archetypeName>hash_{i:08X}</archetypeName><lodDist value=\"{i}\" /></Item>"
            )
        })
        .collect();
    let win = opened_with(&ui, "x/big.ymap", &format!("<CMapData><entities>{items}</entities></CMapData>"), services);
    win.invoke_select(1);
    win.invoke_open_table();
    assert_eq!(win.get_table_rows().row_count(), 5_000);
    win.invoke_table_sort(1);
    win.invoke_table_sort(1);
    let before = count.get();
    let first = win.get_table_rows().row_data(0).expect("a row");
    assert_eq!(first.number, 5_000);
    assert!(count.get() - before <= 2, "{} lookups for one row", count.get() - before);
    win.invoke_table_filter_edited("hash_00001387".into());
    assert_eq!(numbers(&win), [5_000]);
}
