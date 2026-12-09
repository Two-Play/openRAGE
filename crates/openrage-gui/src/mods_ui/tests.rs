use slint::Model;

use super::*;
use crate::util::test_support::*;

fn journal(scratch: &Scratch) -> openrage_app::journal::Journal {
    openrage_app::journal::Journal::new(&game_path(scratch).join("mods"))
}

#[test]
fn without_a_game_there_is_no_journal() {
    install_app(None);
    assert!(journal_entries().is_empty());
}

#[test]
fn the_journal_lists_the_newest_change_first() {
    let s = game_folder();
    install_app(Some(&game_path(&s)));
    assert!(journal_entries().is_empty());
    journal(&s).record_created("a.rpf", "Created a.rpf").unwrap();
    journal(&s).record_created("b.rpf", "Created b.rpf").unwrap();
    let names: Vec<_> = journal_entries().into_iter().map(|e| e.description).collect();
    assert_eq!(names, ["Created b.rpf", "Created a.rpf"]);
}

#[test]
fn the_history_page_lists_every_change_with_where_it_went() {
    let s = game_folder();
    install_app(Some(&game_path(&s)));
    journal(&s).grouped(Some("Pack")).record_created("sub/new.rpf", "Created new.rpf").unwrap();
    journal(&s).write_file(true, "notes.txt", b"hi", "Wrote notes.txt").unwrap();
    journal(&s).write_file(false, "data/x.txt", b"hi", "Wrote x.txt").unwrap();
    let ui = headless();
    show_history(&ui, true);
    let view = with_app(|a| {
        a.listing
            .as_ref()
            .unwrap()
            .items
            .iter()
            .map(|i| (i.name.clone(), i.kind, i.info.clone(), i.vpath.clone().unwrap(), i.detail.clone().unwrap()))
            .collect::<Vec<_>>()
    });
    let want = |n: &str, k, g: &str, v: &str, d: &str| (n.to_owned(), k, g.to_owned(), v.to_owned(), d.to_owned());
    assert_eq!(
        view,
        [
            want("Wrote x.txt", ItemKind::File, "", "data/x.txt", "mods/data/x.txt"),
            want("Wrote notes.txt", ItemKind::File, "", "notes.txt", "game folder: notes.txt"),
            want("Created new.rpf", ItemKind::Archive, "Pack", "sub/new.rpf", "mods/sub/new.rpf"),
        ]
    );
}

#[test]
fn the_history_page_counts_its_entries_and_shows_them_in_the_list() {
    let s = game_folder();
    install_app(Some(&game_path(&s)));
    journal(&s).record_created("a.rpf", "Created a.rpf").unwrap();
    let ui = headless();
    ui.set_filter("x".into());
    show_history(&ui, true);
    assert_eq!(ui.get_search_summary(), "1 recorded changes");
    assert_eq!((ui.get_address(), ui.get_filter()), ("!history".into(), "".into()));
    assert!(ui.get_search_mode() && !ui.get_show_language() && ui.get_history_mode());
    assert_eq!(ui.get_files().row_count(), 1);
    assert_eq!(ui.get_files().row_data(0).unwrap().kind, "mods/a.rpf");
}

#[test]
fn the_history_page_is_recorded_only_when_asked() {
    let s = game_folder();
    install_app(Some(&game_path(&s)));
    let ui = headless();
    show_history(&ui, false);
    assert!(!with_app(|a| a.history.can_back()));
    show_history_in_list(&ui);
    show_history(&ui, true);
    assert!(with_app(|a| a.listing.as_ref().map(|l| l.vpath.clone())).as_deref() == Some("!history"));
}

#[test]
fn installing_without_a_package_does_nothing() {
    let s = game_folder();
    install_app(Some(&game_path(&s)));
    let ui = headless();
    install_package(&ui);
    assert!(!ui.get_oiv_running());
}

#[test]
fn uninstalling_needs_a_selected_group() {
    let s = game_folder();
    install_app(Some(&game_path(&s)));
    let ui = headless();
    uninstall_selected_group(&ui);
    assert!(!ui.get_busy());
    assert_eq!(ui.get_status(), "");
}

#[test]
fn opening_a_package_without_a_game_does_nothing() {
    install_app(None);
    let ui = headless();
    open_package(&ui, PathBuf::from("pack.oiv"));
    assert_eq!(ui.get_status(), "");
}

/// Shows the package preview with `description` and returns (visible height, full text height) of it.
fn description_heights(description: &str) -> (f32, f32) {
    use i_slint_backend_testing::ElementHandle;
    let ui = headless();
    ui.window().set_size(slint::LogicalSize::new(1200.0, 900.0));
    ui.set_oiv_title("Pack 1.0".into());
    ui.set_oiv_description(description.into());
    ui.set_oiv_changes("add      x64/a.rpf".into());
    ui.set_oiv_visible(true);
    ui.show().expect("the testing backend shows the window");
    let one = |id: &str| {
        ElementHandle::find_by_element_id(&ui, id).next().unwrap_or_else(|| panic!("no element {id}")).size().height
    };
    let heights = (one("AppWindow::oiv-description-view"), one("AppWindow::oiv-description-text"));
    ui.hide().expect("hide");
    heights
}

#[test]
fn a_long_package_description_scrolls_instead_of_being_cut_off() {
    let lines = (1..=40).map(|i| format!("Line {i} of the readme.")).collect::<Vec<_>>().join("\n");
    let paragraph = "A single very long paragraph without any line breaks in it. ".repeat(60);
    for long in [lines, paragraph] {
        let (visible, full) = description_heights(&long);
        assert!(visible > 40.0, "the description keeps a few lines visible ({visible})");
        assert!(full > visible * 2.0, "the whole text is laid out to scroll through ({full} vs {visible})");
    }
}

#[test]
fn a_short_package_description_takes_only_its_own_height() {
    let (visible, full) = description_heights("Replaces the police car.");
    assert_eq!(visible, full);
    assert!(visible < 40.0, "one line, no empty area ({visible})");
}
