use std::cell::Cell;
use std::rc::Rc;

use slint::Model;

use super::*;
use crate::util::test_support::*;

fn window() -> HistoryWindow {
    WINDOW.with(|w| w.borrow().as_ref().map(ComponentHandle::clone_strong)).expect("the history window is open")
}

fn record(scratch: &Scratch) {
    let mods = game_path(scratch).join("mods");
    let journal = openrage_app::journal::Journal::new(&mods);
    openrage_app::journal::Journal::new(&mods)
        .grouped(Some("Pack"))
        .record_created("sub/new.rpf", "Created new.rpf")
        .unwrap();
    journal.write_file(true, "notes.txt", b"hi", "Wrote notes.txt").unwrap();
}

#[test]
fn ages_are_told_in_minutes_hours_and_days() {
    assert_eq!(ago(0), "just now");
    assert_eq!(ago(59), "just now");
    assert_eq!(ago(60), "1 min ago");
    assert_eq!(ago(90), "1 min ago");
    assert_eq!(ago(3599), "59 min ago");
    assert_eq!(ago(3600), "1 h ago");
    assert_eq!(ago(86_399), "23 h ago");
    assert_eq!(ago(86_400), "1 days ago");
    assert_eq!(ago(10 * 86_400 + 5), "10 days ago");
}

#[test]
fn refreshing_without_a_window_opens_none() {
    install_app(None);
    let ui = headless();
    refresh(&ui);
    set_theme(2);
    set_accent();
    assert!(WINDOW.with(|w| w.borrow().is_none()));
}

#[test]
fn the_window_lists_the_changes_with_age_place_and_group() {
    let s = game_folder();
    record(&s);
    install_app(Some(&game_path(&s)));
    let ui = headless();
    ui.set_theme_mode(2);
    open(&ui);
    let win = window();
    assert_eq!(win.get_theme_mode(), 2);
    assert_eq!(win.get_overlay_folder(), "mods");
    let rows = win.get_rows();
    assert_eq!(rows.row_count(), 2);
    let newest = rows.row_data(0).unwrap();
    assert_eq!(
        (newest.when.as_str(), newest.description.as_str(), newest.place.as_str(), newest.group.as_str()),
        ("just now", "Wrote notes.txt", "game folder: notes.txt", "")
    );
    let oldest = rows.row_data(1).unwrap();
    assert_eq!((oldest.place.as_str(), oldest.group.as_str()), ("mods/sub/new.rpf", "Pack"));
}

#[test]
fn refreshing_follows_the_main_window() {
    let s = game_folder();
    install_app(Some(&game_path(&s)));
    let ui = headless();
    open(&ui);
    assert_eq!(window().get_rows().row_count(), 0);
    ui.set_edit_mode(true);
    ui.set_busy(true);
    ui.set_status("Working".into());
    record(&s);
    refresh(&ui);
    let win = window();
    assert!(win.get_edit_mode() && win.get_busy());
    assert_eq!(win.get_status(), "Working");
    assert_eq!(win.get_rows().row_count(), 2);
    assert!(!win.get_write_in_game());
    assert_eq!(win.get_originals(), 0);
}

#[test]
fn a_selection_beyond_the_rows_is_cleared() {
    let s = game_folder();
    record(&s);
    install_app(Some(&game_path(&s)));
    let ui = headless();
    open(&ui);
    window().set_selected(1);
    refresh(&ui);
    assert_eq!(window().get_selected(), 1);
    window().set_selected(5);
    refresh(&ui);
    assert_eq!(window().get_selected(), -1);
}

#[test]
fn kept_originals_are_counted() {
    let s = game_folder();
    s.write("game/mods/.openrage/originals/a.dat", b"o");
    s.write("game/mods/.openrage/originals/sub/b.dat", b"o");
    install_app(Some(&game_path(&s)));
    let ui = headless();
    open(&ui);
    assert_eq!(window().get_originals(), 2);
}

#[test]
fn opening_twice_reuses_the_window() {
    install_app(None);
    let ui = headless();
    open(&ui);
    window().set_status("kept".into());
    open(&ui);
    assert_eq!(window().get_status(), "");
    ui.set_status("again".into());
    refresh(&ui);
    assert_eq!(window().get_status(), "again");
}

#[test]
fn the_theme_and_accent_changes_reach_the_open_window() {
    install_app(None);
    let ui = headless();
    open(&ui);
    set_theme(1);
    assert_eq!(window().get_theme_mode(), 1);
    set_theme(2);
    assert_eq!(window().get_theme_mode(), 2);
}

