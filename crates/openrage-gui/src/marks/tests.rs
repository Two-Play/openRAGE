use slint::Model;

use super::*;
use crate::util::test_support::*;

fn disk() -> Location {
    Location::Disk(PathBuf::new())
}

/// A folder with `a.ytd`, `b.ymap`, `c.txt`, `d` (a folder) and `e.rpf`, all visible in that order.
fn folder() {
    install_app(None);
    let items = vec![
        item("a.ytd", ItemKind::Resource),
        item("b.ymap", ItemKind::Resource),
        item("c.txt", ItemKind::File),
        item("d", ItemKind::Dir),
        item("e.rpf", ItemKind::Archive),
    ];
    show_items("x.rpf", disk(), items);
}

fn marked() -> Vec<usize> {
    with_app(|a| a.marks.items(a.listing.as_ref().expect("listing")))
}

fn toggle(row: usize) {
    with_app(|a| a.marks.toggle(a.listing.as_ref().expect("listing"), &a.visible, row, a.selected));
}

fn range(row: usize, primary_row: Option<usize>) {
    with_app(|a| a.marks.range(a.listing.as_ref().expect("listing"), &a.visible, row, primary_row));
}

#[test]
fn a_ctrl_click_adds_a_row_and_a_second_one_takes_it_out_again() {
    folder();
    toggle(1);
    toggle(3);
    assert_eq!(marked(), [1, 3]);
    toggle(1);
    assert_eq!(marked(), [3]);
    toggle(3);
    assert!(marked().is_empty());
}

#[test]
fn the_first_ctrl_click_takes_the_selected_row_along() {
    folder();
    with_app(|a| a.selected = Some(0));
    toggle(2);
    assert_eq!(marked(), [0, 2]);
    assert_eq!(with_app(|a| picked(a)), [0, 2]);
}

#[test]
fn a_ctrl_click_on_the_selected_row_alone_marks_just_it() {
    folder();
    with_app(|a| a.selected = Some(2));
    toggle(2);
    assert_eq!(marked(), [2]);
}

#[test]
fn a_shift_click_takes_everything_from_the_last_clicked_row() {
    folder();
    toggle(3);
    range(1, None);
    assert_eq!(marked(), [1, 2, 3]);
    // The start stays where it was: another Shift+click moves the other end.
    range(4, None);
    assert_eq!(marked(), [3, 4]);
}

#[test]
fn a_shift_click_starts_at_the_selected_row_or_at_itself() {
    folder();
    range(3, Some(1));
    assert_eq!(marked(), [1, 2, 3]);
    with_app(|a| a.marks.clear());
    range(2, None);
    assert_eq!(marked(), [2]);
}

#[test]
fn marks_follow_the_visible_order_not_the_item_order() {
    folder();
    with_app(|a| a.visible = vec![4, 2, 0]);
    range(1, Some(0));
    assert_eq!(marked(), [2, 4]);
    with_app(|a| {
        let visible = a.visible.clone();
        a.marks.all(a.listing.as_ref().expect("listing"), &visible);
    });
    assert_eq!(marked(), [0, 2, 4]);
}

#[test]
fn clicks_outside_the_list_change_nothing() {
    folder();
    toggle(9);
    range(9, None);
    assert!(marked().is_empty());
}

#[test]
fn marks_do_not_carry_over_to_another_listing() {
    folder();
    toggle(1);
    toggle(2);
    show_items("other.rpf", disk(), vec![item("z.txt", ItemKind::File); 5]);
    assert!(marked().is_empty());
    assert!(with_app(|a| picked(a)).is_empty());
    // … and marking there starts afresh.
    toggle(0);
    assert_eq!(marked(), [0]);
}

#[test]
fn without_marks_the_selected_item_is_what_actions_take() {
    folder();
    assert!(with_app(|a| picked(a)).is_empty());
    with_app(|a| a.selected = Some(3));
    assert_eq!(with_app(|a| picked(a)), [3]);
    install_app(None);
    assert!(with_app(|a| picked(a)).is_empty());
}

#[test]
fn export_to_offers_what_fits_the_item() {
    let l = listing("x.rpf", disk(), Vec::new());
    crate::navigate::set_game_label("GTA V");
    let offered = |name: &str, kind| offers(&l, &item(name, kind));
    assert_eq!(offered("a.ytd", ItemKind::Resource), [Format::Png, Format::Dds, Format::OpenFormats]);
    assert_eq!(offered("b.ymap", ItemKind::Resource), [Format::Xml]);
    assert_eq!(offered("c.txt", ItemKind::File), []);
    assert_eq!(offered("d", ItemKind::Dir), Format::ALL, "a folder may hold anything");
    assert_eq!(offered("e.rpf", ItemKind::Archive), Format::ALL);
    let removed = Item { mark: Some(Mark::Removed), ..item("a.ytd", ItemKind::Resource) };
    assert_eq!(offers(&l, &removed), []);
    let history = listing("?history", Location::History, Vec::new());
    assert_eq!(offers(&history, &item("d", ItemKind::Dir)), []);
}

