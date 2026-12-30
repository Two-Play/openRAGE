use slint::Model;

use super::*;
use crate::util::test_support::*;

const GTA5: DupGame = DupGame { overlay: "mods", supported: true };

fn offered_in(vpath: &str, location: Location, origin: Origin, item: &Item) -> bool {
    offered(GTA5, &Listing { origin, ..listing(vpath, location, Vec::new()) }, item)
}

fn started(s: &Scratch, vpath: &str) -> AppWindow {
    install_app(Some(&game_path(s)));
    let ui = headless();
    crate::callbacks::wire_archive(&ui);
    rebuild_tree(&ui);
    navigate_now(&ui, vpath, true);
    ui
}

/// Undoes the newest change once it is in the journal, which a copy only is after it is there: an undo before that
/// finds nothing to take back.
fn undo_when_recorded(ui: &AppWindow, s: &Scratch) {
    let journal = openrage_app::journal::Journal::new(&game_path(s).join("mods"));
    wait_until("the journal", || journal.entries().is_ok_and(|e| !e.is_empty()));
    // Without an event loop the finished task cannot report back: end its busy state by hand.
    set_busy(ui, false, String::new());
    ui.invoke_undo();
    wait_until("undo", || journal.entries().is_ok_and(|e| e.is_empty()));
}

fn row_of(ui: &AppWindow, name: &str) -> (usize, FileRow) {
    let files = ui.get_files();
    (0..files.row_count())
        .map(|i| (i, files.row_data(i).unwrap()))
        .find(|(_, r)| r.name == name)
        .unwrap_or_else(|| panic!("no row {name}"))
}

#[test]
fn game_files_on_disk_and_anything_inside_a_game_archive_offer_a_duplicate() {
    let disk = || Location::Disk(PathBuf::new());
    assert!(offered_in("", disk(), Origin::Merged, &item("readme.txt", ItemKind::File)));
    assert!(offered_in("x64", disk(), Origin::Base, &item("a.rpf", ItemKind::Archive)));
    assert!(!offered_in("", disk(), Origin::Base, &item("x64", ItemKind::Dir)), "folders are not duplicated");
    let s = game_folder();
    install_app(Some(&game_path(&s)));
    open_listing(&game_path(&s), "common.rpf/data");
    with_app(|a| {
        let l = a.listing.as_ref().unwrap();
        assert!(l.items.iter().all(|i| offered(GTA5, l, i)), "every entry of a game archive");
    });
    open_listing(&game_path(&s), "common.rpf");
    with_app(|a| {
        let l = a.listing.as_ref().unwrap();
        assert!(l.items.iter().any(|i| i.kind == ItemKind::Dir) && l.items.iter().all(|i| offered(GTA5, l, i)));
    });
}

#[test]
fn what_comes_from_the_mods_folder_or_is_no_file_offers_no_duplicate() {
    let disk = || Location::Disk(PathBuf::new());
    let file = item("a.txt", ItemKind::File);
    let marked = |mark| Item { mark: Some(mark), ..file.clone() };
    assert!(!offered_in("", disk(), Origin::Merged, &marked(Mark::Replaced)));
    assert!(!offered_in("", disk(), Origin::Merged, &marked(Mark::New)));
    assert!(!offered_in("newdlc", disk(), Origin::Mods, &file));
    assert!(!offered_in("mods/x64", disk(), Origin::Base, &file), "browsed into the mods folder");
    assert!(!offered_in("a.ttpf", disk(), Origin::Base, &item("000000-000063", ItemKind::File)));
    let hit = Item { vpath: Some("common.rpf/a.txt".into()), ..file.clone() };
    let search = Location::Search { query: "a".into(), summary: String::new() };
    assert!(!offered_in("?a", search, Origin::Base, &hit), "search hits");
    assert!(!offered_in("!history", Location::History, Origin::Base, &file), "history");
    let unsupported = DupGame { overlay: "lml/replace", supported: false };
    assert!(!offered(unsupported, &listing("", disk(), Vec::new()), &file), "RDR2 and GTA VI");
}

