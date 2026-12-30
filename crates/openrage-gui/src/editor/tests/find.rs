use i_slint_backend_testing::ElementHandle;
use slint::ComponentHandle;

use crate::editor::find::{matches, moved, replace_all, step};
use crate::editor::*;
use crate::test_env::main_window;
use crate::{AppWindow, EditorWindow};

fn open_text(ui: &AppWindow, vpath: &str, text: &str) -> EditorWindow {
    open(ui, Document::from_bytes(vpath.into(), text.as_bytes()).expect("text"));
    newest().expect("an editor window")
}

/// Presses the button of this name.
fn press(win: &EditorWindow, label: &str) {
    let button = ElementHandle::find_by_accessible_label(win, label).next().unwrap_or_else(|| panic!("no {label}"));
    button.invoke_accessible_default_action();
}

/// Types `query` into the find field.
fn look_for(win: &EditorWindow, query: &str) {
    win.set_find_text(query.into());
    win.invoke_find_edited();
}

/// Types into the text of the window: it is `text` afterwards.
fn type_text(win: &EditorWindow, text: &str) {
    win.set_text(text.into());
    win.invoke_text_edited(text.into());
}

/// Presses Ctrl+Z in the window.
fn ctrl_z(win: &EditorWindow) {
    use slint::platform::{Key, WindowEvent};
    for e in [
        WindowEvent::KeyPressed { text: Key::Control.into() },
        WindowEvent::KeyPressed { text: "z".into() },
        WindowEvent::KeyReleased { text: "z".into() },
        WindowEvent::KeyReleased { text: Key::Control.into() },
    ] {
        win.window().dispatch_event(e);
    }
}

/// An editor in edit mode with its replace bar shown, looking for `query` to replace it with `with`.
fn replacing(ui: &AppWindow, text: &str, query: &str, with: &str) -> EditorWindow {
    ui.set_edit_mode(true);
    let win = open_text(ui, "a.txt", text);
    win.invoke_open_find(true);
    look_for(&win, query);
    win.set_replace_text(with.into());
    win
}

#[test]
fn matches_are_found_in_order_and_do_not_overlap() {
    assert_eq!(matches("abcabc", "bc", true), [1..3, 4..6]);
    assert_eq!(matches("aaaa", "aa", true), [0..2, 2..4]);
    assert_eq!(matches("abc", "x", true), []);
    assert_eq!(matches("abc", "", true), []);
    assert_eq!(matches("", "a", true), []);
}

#[test]
fn letter_case_matters_only_when_asked_for() {
    let exact = matches("Value value VALUE", "value", true);
    assert_eq!((exact.len(), exact.first()), (1, Some(&(6..11))));
    assert_eq!(matches("Value value VALUE", "value", false), [0..5, 6..11, 12..17]);
    // The ranges are of the text's own letters, whatever their length in bytes.
    assert_eq!(matches("xÄy ä", "ä", false), [1..3, 5..7]);
    assert_eq!(matches("größe GRÖSSE", "Ö", false), [2..4, 10..12]);
}

#[test]
fn stepping_goes_round_at_both_ends() {
    let found = matches("a.a.a", "a", true);
    assert_eq!(found, [0..1, 2..3, 4..5]);
    assert_eq!(step(&found, 0, true), Some(0));
    assert_eq!(step(&found, 1, true), Some(1));
    assert_eq!(step(&found, 5, true), Some(0));
    assert_eq!(step(&found, 4, false), Some(1));
    assert_eq!(step(&found, 0, false), Some(2));
    assert_eq!(step(&[], 0, true), None);
}

#[test]
fn a_place_in_the_text_moves_with_what_is_typed_before_it() {
    // Typed behind it: it stays.
    assert_eq!(moved("one two", "one two!", 4), 4);
    assert_eq!(moved("one two", "one twoo", 4), 4);
    // Typed or cut before it: it moves along.
    assert_eq!(moved("one two", "a one two", 4), 6);
    assert_eq!(moved("one two", "ne two", 4), 3);
    assert_eq!(moved("ä two", "öö two", 3), 5);
    // Typed right at it: that is before it.
    assert_eq!(moved("one two", "one a two", 4), 6);
    // A change that goes over it: where that starts.
    assert_eq!(moved("one two", "oXo", 4), 1);
    assert_eq!(moved("one two", "", 4), 0);
    assert_eq!(moved("", "one", 0), 3);
}

