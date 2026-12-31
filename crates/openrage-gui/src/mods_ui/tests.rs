use slint::Model;

use super::*;
use crate::util::test_support::*;

fn journal(scratch: &Scratch) -> openrage_app::journal::Journal {
    openrage_app::journal::Journal::new(&game_path(scratch).join("mods"))
}

#[test]
fn without_a_game_there_is_no_journal() {
    install_app(None);
    assert!(journal_entries().unwrap().is_empty());
}

#[test]
fn the_journal_lists_the_newest_change_first() {
    let s = game_folder();
    install_app(Some(&game_path(&s)));
    assert!(journal_entries().unwrap().is_empty());
    journal(&s).record_created("a.rpf", "Created a.rpf").unwrap();
    journal(&s).record_created("b.rpf", "Created b.rpf").unwrap();
    let names: Vec<_> = journal_entries().unwrap().into_iter().map(|e| e.description).collect();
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
    assert_eq!(ui.get_status(), "");
    assert!(oiv_install_ui::window().is_none());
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

#[test]
fn the_changes_of_a_package_are_counted_by_its_group() {
    let s = game_folder();
    let game = game_path(&s);
    assert_eq!(recorded(&game, "Pack 1.0"), 0);
    journal(&s).grouped(Some("Pack 1.0")).record_created("a.rpf", "Created a.rpf").unwrap();
    journal(&s).grouped(Some("Pack 1.0")).record_created("b.rpf", "Created b.rpf").unwrap();
    journal(&s).grouped(Some("Other")).record_created("c.rpf", "Created c.rpf").unwrap();
    assert_eq!((recorded(&game, "Pack 1.0"), recorded(&game, "Other")), (2, 1));
}

/// A window with a package ready to install, as after it was opened.
fn package_shown(scratch: &Scratch) -> AppWindow {
    let info = openrage_app::oiv::PackageInfo { name: "Pack".into(), author: "Tester".into(), ..Default::default() };
    let mut builder = openrage_app::oiv::PackageBuilder::new(info);
    builder.add("common.rpf/data/new.txt", b"new".to_vec()).unwrap();
    let file = scratch.path().join("pack.oiv");
    builder.write(&file).unwrap();
    install_app(Some(&game_path(scratch)));
    let pkg = openrage_app::oiv::Package::open(&file).expect("a package");
    with_app(|a| a.package = Some(Arc::new(pkg)));
    let ui = headless();
    oiv_install_ui::show(&ui, oiv_install_ui::Offer::default());
    ui
}

fn stage() -> i32 {
    oiv_install_ui::window().expect("the install window").get_view().stage
}

#[test]
fn installing_while_busy_is_refused_and_changes_nothing() {
    let s = game_folder();
    let ui = package_shown(&s);
    set_busy(&ui, true, "Extracting…".into());
    install_package(&ui);
    assert_eq!(ui.get_status(), WAIT_FOR_TASK);
    assert_eq!(stage(), 3);
    assert!(ui.get_busy() && with_app(|a| a.busy), "the running task stays busy");
    assert!(with_app(|a| a.package.is_some()), "the package can be tried again");
    assert!(journal(&s).entries().unwrap().is_empty());
}

#[test]
fn an_installation_holds_the_busy_state_and_blocks_other_changes() {
    let s = game_folder();
    let ui = package_shown(&s);
    install_package(&ui);
    assert!(ui.get_busy() && with_app(|a| a.busy) && !ui.get_cancellable());
    assert_eq!(stage(), 1);
    // Let the worker write before the scratch folder goes; without an event loop it cannot report back.
    let start = Instant::now();
    while journal(&s).entries().map_or(true, |e| e.is_empty()) {
        assert!(start.elapsed() < std::time::Duration::from_secs(30), "the package was never written");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    // Even if another task's end cleared the busy state.
    set_busy(&ui, false, String::new());
    ui.set_history_group("Pack".into());
    uninstall_selected_group(&ui);
    assert!(!ui.get_busy());
    assert_eq!(ui.get_status(), WAIT_FOR_TASK);
    install_package(&ui);
    assert_eq!(stage(), 1, "a second start leaves the window as it is");
    open_package(&ui, PathBuf::from("other.oiv"));
    assert!(ui.get_status().starts_with("Wait until the package"));
}

#[test]
fn a_failed_installation_releases_the_busy_state() {
    let s = game_folder();
    let ui = package_shown(&s);
    oiv_install_ui::set_installing();
    set_busy(&ui, true, "Installing…".into());
    finish_install(&ui, "Pack", "", 0.0, 0, Err(anyhow::anyhow!("disk full")));
    assert!(!ui.get_busy() && !with_app(|a| a.busy));
    assert!(!oiv_install_ui::installing());
    assert_eq!(stage(), 3);
    assert_eq!(ui.get_status(), "Could not install \"Pack\": disk full");
    assert!(!refuse_while_writing(&ui));
}

#[test]
fn an_export_holds_the_busy_state_and_blocks_writers_and_other_exports() {
    install_app(None);
    let ui = headless();
    let (go, wait) = std::sync::mpsc::channel::<()>();
    let export = start_export(&ui, main_only(), move || {
        let _ = wait.recv();
        "Exported".into()
    })
    .expect("started");
    assert!(ui.get_busy() && with_app(|a| a.busy) && !ui.get_cancellable());
    assert_eq!(ui.get_status(), "Exporting…");
    assert!(refuse_while_writing(&ui));
    assert_eq!(ui.get_status(), WAIT_FOR_TASK);
    assert!(start_export(&ui, main_only(), || unreachable!("another export runs")).is_none());
    go.send(()).unwrap();
    export.join().expect("exported");
}

#[test]
fn an_export_that_panics_is_caught() {
    install_app(None);
    let ui = headless();
    start_export(&ui, main_only(), || panic!("broken file")).expect("started").join().expect("caught");
}

#[test]
fn a_journal_that_cannot_be_read_is_not_shown_as_an_empty_history() {
    let s = game_folder();
    let folder = game_path(&s).join("mods/.openrage");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("journal"), b"x").unwrap();
    install_app(Some(&game_path(&s)));
    let ui = headless();
    show_history(&ui, true);
    assert!(ui.get_search_summary().starts_with("The history cannot be read: "), "{}", ui.get_search_summary());
}

#[test]
fn another_content_of_a_package_takes_the_place_of_the_one_shown() {
    let s = game_folder();
    let ui = package_shown(&s);
    let game = game_path(&s);
    let mut pkg = with_app(|a| a.package.as_deref().cloned()).expect("the package");
    assert_eq!(oiv_install_ui::contents(&pkg, &game), (Vec::new(), 0), "nothing to choose");
    let content = |game: &str, name: &str| openrage_app::oiv::Content {
        game: game.into(),
        name: name.into(),
        ..pkg.contents[0].clone()
    };
    pkg.contents = vec![content("IV", "Install"), content("Five", "All"), content("Five", "Less")];
    pkg.choose(1).unwrap();
    let (names, chosen) = oiv_install_ui::contents(&pkg, &game);
    assert_eq!(
        (names.clone(), chosen),
        (vec!["Five: All".to_owned(), "Five: Less".to_owned()], 0),
        "of this game only"
    );
    oiv_install_ui::set_contents((names, chosen));
    with_app(|a| a.package = Some(Arc::new(pkg)));
    choose_content(&ui, 1);
    let name = || with_app(|a| a.package.as_ref().and_then(|p| p.chosen()).map(|c| c.name.clone()));
    assert_eq!(name().as_deref(), Some("Less"));
    choose_content(&ui, 7);
    assert_eq!(name().as_deref(), Some("Less"), "there is no such row");
    assert_eq!(oiv_install_ui::window().expect("the window").get_contents().row_count(), 2);
}

#[test]
fn after_a_change_the_folder_is_shown_before_the_message() {
    let scratch = Scratch::new("after-change");
    scratch.write("game/common.rpf", &sample_archive());
    install_app(Some(&game_path(&scratch)));
    let ui = headless();
    after_mods_change(&ui, "common.rpf/data");
    // Shown later, the folder would clear the status line that says what was done.
    let shown = with_app(|a| a.listing.as_ref().map(|l| l.vpath.clone()));
    assert_eq!(shown.as_deref(), Some("common.rpf/data"));
    // What was selected before the change still is.
    let selected = || with_app(|a| a.listing.as_ref()?.items.get(a.selected?).map(|i| i.name.clone()));
    let name = with_app(|a| a.listing.as_ref()?.items.last().map(|i| i.name.clone())).expect("a file");
    refresh_files(&ui, Some(&name));
    after_mods_change(&ui, "common.rpf/data");
    assert_eq!(selected(), Some(name));
    after_mods_change(&ui, "common.rpf/data/deleted");
    let shown = with_app(|a| a.listing.as_ref().map(|l| l.vpath.clone()));
    assert_eq!(shown.as_deref(), Some("common.rpf/data"), "the folder above one that is gone");
}