#[test]
fn a_folder_offers_the_formats_of_its_game() {
    let l = listing("x.rpf", disk(), Vec::new());
    for (game, format, there) in [
        ("GTA IV", Format::OpenFormats, true),
        ("GTA IV", Format::Swf, false),
        ("GTA IV", Format::Text, true),
        ("RDR2", Format::OpenFormats, false),
        ("RDR2", Format::Obj, true),
        ("GTA VI", Format::OpenFormats, false),
        ("GTA VI", Format::Text, true),
        ("GTA VI", Format::Swf, true),
    ] {
        crate::navigate::set_game_label(game);
        assert_eq!(offers(&l, &item("d", ItemKind::Dir)).contains(&format), there, "{game}: {format:?}");
    }
    crate::navigate::set_game_label("GTA V");
}

/// The folder shown in a window, with the row models built: folders and archives first (`d`, `e.rpf`),
/// then `a.ytd`, `b.ymap`, `c.txt`.
fn window() -> AppWindow {
    let ui = headless();
    folder();
    refresh_files(&ui, None);
    ui
}

fn marked_rows(ui: &AppWindow) -> Vec<String> {
    ui.get_files().iter().filter(|r| r.marked).map(|r| r.name.to_string()).collect()
}

fn marked_exports(ui: &AppWindow) -> Vec<String> {
    ui.get_marked_exports().iter().map(|e| e.to_string()).collect()
}

#[test]
fn folders_offer_the_export_menu_and_files_their_own_exports() {
    let ui = window();
    let inside: Vec<usize> = ui.get_files().iter().map(|r| r.inside_exports.row_count()).collect();
    // (Everything at once is an entry too.)
    let all = Format::ALL.len() + 1;
    assert_eq!(inside, [all, all, 0, 0, 0]);
    let exports: Vec<Vec<String>> =
        ui.get_files().iter().map(|r| r.exports.iter().map(|e| e.to_string()).collect()).collect();
    assert_eq!(exports[2], ["export:png", "export:dds", "export:openformats"]);
    assert_eq!(exports[3], ["export:xml"]);
    assert!(exports[4].is_empty());
}

#[test]
fn marking_rows_shows_them_and_says_how_many() {
    let ui = window();
    mark_row(&ui, 2, false);
    assert_eq!(ui.get_status(), "1 item selected");
    mark_row(&ui, 4, true);
    assert_eq!(marked_rows(&ui), ["a.ytd", "b.ymap", "c.txt"]);
    assert_eq!(ui.get_marked_count(), 3);
    assert_eq!(marked_exports(&ui), ["png", "dds", "openformats", "xml", "all"]);
    assert!(ui.get_can_extract());
    assert_eq!(ui.get_status(), "3 items selected");
    mark_row(&ui, 2, false);
    assert_eq!(marked_rows(&ui), ["b.ymap", "c.txt"]);
    assert_eq!(marked_exports(&ui), ["xml"]);
}

#[test]
fn ctrl_a_marks_every_row() {
    let ui = window();
    mark_all(&ui);
    assert_eq!(ui.get_marked_count(), 5);
    assert_eq!(marked_rows(&ui).len(), 5);
}

#[test]
fn marks_survive_sorting_and_filtering() {
    let ui = window();
    mark_row(&ui, 3, false);
    mark_row(&ui, 4, false);
    with_app(|a| a.sort_descending = true);
    refresh_files(&ui, None);
    assert_eq!(ui.get_marked_count(), 2);
    let mut names = marked_rows(&ui);
    names.sort();
    assert_eq!(names, ["b.ymap", "c.txt"]);
}

#[test]
fn dropping_the_marks_clears_the_rows_as_a_plain_click_does() {
    let ui = window();
    mark_all(&ui);
    drop_marks(&ui);
    assert_eq!(ui.get_marked_count(), 0);
    assert!(marked_rows(&ui).is_empty());
    assert!(marked().is_empty());
    // Dropping again changes nothing.
    drop_marks(&ui);
    assert_eq!(ui.get_marked_count(), 0);
}

#[test]
fn a_context_menu_action_on_one_row_drops_the_marks() {
    let ui = window();
    mark_all(&ui);
    ui.set_file_selected(2);
    crate::callbacks::row_action(&ui, 2, "show-in-folder");
    assert_eq!(ui.get_marked_count(), 0);
    assert!(marked().is_empty());
}