#[test]
fn replacing_all_counts_what_it_changed() {
    assert_eq!(replace_all("one two one", "one", "1", true), ("1 two 1".into(), 2));
    assert_eq!(replace_all("One two one", "one", "", false), (" two ".into(), 2));
    // What is put in is not looked through again.
    assert_eq!(replace_all("aa", "a", "aa", true), ("aaaa".into(), 2));
    assert_eq!(replace_all("abc", "x", "y", true), ("abc".into(), 0));
}

#[test]
fn typing_in_the_find_field_names_the_first_match_and_enter_goes_on() {
    let ui = main_window();
    let win = open_text(&ui, "a.txt", "one two\none three\nONE");
    look_for(&win, "one");
    assert_eq!((win.get_find_status().as_str(), win.get_find_failed()), ("1 of 3", false));
    win.invoke_find_step(true);
    assert_eq!(win.get_find_status(), "2 of 3");
    win.invoke_find_step(true);
    assert_eq!(win.get_find_status(), "3 of 3");
    win.invoke_find_step(true);
    assert_eq!(win.get_find_status(), "1 of 3");
    win.invoke_find_step(false);
    assert_eq!(win.get_find_status(), "3 of 3");
}

#[test]
fn matching_the_case_narrows_the_matches() {
    let ui = main_window();
    let win = open_text(&ui, "a.txt", "one ONE one");
    look_for(&win, "ONE");
    assert_eq!(win.get_find_status(), "1 of 3");
    win.set_find_match_case(true);
    win.invoke_find_edited();
    assert_eq!(win.get_find_status(), "1 of 1");
}

#[test]
fn a_text_that_is_not_there_is_reported_and_an_empty_field_says_nothing() {
    let ui = main_window();
    let win = open_text(&ui, "a.txt", "one two");
    look_for(&win, "three");
    assert_eq!((win.get_find_status().as_str(), win.get_find_failed()), ("No results", true));
    look_for(&win, "");
    assert_eq!((win.get_find_status().as_str(), win.get_find_failed()), ("", false));
}

#[test]
fn replace_changes_the_selected_match_and_moves_to_the_next() {
    let ui = main_window();
    ui.set_edit_mode(true);
    let win = open_text(&ui, "a.txt", "one two one");
    look_for(&win, "one");
    win.set_replace_text("1".into());
    win.invoke_find_step(true);
    assert_eq!(win.get_find_status(), "2 of 2");
    win.invoke_replace_one();
    assert_eq!(win.get_text(), "one two 1");
    assert!(win.get_modified());
    assert_eq!(win.get_find_status(), "1 of 1");
    win.invoke_replace_one();
    assert_eq!(win.get_text(), "1 two 1");
    assert_eq!((win.get_find_status().as_str(), win.get_find_failed()), ("No results", true));
}

#[test]
fn replace_all_changes_every_match_and_says_how_many() {
    let ui = main_window();
    ui.set_edit_mode(true);
    let win = open_text(&ui, "a.txt", "one two One");
    look_for(&win, "one");
    win.set_replace_text("three".into());
    win.invoke_replace_all();
    assert_eq!(win.get_text(), "three two three");
    assert!(win.get_modified());
    assert_eq!((win.get_find_status().as_str(), win.get_find_failed()), ("2 replaced", false));
}

#[test]
fn replace_all_without_a_match_leaves_the_text_untouched() {
    let ui = main_window();
    ui.set_edit_mode(true);
    let win = open_text(&ui, "a.txt", "one two");
    look_for(&win, "three");
    win.invoke_replace_all();
    assert_eq!(win.get_text(), "one two");
    assert!(!win.get_modified());
    assert!(win.get_find_failed());
}

#[test]
fn the_shortcuts_show_the_bar_and_replacing_is_only_offered_for_a_text_that_can_change() {
    let ui = main_window();
    let win = open_text(&ui, "a.txt", "one");
    assert!(!win.get_find_shown());
    win.invoke_open_find(true);
    assert!(win.get_find_shown());
    assert!(!win.get_replace_shown(), "read-only: nothing to replace");
    set_editable(true);
    win.invoke_open_find(true);
    assert!(win.get_replace_shown());
    win.invoke_open_find(false);
    assert!(win.get_find_shown());
    assert!(!win.get_replace_shown());
}