#[test]
fn the_buttons_of_the_window_act_on_the_main_window() {
    install_app(None);
    let ui = headless();
    let undone = Rc::new(Cell::new(0));
    let uninstalled = Rc::new(Cell::new(0));
    {
        let undone = Rc::clone(&undone);
        ui.on_undo(move || undone.set(undone.get() + 1));
        let uninstalled = Rc::clone(&uninstalled);
        ui.on_uninstall_group(move || uninstalled.set(uninstalled.get() + 1));
    }
    open(&ui);
    let win = window();
    win.invoke_undo();
    assert_eq!(undone.get(), 1);
    win.invoke_uninstall("Pack".into());
    assert_eq!((ui.get_history_group(), uninstalled.get()), ("Pack".into(), 1));
    win.invoke_set_edit_mode(true);
    assert!(ui.get_edit_mode());
    win.invoke_set_edit_mode(false);
    assert!(!ui.get_edit_mode());
}

#[test]
fn showing_the_history_in_the_main_window_opens_the_history_page() {
    let s = game_folder();
    record(&s);
    install_app(Some(&game_path(&s)));
    let ui = headless();
    open(&ui);
    window().invoke_show_in_main();
    assert_eq!(ui.get_address(), "!history");
    assert_eq!(ui.get_files().row_count(), 2);
}

/// Writes a journal entry that cannot be read back.
fn damage(scratch: &Scratch, id: u32) {
    scratch.write(&format!("game/mods/.openrage/journal/{id:06}.txt"), b"broken");
}

#[test]
fn discarding_is_offered_only_for_a_newest_entry_that_cannot_be_undone() {
    let s = game_folder();
    record(&s);
    install_app(Some(&game_path(&s)));
    let ui = headless();
    open(&ui);
    assert!(!window().get_can_discard_entry() && !ui.get_can_discard_entry());

    damage(&s, 3);
    refresh(&ui);
    assert!(window().get_can_discard_entry() && ui.get_can_discard_entry());
    assert!(window().get_rows().row_data(0).unwrap().description.starts_with("Damaged entry 000003"));

    // A newer change covers the damaged one.
    let journal = openrage_app::journal::Journal::new(&game_path(&s).join("mods"));
    journal.write_file(true, "more.txt", b"x", "Wrote more.txt").unwrap();
    refresh(&ui);
    assert!(!window().get_can_discard_entry() && !ui.get_can_discard_entry());
}

#[test]
fn discarding_removes_the_damaged_entry_and_says_so() {
    let s = game_folder();
    record(&s);
    damage(&s, 3);
    install_app(Some(&game_path(&s)));
    let ui = headless();
    {
        let weak = ui.as_weak();
        ui.on_discard_entry(move || discard_entry(&weak.unwrap()));
    }
    open(&ui);
    window().invoke_discard_entry();
    assert_eq!(window().get_rows().row_count(), 2);
    assert!(window().get_status().starts_with("Discarded: Damaged entry 000003"), "{}", window().get_status());
    assert!(!window().get_can_discard_entry());

    // Asked again, the healthy entry stays.
    discard_entry(&ui);
    assert!(ui.get_status().starts_with("Could not discard the entry: "), "{}", ui.get_status());
    assert_eq!(window().get_rows().row_count(), 2);
}

#[test]
fn nothing_is_discarded_while_a_task_writes() {
    let s = game_folder();
    damage(&s, 1);
    install_app(Some(&game_path(&s)));
    let ui = headless();
    crate::with_app(|a| a.busy = true);
    discard_entry(&ui);
    assert_eq!(ui.get_status(), crate::mods_ui::WAIT_FOR_TASK);
    assert_eq!(crate::journal_entries().unwrap().len(), 1);
}

#[test]
fn the_window_says_when_the_journal_cannot_be_read_and_when_a_task_ends() {
    let s = game_folder();
    let folder = game_path(&s).join("mods/.openrage");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("journal"), b"x").unwrap();
    install_app(Some(&game_path(&s)));
    let ui = headless();
    open(&ui);
    let win = window();
    assert!(win.get_status().starts_with("The history cannot be read: "), "{}", win.get_status());
    crate::set_busy(&ui, true, "Exporting…".into());
    assert!(win.get_busy());
    crate::set_busy(&ui, false, "Exported".into());
    assert!(!win.get_busy());
    assert_eq!(win.get_status(), "Exported");
}
