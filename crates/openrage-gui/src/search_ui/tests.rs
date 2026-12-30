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

/// Hits found by the text of the files.
fn found_in_text(vpaths: &[&str]) -> search::Found {
    let mut found = found(&vpaths.iter().map(|v| (v.rsplit('/').next().unwrap(), *v)).collect::<Vec<_>>());
    if let Ok((results, _)) = &mut found {
        results.hits.iter_mut().for_each(|h| h.reason = HitReason::Content);
    }
    found
}

fn details(win: &SearchWindow) -> Vec<String> {
    win.get_hits().iter().map(|h| h.detail.to_string()).collect()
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

#[test]
fn the_filters_become_operators_of_the_query() {
    let none = Filters::default();
    assert_eq!(none.query(" adder ").as_deref(), Ok("adder"));
    let all = Filters {
        ext: ".ydr, ytd -xml".into(),
        within: "x64e.rpf;-mods".into(),
        kind: 2,
        scope: 1,
        min_size: "10 kb".into(),
        max_size: String::new(),
    };
    assert_eq!(
        all.query("adder").as_deref(),
        Ok("adder ext:.ydr,ytd -ext:xml in:x64e.rpf -in:mods kind:resource only:name size:10kb..")
    );
    let q = rage_index::Query::parse(&all.query("adder").unwrap());
    assert_eq!(
        (q.text.as_str(), q.filter.exts.clone(), q.filter.min_size),
        ("adder", vec!["ydr".to_owned(), "ytd".to_owned()], Some(10 << 10))
    );
    let bad = Filters { max_size: "lots".into(), ..Filters::default() };
    assert!(bad.query("adder").unwrap_err().contains("\"lots\""));
}

#[test]
fn the_search_window_counts_its_filters() {
    install_app(None);
    let ui = headless();
    open(&ui, "");
    let win = window().expect("the search window");
    assert_eq!(win.get_filter_count(), 0);
    win.set_filter_ext("ydr".into());
    win.set_filter_kind(1);
    win.set_filter_max_size("1mb".into());
    assert_eq!(win.get_filter_count(), 3);
    assert_eq!(with_filters(&win, "adder").as_deref(), Ok("adder ext:ydr kind:file size:..1mb"));
}

#[test]
fn a_search_can_be_kept_to_the_folder_shown_and_stays_there() {
    let s = game_folder();
    s.write("game/data/my files/a.txt", b"");
    s.write("game/other/b.txt", b"");
    install_app(Some(&game_path(&s)));
    with_app(|a| a.overlay = false);
    let ui = headless();
    navigate_now(&ui, "", true);
    open(&ui, "");
    let win = window().expect("the search window");
    assert_eq!(win.get_folder(), "", "nothing to keep to in the game folder");
    navigate_now(&ui, "data/my files", true);
    assert_eq!(win.get_folder(), "data/my files");
    assert_eq!(with_filters(&win, "*.txt").as_deref(), Ok("*.txt"));
    win.set_only_folder(true);
    assert_eq!(win.get_filter_count(), 1);
    // Looking at a hit in another folder does not move the search there.
    navigate_now(&ui, "other", true);
    assert_eq!(with_filters(&win, "*.txt").as_deref(), Ok("*.txt in:\"/data/my files\""));
    with_app(|a| a.overlay = true);
    let query = with_filters(&win, "").unwrap();
    assert_eq!(query, "in:\"/data/my files\",\"/mods/data/my files\"");
    assert_eq!(rage_index::Query::parse(&query).filter.within, ["/data/my files", "/mods/data/my files"]);
    // Asked for anew, it is about the folder shown now.
    open(&ui, "");
    assert_eq!(win.get_folder(), "other");
    assert_eq!(below("mods/data", Some(&game_path(&s))), "in:/mods/data");
}

#[test]
fn a_search_in_a_folder_of_rdr2_includes_what_replaces_the_files_below_it() {
    let s = Scratch::new("search-rdr2");
    s.write("game/RDR2.exe", b"");
    s.write("game/x64/dlc.rpf", &rage_rpf::rpf8_editor::empty_archive());
    s.write("game/lml/replace/x64/dlc/data/new.txt", b"new");
    s.write("game/lml/replace/x64_other/dlc/data/other.txt", b"other");
    s.write("game/x64_other/near.txt", b"near");
    let game = game_path(&s);
    let mut index = rage_index::Index::open(&s.path().join("index.db")).unwrap();
    index.update(&game, None, &std::sync::atomic::AtomicBool::new(false), &mut |_| {}).unwrap();
    for (folder, operator) in [
        ("x64/dlc.rpf/data", "in:/x64/dlc.rpf/data,/lml/replace/x64/dlc/data"),
        ("x64/dlc.rpf", "in:/x64/dlc.rpf,/lml/replace/x64/dlc"),
        ("x64", "in:/x64,/lml/replace/x64"),
        ("lml/replace/x64", "in:/lml/replace/x64"),
    ] {
        assert_eq!(below(folder, Some(&game)), operator);
        let hits = index.search(&format!("*.txt {operator}"), 10, None).unwrap().hits;
        let found: Vec<&str> = hits.iter().map(|h| h.vpath.as_str()).collect();
        assert_eq!(found, ["lml/replace/x64/dlc/data/new.txt"], "{folder}");
    }
}

#[test]
fn a_folder_whose_name_begins_like_the_overlay_folder_has_a_counterpart() {
    let s = Scratch::new("search-overlay-names");
    assert_eq!(counterpart(s.path(), "modsomething/a").as_deref(), Some("mods/modsomething/a"));
    assert_eq!((counterpart(s.path(), "mods"), counterpart(s.path(), "Mods/a")), (None, None));
    s.write("RDR2.exe", b"");
    let old = counterpart(s.path(), "lml/replace_old");
    assert_eq!(old.as_deref(), Some("lml/replace/lml/replace_old"));
    assert_eq!(counterpart(s.path(), "lml/replace"), None);
}

#[test]
fn a_text_hit_says_on_which_line_the_text_is_and_how_often() {
    let s = game_folder();
    s.write(
        "game/data/weapons.meta",
        b"<Weapons>\r\n <Item>PISTOL</Item>\r\n <Item>pistol_mk2</Item>\r\n</Weapons>\r\n",
    );
    s.write("game/data/one.txt", b"a pistol");
    s.write("game/data/none.txt", b"a rifle");
    let game = game_path(&s);
    let hits = [(0, "data/weapons.meta".to_owned()), (1, "data/one.txt".to_owned()), (2, "data/none.txt".to_owned())];
    // The file that does not have the text as typed, and the one that is not there, say nothing.
    let missing = (3, "data/gone.txt".to_owned());
    let notes = match_notes(&game, "pistol", &[&hits[..], &[missing]].concat(), None, false);
    assert_eq!(notes, [(0, "line 2 · 2 matches".to_owned()), (1, "1 match".to_owned())]);
    // A hash is looked for the way metadata names it.
    s.write("game/data/hashed.meta", b"<a/>\n<hash_B779A091/>\n");
    let query = preview::text_hit_query("0xB779A091 ext:meta");
    assert_eq!(
        match_notes(&game, &query, &[(0, "data/hashed.meta".into())], None, false),
        [(0, "line 2 · 1 match".into())]
    );
}

#[test]
fn the_line_is_that_of_the_file_the_mods_view_shows() {
    let s = game_folder();
    s.write("game/data/notes.txt", b"pistol\n");
    s.write("game/mods/data/notes.txt", b"\n\npistol pistol\n");
    let game = game_path(&s);
    let hits = [(0, "data/notes.txt".to_owned())];
    assert_eq!(match_notes(&game, "pistol", &hits, None, false), [(0, "1 match".to_owned())]);
    assert_eq!(match_notes(&game, "pistol", &hits, None, true), [(0, "line 3 · 2 matches".to_owned())]);
}

#[test]
fn only_hits_found_by_their_text_are_looked_into_and_get_the_note_on_their_line() {
    install_app(None);
    let ui = headless();
    open(&ui, "");
    let win = window().expect("the search window");
    show(&win, "pistol", found_in_text(&["data/weapons.meta", "data/one.txt"]), 1);
    let before = details(&win);
    assert!(before.iter().all(|d| d.ends_with(legend::HIT_TEXT)), "{before:?}");
    // A row that is not there any more is passed over.
    add_notes(&win, vec![(1, "line 2 · 2 matches".into()), (9, "1 match".into())]);
    assert_eq!(details(&win), [before[0].clone(), format!("{} · line 2 · 2 matches", before[1])]);

    let by_name = found(&[("pistol.ydr", "x.rpf/pistol.ydr")]).unwrap().0;
    let (items, _) = search::found_items("pistol", &by_name, true, 1);
    assert_eq!(text_hits(&items), []);
    let by_text = found_in_text(&["x.rpf/a.meta", "b.meta"]).unwrap().0;
    let (items, _) = search::found_items("pistol", &by_text, true, 1);
    assert_eq!(text_hits(&items), [(0, "x.rpf/a.meta".to_owned()), (1, "b.meta".to_owned())]);
}