#[test]
fn the_find_button_of_the_window_names_the_shortcut_and_shows_and_hides_the_bar() {
    let ui = main_window();
    let win = open_text(&ui, "a.txt", "one");
    press(&win, "Find (Ctrl+F)");
    assert!(win.get_find_shown() && !win.get_replace_shown());
    press(&win, "Find (Ctrl+F)");
    assert!(!win.get_find_shown());
}

#[test]
fn the_replace_button_of_the_bar_names_the_shortcut_and_shows_and_hides_the_field() {
    let ui = main_window();
    let win = open_text(&ui, "a.txt", "one");
    win.invoke_open_find(false);
    press(&win, "Replace (Ctrl+H)");
    assert!(!win.get_replace_shown(), "read-only: nothing to replace");
    set_editable(true);
    press(&win, "Replace (Ctrl+H)");
    assert!(win.get_find_shown() && win.get_replace_shown());
    press(&win, "Replace (Ctrl+H)");
    assert!(win.get_find_shown() && !win.get_replace_shown());
}

#[test]
fn the_bar_keeps_its_distance_from_the_edit_mode_strip() {
    let ui = main_window();
    let win = open_text(&ui, "a.txt", "one");
    set_editable(true);
    win.window().set_size(slint::LogicalSize::new(980.0, 760.0));
    win.invoke_open_find(true);
    slint::platform::update_timers_and_animations();
    let part = |id: &str| ElementHandle::find_by_element_id(&win, id).next().unwrap_or_else(|| panic!("no {id}"));
    let (strip, field) = (part("EditorWindow::tour-lock"), part("EditorWindow::find-field"));
    let gap = field.absolute_position().y - (strip.absolute_position().y + strip.size().height);
    assert!(gap >= 12.0, "the find field is {gap} below the strip");
}

#[test]
fn the_buttons_for_the_next_and_the_previous_match_have_names_of_their_own() {
    let ui = main_window();
    let win = open_text(&ui, "a.txt", "one two one");
    win.invoke_open_find(false);
    look_for(&win, "one");
    press(&win, "Next match");
    assert_eq!(win.get_find_status(), "2 of 2");
    press(&win, "Previous match");
    assert_eq!(win.get_find_status(), "1 of 2");
    // The guided tour goes on with "Next".
    assert!(ElementHandle::find_by_accessible_label(&win, "Next").next().is_none());
}

#[test]
fn the_bar_speaks_the_language_of_the_app() {
    let ui = main_window();
    let win = replacing(&ui, "one two one", "one", "1");
    slint::select_bundled_translation("de").expect("German is bundled");
    assert_eq!(win.get_find_status(), "1 von 2");
    type_text(&win, "o-ne two one");
    assert_eq!(win.get_find_status(), "1 Ergebnisse");
    win.invoke_replace_all();
    assert_eq!(win.get_find_status(), "1 ersetzt");
    look_for(&win, "three");
    assert_eq!(win.get_find_status(), "Keine Ergebnisse");
    for label in ["Vorheriger Treffer", "Nächster Treffer", "Rückgängig (Strg+Z)"] {
        assert!(ElementHandle::find_by_accessible_label(&win, label).next().is_some(), "no {label}");
    }
    slint::select_bundled_translation("en").expect("English source language");
    assert_eq!(win.get_find_status(), "No results");
}

#[test]
fn replacing_counts_the_lines_again() {
    let ui = main_window();
    let win = replacing(&ui, "one two three", " ", "\n");
    win.invoke_replace_one();
    assert_eq!((win.get_text().as_str(), win.get_line_count()), ("one\ntwo three", 2));
    win.invoke_replace_all();
    assert_eq!((win.get_text().as_str(), win.get_line_count()), ("one\ntwo\nthree", 3));
    win.invoke_undo_replace();
    assert_eq!((win.get_text().as_str(), win.get_line_count()), ("one\ntwo three", 2));
}