#[test]
fn a_duplicate_copies_the_file_or_the_top_level_archive_that_holds_it() {
    let s = game_folder();
    let game = game_path(&s);
    assert_eq!(plan(&game, "readme.txt", true), Some(Duplicate::Whole("readme.txt".into())));
    assert_eq!(plan(&game, "common.rpf", false), Some(Duplicate::Whole("common.rpf".into())), "a tree node");
    let holder = |inside: &str| Some(Duplicate::Holder { archive: "common.rpf".into(), inside: inside.into() });
    assert_eq!(plan(&game, "common.rpf/data/hello.txt", false), holder("hello.txt"));
    assert_eq!(plan(&game, "common.rpf/inner.rpf", false), holder("inner.rpf"));
    assert_eq!(plan(&game, "elsewhere/a.txt", false), None);
}

#[test]
fn the_status_says_what_was_copied() {
    let whole = Duplicate::Whole("x64/a.txt".into());
    assert_eq!(whole.message(true, "mods"), "Copied x64/a.txt to the mods folder; the game now loads the copy.");
    assert_eq!(whole.message(false, "update"), "x64/a.txt is already in the update folder.");
    let holder = Duplicate::Holder { archive: "common.rpf".into(), inside: "hello.txt".into() };
    assert_eq!(
        holder.message(true, "mods"),
        "Copied common.rpf, the archive that holds hello.txt, to the mods folder; changes inside it now go into the copy."
    );
    assert_eq!(holder.copied(), "common.rpf");
}

#[test]
fn the_rows_and_the_tree_offer_it_for_a_game_that_takes_whole_files() {
    let s = game_folder();
    let ui = started(&s, "");
    assert!(row_of(&ui, "readme.txt").1.can_duplicate && row_of(&ui, "common.rpf").1.can_duplicate);
    assert!(!row_of(&ui, "mods").1.can_duplicate);
    assert!(ui.get_tree_duplicate());
    let tree = ui.get_tree();
    let node = (0..tree.row_count()).map(|i| tree.row_data(i).unwrap()).find(|r| r.name == "common.rpf").unwrap();
    assert!(node.archive);
    let rdr2 = Scratch::new("dup-rdr2");
    rdr2.write("game/RDR2.exe", b"");
    install_app(Some(&rdr2.path().join("game")));
    assert!(!dup_game().supported);
}

#[test]
fn duplicating_a_loose_file_puts_a_copy_in_the_mods_folder_that_undo_removes() {
    let s = game_folder();
    let ui = started(&s, "");
    let (row, _) = row_of(&ui, "readme.txt");
    row_action(&ui, row, "duplicate");
    assert_eq!(ui.get_status(), "Duplicating needs edit mode: unlock editing first.");
    ui.set_edit_mode(true);
    row_action(&ui, row, "duplicate");
    let copy = game_path(&s).join("mods/readme.txt");
    wait_until("the copy", || std::fs::read(&copy).is_ok_and(|d| d == b"loose"));
    undo_when_recorded(&ui, &s);
    assert!(!copy.exists());
    assert!(game_path(&s).join("readme.txt").is_file());
}

#[test]
fn duplicating_an_entry_copies_its_archive_and_so_does_the_tree() {
    let s = game_folder();
    let ui = started(&s, "common.rpf/data");
    ui.set_edit_mode(true);
    let (row, _) = row_of(&ui, "hello.txt");
    row_action(&ui, row, "duplicate");
    let copy = game_path(&s).join("mods/common.rpf");
    wait_until("the archive copy", || copy.is_file());
    undo_when_recorded(&ui, &s);
    assert!(!copy.exists());
    let node = with_app(|a| a.tree.nodes.iter().position(|n| n.vpath == "common.rpf")).unwrap();
    // Without an event loop the finished copy cannot report back: end its busy state by hand.
    set_busy(&ui, false, String::new());
    let vpath = with_app(|a| a.tree.nodes[node].vpath.clone());
    duplicate_tree_node(&ui, &vpath);
    wait_until("the archive copy from the tree", || copy.is_file());
}

#[test]
fn duplicating_waits_for_a_running_task() {
    let s = game_folder();
    let ui = started(&s, "");
    ui.set_edit_mode(true);
    set_busy(&ui, true, "Installing…".into());
    let (row, _) = row_of(&ui, "readme.txt");
    duplicate_row(&ui, row);
    assert_eq!(ui.get_status(), mods_ui::WAIT_FOR_TASK);
    assert!(!game_path(&s).join("mods/readme.txt").exists());
}
