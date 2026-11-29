use std::cell::{Cell, RefCell};
use std::rc::Rc;

use i_slint_backend_testing::ElementHandle;
use slint::Model;

use super::*;
use crate::test_env::main_window;

fn press(ui: &AppWindow, label: &str) {
    let button = ElementHandle::find_by_accessible_label(ui, label)
        .next()
        .unwrap_or_else(|| panic!("no element labelled {label:?}"));
    button.invoke_accessible_default_action();
}

fn present(ui: &AppWindow, label: &str) -> bool {
    ElementHandle::find_by_accessible_label(ui, label).next().is_some()
}

fn shown(ui: &AppWindow) {
    ui.show().expect("the testing backend shows the window");
    slint::platform::update_timers_and_animations();
}

fn row_words(ui: &AppWindow, level: i32) -> Vec<String> {
    let rows = ui.get_legend_rows();
    (0..rows.row_count())
        .filter_map(|i| rows.row_data(i))
        .filter(|r| r.level == level)
        .map(|r| r.word.to_string())
        .collect()
}

#[test]
fn the_legend_dialog_opens_from_the_help_menu_with_all_sections_filled() {
    let ui = main_window();
    register_legend(&ui);
    assert!(!ui.get_legend_visible());
    ui.invoke_legend_open();
    assert!(ui.get_legend_visible());
    assert_eq!(row_words(&ui, 1), ["Marks", "Info column", "Icons and badges", "File types"]);
    let rows = ui.get_legend_rows();
    assert_eq!(rows.row_count(), lines("").len());
    let mod_row = (0..rows.row_count()).filter_map(|i| rows.row_data(i)).find(|r| r.word == "mod").expect("mod");
    assert_eq!(mod_row.mark, 2);
    assert_eq!(mod_row.meaning, mark_meaning(Mark::Replaced));
    assert!(row_words(&ui, 0).contains(&"Texture dictionary".to_owned()));
    assert!(row_words(&ui, 0).contains(&"Stacked lines".to_owned()));
}

#[test]
fn typing_in_the_legend_filter_narrows_the_lines_and_opening_again_resets_it() {
    let ui = main_window();
    register_legend(&ui);
    ui.invoke_legend_open();
    let all = ui.get_legend_rows().row_count();
    ui.invoke_legend_filter_edited("gxt2".into());
    assert!(ui.get_legend_rows().row_count() < all);
    assert_eq!(row_words(&ui, 1), ["File types"]);
    assert_eq!(row_words(&ui, 0), ["Text table"]);
    ui.set_legend_visible(false);
    ui.invoke_legend_open();
    assert_eq!(ui.get_legend_filter(), "");
    assert_eq!(ui.get_legend_rows().row_count(), all);
}

#[test]
fn the_legend_dialog_builds_with_its_rows_on_the_testing_backend() {
    let ui = main_window();
    register_legend(&ui);
    ui.invoke_legend_open();
    shown(&ui);
    assert!(present(&ui, "Filter the legend"));
}

#[test]
fn the_cross_of_the_search_field_folds_it_and_clears_the_text() {
    let ui = main_window();
    shown(&ui);
    ui.invoke_open_search();
    ui.set_search_text("adder".into());
    shown(&ui);
    assert!(ui.get_search_open());
    press(&ui, "Close the search");
    assert!(!ui.get_search_open());
    assert_eq!(ui.get_search_text(), "");
}

#[test]
fn the_search_can_be_opened_again_after_the_cross() {
    let ui = main_window();
    shown(&ui);
    ui.invoke_open_search();
    shown(&ui);
    press(&ui, "Close the search");
    shown(&ui);
    assert!(!present(&ui, "Close the search"));
    press(&ui, "Search names, hashes, text… (Ctrl+F)");
    assert!(ui.get_search_open());
    shown(&ui);
    assert!(present(&ui, "Close the search"));
}

#[test]
fn the_folded_search_button_shows_the_query_of_the_results_on_show() {
    let ui = main_window();
    shown(&ui);
    assert!(present(&ui, "Search names, hashes, text… (Ctrl+F)"));
    ui.set_search_shown("adder".into());
    shown(&ui);
    assert!(present(&ui, "Results for \"adder\" — click to search again (Ctrl+F)"));
}

#[test]
fn the_cross_of_the_filter_field_clears_the_filter_and_folds_it() {
    let ui = main_window();
    let edits = Rc::new(Cell::new(0));
    let seen = Rc::new(RefCell::new(Vec::new()));
    let (e, s) = (edits.clone(), seen.clone());
    ui.on_filter_edited(move |t| {
        e.set(e.get() + 1);
        s.borrow_mut().push(t.to_string());
    });
    shown(&ui);
    ui.invoke_open_filter();
    ui.set_filter("ydr".into());
    shown(&ui);
    assert!(ui.get_filter_open());
    press(&ui, "Clear the filter");
    assert!(!ui.get_filter_open());
    assert_eq!(ui.get_filter(), "");
    assert_eq!(*seen.borrow(), [""]);
    assert_eq!(edits.get(), 1);
}

#[test]
fn the_filter_cross_works_when_the_filter_stays_visible_because_it_has_text() {
    let ui = main_window();
    shown(&ui);
    ui.set_filter("ydr".into());
    shown(&ui);
    press(&ui, "Clear the filter");
    shown(&ui);
    assert_eq!(ui.get_filter(), "");
    assert!(!present(&ui, "Clear the filter"));
    assert!(present(&ui, "Filter this list (Ctrl+Shift+F)"));
}

#[test]
fn the_filter_opens_again_after_it_was_closed() {
    let ui = main_window();
    shown(&ui);
    ui.invoke_open_filter();
    assert!(ui.get_filter_open());
    ui.invoke_close_filter();
    assert!(!ui.get_filter_open());
    ui.invoke_open_filter();
    assert!(ui.get_filter_open());
}