#[test]
fn a_replace_is_taken_back_once_with_the_text_the_unsaved_mark_and_the_match_as_before() {
    let ui = main_window();
    let win = replacing(&ui, "one two one", "one", "1");
    assert!(!win.get_replace_undoable(), "nothing replaced yet");
    win.invoke_find_step(true);
    win.invoke_replace_one();
    assert_eq!((win.get_text().as_str(), win.get_find_status().as_str()), ("one two 1", "1 of 1"));
    assert!(win.get_modified() && win.get_replace_undoable());
    win.invoke_undo_replace();
    assert_eq!((win.get_text().as_str(), win.get_find_status().as_str()), ("one two one", "2 of 2"));
    assert!(!win.get_modified() && !win.get_replace_undoable());
    // One step: there is nothing more to take back.
    win.invoke_undo_replace();
    assert_eq!(win.get_text(), "one two one");
}

#[test]
fn replace_all_is_taken_back_as_one() {
    let ui = main_window();
    let win = replacing(&ui, "one two one", "one", "1");
    win.set_modified(true);
    win.invoke_find_step(true);
    win.invoke_replace_all();
    assert_eq!((win.get_text().as_str(), win.get_find_status().as_str()), ("1 two 1", "2 replaced"));
    win.invoke_undo_replace();
    assert_eq!((win.get_text().as_str(), win.get_find_status().as_str()), ("one two one", "2 of 2"));
    assert!(win.get_modified(), "it was unsaved before the replace");
}

#[test]
fn ctrl_z_takes_a_replace_back_until_the_text_is_typed_into() {
    let ui = main_window();
    let win = replacing(&ui, "one two one", "one", "1");
    win.invoke_replace_all();
    ctrl_z(&win);
    assert_eq!(win.get_text(), "one two one");
    assert!(!win.get_modified());
    win.invoke_replace_all();
    type_text(&win, "1 two 1!");
    assert!(!win.get_replace_undoable());
    // The key is the text field's own again, and so is what it takes back.
    ctrl_z(&win);
    win.invoke_undo_replace();
    assert_eq!(win.get_text(), "1 two 1!");
}

#[test]
fn the_undo_button_names_the_shortcut_and_is_lit_while_a_replace_can_be_taken_back() {
    let ui = main_window();
    let win = replacing(&ui, "one two one", "one", "1");
    let lit = || {
        let button = ElementHandle::find_by_accessible_label(&win, "Undo (Ctrl+Z)").next().expect("an undo button");
        button.accessible_enabled()
    };
    assert_eq!(lit(), Some(false));
    win.invoke_replace_one();
    assert_eq!(lit(), Some(true));
    // Not while the text cannot be changed.
    set_editable(false);
    assert!(win.get_replace_undoable());
    win.invoke_open_find(true);
    assert!(!win.get_replace_shown());
    ctrl_z(&win);
    assert_eq!(win.get_text(), "1 two one");
    set_editable(true);
    win.invoke_open_find(true);
    assert_eq!(lit(), Some(true));
    press(&win, "Undo (Ctrl+Z)");
    assert_eq!(win.get_text(), "one two one");
    assert_eq!(lit(), Some(false));
}

#[test]
fn a_replace_taken_back_after_saving_leaves_the_text_unsaved() {
    let ui = main_window();
    let win = replacing(&ui, "one two one", "one", "1");
    win.invoke_replace_all();
    // Saved: the file has the replaced text.
    win.set_modified(false);
    win.invoke_undo_replace();
    assert_eq!(win.get_text(), "one two one");
    assert!(win.get_modified());
}

#[test]
fn another_text_in_the_window_leaves_no_replace_to_take_back() {
    let ui = main_window();
    let win = replacing(&ui, "one two one", "one", "1");
    win.invoke_replace_all();
    // As reloading the file or choosing another view of it does.
    set_text(&win, "one");
    assert!(!win.get_replace_undoable());
    win.invoke_undo_replace();
    assert_eq!(win.get_text(), "one");
}

