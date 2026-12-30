use openrage_app::batch::Step;

use super::*;
use crate::util::test_support::*;

fn disk() -> Location {
    Location::Disk(PathBuf::new())
}

fn items() -> Vec<Item> {
    vec![item("a.ytd", ItemKind::Resource), item("b.ymap", ItemKind::Resource), item("d", ItemKind::Dir)]
}

fn shown(vpath: &str, location: Location, items: Vec<Item>) {
    install_app(None);
    show_items(vpath, location, items);
}

fn mark(rows: &[usize]) {
    with_app(|a| {
        for &row in rows {
            a.marks.toggle(a.listing.as_ref().expect("listing"), &a.visible, row, None);
        }
    });
}

fn paths(list: &[&str]) -> Selection {
    Selection::Paths(list.iter().map(|p| (*p).to_owned()).collect())
}

fn current() -> Selection {
    with_app(|a| selection(a))
}

#[test]
fn nothing_open_is_nothing_to_extract() {
    install_app(None);
    assert_eq!(current(), Selection::Nothing);
    assert_eq!(with_app(|a| marked_paths(a)), None);
}

#[test]
fn the_marked_rows_are_extracted_with_their_folder_in_front() {
    shown("x.rpf/sub", disk(), items());
    mark(&[2, 0]);
    assert_eq!(current(), paths(&["x.rpf/sub/a.ytd", "x.rpf/sub/d"]));
    assert_eq!(with_app(|a| marked_paths(a)), Some(vec!["x.rpf/sub/a.ytd".to_owned(), "x.rpf/sub/d".to_owned()]));
}

#[test]
fn at_the_top_of_the_game_folder_names_stand_alone() {
    shown("", disk(), items());
    mark(&[1]);
    assert_eq!(current(), paths(&["b.ymap"]));
}

#[test]
fn without_marks_the_selected_row_is_taken_and_the_usual_extraction_stays_in_charge() {
    shown("x.rpf", disk(), items());
    with_app(|a| a.selected = Some(1));
    assert_eq!(current(), paths(&["x.rpf/b.ymap"]));
    assert_eq!(with_app(|a| marked_paths(a)), None);
}

#[test]
fn without_any_selection_the_open_folder_is_taken() {
    shown("x.rpf/sub", disk(), items());
    assert_eq!(current(), paths(&["x.rpf/sub"]));
    shown("", disk(), items());
    assert_eq!(current(), Selection::Nothing);
}

#[test]
fn search_hits_are_taken_by_their_own_paths_and_removed_ones_are_left_out() {
    let hit = |vpath: &str, mark| Item { vpath: Some(vpath.into()), mark, ..item("hit.ymap", ItemKind::Resource) };
    let hits =
        vec![hit("a.rpf/x/hit.ymap", None), hit("b.rpf/y/hit.ymap", None), hit("c.rpf/hit.ymap", Some(Mark::Removed))];
    shown("?hit", Location::Search { query: "hit".into(), summary: String::new() }, hits);
    assert_eq!(current(), Selection::Nothing);
    mark(&[0, 1, 2]);
    assert_eq!(current(), paths(&["a.rpf/x/hit.ymap", "b.rpf/y/hit.ymap"]));
}

#[test]
fn only_removed_rows_are_nothing_to_extract() {
    let gone = Item { mark: Some(Mark::Removed), ..item("gone.txt", ItemKind::File) };
    shown("x.rpf", disk(), vec![gone]);
    mark(&[0]);
    assert_eq!(current(), Selection::Nothing);
    assert_eq!(with_app(|a| marked_paths(a)), None);
}

#[test]
fn the_inside_of_a_texture_dictionary_has_its_own_export() {
    let s = game_folder();
    install_app(Some(&game_path(&s)));
    open_listing(&game_path(&s), "common.rpf/textures/test.ytd");
    assert_eq!(current(), Selection::Inside);
    mark(&[0, 1]);
    assert_eq!(with_app(|a| marked_paths(a)), None);
    assert_eq!(with_app(|a| marks::picked(a)), [0, 1]);
}

#[test]
fn extract_as_without_anything_to_extract_says_so() {
    let ui = headless();
    shown("", disk(), items());
    extract_as(&ui, "png");
    assert_eq!(ui.get_status(), "Select what to extract first.");
    ui.set_status("".into());
    extract_as(&ui, "no such format");
    assert_eq!(ui.get_status(), "");
}

#[test]
fn extract_with_no_marks_is_left_to_the_usual_extraction() {
    let ui = headless();
    shown("x.rpf", disk(), items());
    assert!(!extract_marked(&ui));
}

#[test]
fn progress_names_the_phase() {
    let step = Step { converting: false, files: 3, bytes: 2048, path: "a/b.ytd" };
    assert_eq!(progress_text(&step), "Extracting… 3 files, 2.0K — a/b.ytd");
    let step = Step { converting: true, files: 2, bytes: 0, path: "a/b.ytd" };
    assert_eq!(progress_text(&step), "Converting… 2 files — a/b.ytd");
}

#[test]
fn a_folder_picked_while_another_task_runs_gets_nothing() {
    let s = game_folder();
    let source = || Source { game_dir: game_path(&s), keys: None, overlay: false };
    let paths = || vec!["readme.txt".to_owned()];
    let out = Scratch::new("batch-busy");
    install_app(None);
    let ui = headless();
    set_busy(&ui, true, "Installing…".into());
    with_app(|a| a.cancel.store(true, Ordering::Relaxed));

    let dir = out.path().to_path_buf();
    assert!(extract_into(&ui, source(), paths(), dir.clone(), Conversions::default()).is_none());
    assert_eq!(ui.get_status(), mods_ui::WAIT_FOR_TASK);
    assert!(with_app(|a| a.busy && a.cancel.load(Ordering::Relaxed)));
    assert_eq!(std::fs::read_dir(out.path()).expect("folder").count(), 0);

    // The same call writes once the other task is done.
    set_busy(&ui, false, String::new());
    extract_into(&ui, source(), paths(), dir, Conversions::default()).expect("started").join().expect("worker");
    assert!(out.path().join("readme.txt").is_file());
    set_busy(&ui, false, String::new());
}
