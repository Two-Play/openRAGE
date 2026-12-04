use slint::Model;

use super::*;
use crate::util::test_support::*;

fn found(names: &[(&str, &str)]) -> search::Found {
    let hits = names
        .iter()
        .map(|(name, vpath)| rage_index::Hit {
            vpath: (*vpath).into(),
            name: (*name).into(),
            kind: EntryTag::Resource,
            size: 2048,
            inner_path: (*vpath).into(),
            offset: None,
            stored_size: None,
            reason: HitReason::Name,
        })
        .collect();
    Ok((rage_index::SearchResults { query_hash: 1, hits, ..Default::default() }, true))
}

fn lines(win: &SearchWindow) -> Vec<(String, String)> {
    win.get_hits().iter().map(|h| (h.name.to_string(), h.location.to_string())).collect()
}

#[test]
fn the_window_lists_the_hits_with_what_they_are_and_where() {
    install_app(None);
    let ui = headless();
    open(&ui, "");
    let win = window().expect("the search window");
    assert_eq!((win.get_shown().as_str(), win.get_hits().row_count()), ("", 0));
    show(&win, "adder", found(&[("adder.yft", "x64e.rpf/levels/adder.yft"), ("adder.ytd", "adder.ytd")]), 4);
    assert_eq!(
        lines(&win),
        [("adder.yft".into(), "x64e.rpf/levels".into()), ("adder.ytd".into(), "(game folder)".into())]
    );
    let first = win.get_hits().row_data(0).unwrap();
    assert!(first.detail.starts_with("2.0K · ") && first.detail.ends_with(legend::HIT_NAME), "{}", first.detail);
    assert!(win.get_summary().contains("2 hits in 4 ms") && !win.get_failed() && !win.get_busy());
    assert_eq!((win.get_shown().as_str(), win.get_selected()), ("adder", -1));
}

#[test]
fn a_failed_search_says_why_and_empties_the_list() {
    install_app(None);
    let ui = headless();
    open(&ui, "");
    let win = window().expect("the search window");
    show(&win, "a", found(&[("a.ydr", "a.ydr")]), 1);
    show(&win, "b", Err("no index".into()), 1);
    assert!(win.get_failed());
    assert_eq!((win.get_summary().as_str(), win.get_hits().row_count()), ("Search failed: no index", 0));
}

#[test]
fn searching_without_a_game_fails_at_once() {
    install_app(None);
    let ui = headless();
    open(&ui, "  adder ");
    let win = window().expect("the search window");
    assert_eq!((win.get_query().as_str(), win.get_shown().as_str()), ("adder", "adder"));
    assert!(win.get_failed() && !win.get_busy());
    // An empty search does nothing.
    win.invoke_search("  ".into());
    assert_eq!(win.get_shown(), "adder");
}

#[test]
fn a_hit_is_shown_in_its_folder_in_the_main_window() {
    let s = game_folder();
    s.write("game/data/notes.txt", b"notes");
    install_app(Some(&game_path(&s)));
    let ui = headless();
    crate::callbacks::wire_callbacks(&ui);
    open(&ui, "");
    let win = window().expect("the search window");
    show(&win, "notes", found(&[("notes.txt", "data/notes.txt")]), 1);
    // The folder opens in the background; a row that is no hit opens nothing.
    let opened = || with_app(|a| a.navigate_generation.load(std::sync::atomic::Ordering::Relaxed));
    let before = opened();
    win.invoke_open_hit(0);
    assert_eq!(opened(), before + 1);
    win.invoke_open_hit(7);
    assert_eq!(opened(), before + 1);
    set_theme(1);
    set_accent();
    assert_eq!(win.get_theme_mode(), 1);
    win.invoke_close_window();
}