#[test]
fn a_replace_taken_back_shows_tabs_the_way_they_are_shown_now() {
    let ui = main_window();
    let win = replacing(&ui, "a\tb a", "a", "c");
    win.invoke_replace_all();
    assert_eq!(win.get_text(), "c\u{a0}b c");
    win.invoke_toggle_tabs();
    assert_eq!(win.get_text(), "c→b c");
    win.invoke_undo_replace();
    assert_eq!(win.get_text(), "a→b a");
}

#[test]
fn typing_into_the_text_counts_again_and_replace_stays_on_its_match() {
    let ui = main_window();
    let win = replacing(&ui, "one one one", "one", "1");
    win.invoke_find_step(true);
    assert_eq!(win.get_find_status(), "2 of 3");
    // Behind the match: one more to find.
    type_text(&win, "one one one one");
    assert_eq!(win.get_find_status(), "2 of 4");
    // Before it: it is the third now, and still the one to replace.
    type_text(&win, "one, one one one one");
    assert_eq!(win.get_find_status(), "3 of 5");
    win.invoke_replace_one();
    assert_eq!(win.get_text(), "one, one 1 one one");
    assert_eq!(win.get_find_status(), "3 of 4");
}

#[test]
fn a_match_that_was_typed_into_is_not_replaced_before_it_is_selected_again() {
    let ui = main_window();
    let win = replacing(&ui, "one two one", "one", "1");
    assert_eq!(win.get_find_status(), "1 of 2");
    type_text(&win, "o-ne two one");
    assert_eq!((win.get_find_status().as_str(), win.get_find_failed()), ("1 results", false));
    win.invoke_replace_one();
    assert_eq!((win.get_text().as_str(), win.get_find_status().as_str()), ("o-ne two one", "1 of 1"));
    win.invoke_replace_one();
    assert_eq!(win.get_text(), "o-ne two 1");
    type_text(&win, "o-ne two one");
    type_text(&win, "o-ne two");
    assert_eq!((win.get_find_status().as_str(), win.get_find_failed()), ("No results", true));
}

#[test]
fn typing_takes_the_count_of_what_was_replaced_away() {
    let ui = main_window();
    let win = replacing(&ui, "one two one", "one", "1 one");
    win.invoke_replace_all();
    assert_eq!(win.get_find_status(), "2 replaced");
    type_text(&win, "1 one two 1 one!");
    assert_eq!(win.get_find_status(), "2 results");
}

#[test]
fn after_replace_all_the_next_match_is_the_first_one() {
    let ui = main_window();
    let win = replacing(&ui, "aXa", "a", "aa");
    win.invoke_replace_all();
    assert_eq!((win.get_text().as_str(), win.get_find_status().as_str()), ("aaXaa", "2 replaced"));
    win.invoke_find_step(true);
    assert_eq!(win.get_find_status(), "1 of 4", "the match at the very start is not passed over");
    win.invoke_find_step(true);
    assert_eq!(win.get_find_status(), "2 of 4");
}

#[test]
fn another_text_in_the_window_is_counted_again_and_searched_from_its_top() {
    let ui = main_window();
    let win = replacing(&ui, "one two one", "one", "1");
    win.invoke_find_step(true);
    assert_eq!(win.get_find_status(), "2 of 2");
    // As reloading the file or choosing another view of it does.
    set_text(&win, "one two one one");
    assert_eq!(win.get_find_status(), "3 results");
    win.invoke_replace_one();
    assert_eq!((win.get_text().as_str(), win.get_find_status().as_str()), ("one two one one", "1 of 3"));
    set_text(&win, "nothing here");
    assert_eq!((win.get_find_status().as_str(), win.get_find_failed()), ("No results", true));
}

#[test]
fn after_tabs_are_shown_another_way_replace_selects_a_match_before_it_changes_one() {
    let ui = main_window();
    let win = replacing(&ui, "b\taa", "a", "X");
    win.invoke_toggle_tabs();
    win.invoke_find_step(true);
    assert_eq!(win.get_find_status(), "1 of 2");
    win.invoke_toggle_tabs();
    assert_eq!(win.get_find_status(), "2 results");
    win.invoke_replace_one();
    assert_eq!((win.get_text().as_str(), win.get_find_status().as_str()), ("b\u{a0}aa", "1 of 2"));
    win.invoke_replace_one();
    assert_eq!(win.get_text(), "b\u{a0}Xa");
}
