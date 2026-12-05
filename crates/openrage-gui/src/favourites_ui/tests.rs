use slint::Model;

use super::*;
use crate::util::test_support::*;

fn names(ui: &AppWindow) -> Vec<String> {
    ui.get_favourites().iter().map(|f| format!("{}|{}|{}", f.name, f.group, f.path)).collect()
}

fn window(s: &Scratch) -> AppWindow {
    install_app(Some(s.path()));
    headless()
}

#[test]
fn places_are_saved_once_listed_per_game_and_kept_in_the_settings() {
    let s = Scratch::new("favourites-add");
    let ui = window(&s);
    add(&ui, "common.rpf/data");
    assert_eq!(ui.get_status(), "Added common.rpf/data to the favourites");
    add(&ui, "common.rpf/data");
    assert_eq!(ui.get_status(), "common.rpf/data is a favourite already");
    add(&ui, "");
    with_app(|a| {
        a.cfg.favourites.push(Favourite {
            game: "/another/game".into(),
            name: "elsewhere".into(),
            ..Favourite::default()
        });
    });
    show(&ui);
    assert_eq!(names(&ui).len(), 2, "only the open game's");
    assert_eq!(names(&ui)[0], "data||common.rpf/data");
    let saved = with_app(|a| a.cfg.favourites[0].to_value());
    assert!(saved.ends_with("\t\tdata\tcommon.rpf/data"), "{saved}");
}

#[test]
fn the_place_on_show_and_a_row_of_the_list_can_be_saved_but_not_search_results() {
    let s = Scratch::new("favourites-current");
    let ui = window(&s);
    let items = vec![item("gta5", ItemKind::Dir), item("notes.txt", ItemKind::File)];
    show_items("x64/levels", Location::Disk(s.path().join("x64/levels")), items);
    add_current(&ui);
    add_row(&ui, 0, "favourite");
    add_row(&ui, 1, "favourite");
    assert_eq!(ui.get_status(), "Added x64/levels/notes.txt to the favourites");
    add_row(&ui, 7, "favourite"); // no such row
    assert_eq!(names(&ui), ["levels||x64/levels", "gta5||x64/levels/gta5", "notes.txt||x64/levels/notes.txt"]);
    with_app(|a| {
        assert_eq!((a.cfg.favourites[2].path.as_str(), a.cfg.favourites[2].file.as_str()), ("x64/levels", "notes.txt"))
    });
    show_items("", Location::History, Vec::new());
    add_current(&ui);
    assert_eq!(ui.get_status(), "Only a folder or an archive can be a favourite");
    assert_eq!(names(&ui).len(), 3);
}

#[test]
fn the_favourites_of_openiv_are_imported_once() {
    let s = Scratch::new("favourites-import");
    s.write("game/x64n.rpf", b"");
    let xml = s.write(
        "Favorites.xml",
        br#"<favorites><folder name="Rocks"><item name="boulder">
            <archive>Z:\x64n.rpf|levels\gta5\_hills\cs_xref.rpf</archive><locationItem/>
            <filter>csx_coastboulder_05_.ydr</filter></item></folder>
            <item name="dll"><archive>Z:\</archive><locationItem/><filter>d3dcompiler_46.dll</filter></item>
        </favorites>"#,
    );
    install_app(Some(&s.path().join("game")));
    let ui = headless();
    import_file(&ui, &xml);
    assert_eq!(ui.get_status(), "Imported 2 of 2 favourites");
    assert_eq!(
        names(&ui),
        ["boulder|Rocks|x64n.rpf/levels/gta5/_hills/cs_xref.rpf/csx_coastboulder_05_.ydr", "dll||d3dcompiler_46.dll"]
    );
    import_file(&ui, &xml);
    assert_eq!(ui.get_status(), "Imported 0 of 2 favourites (2 were favourites already)");
    import_file(&ui, &s.path().join("missing.xml"));
    assert!(ui.get_status().starts_with("Cannot import "), "{}", ui.get_status());
    assert_eq!(names(&ui).len(), 2);
}

#[test]
fn favourites_are_renamed_grouped_moved_and_removed() {
    let s = Scratch::new("favourites-edit");
    let ui = window(&s);
    for path in ["a", "b", "c"] {
        add(&ui, path);
    }
    edit(&ui, 1, " Bee\t", "Letters");
    edit(&ui, 2, "", "Letters");
    edit(&ui, 9, "x", "y"); // no such favourite
    assert_eq!(names(&ui), ["a||a", "Bee|Letters|b", "c|Letters|c"]);
    let top: Vec<String> = ui.get_favourites_top().iter().map(|f| f.name.to_string()).collect();
    assert_eq!(top, ["a"]);
    let groups = ui.get_favourite_groups();
    assert_eq!(groups.row_count(), 1);
    let group = groups.row_data(0).unwrap();
    let items: Vec<(i32, String)> = group.items.iter().map(|f| (f.index, f.name.to_string())).collect();
    assert_eq!((group.title.as_str(), items), ("Letters", vec![(1, "Bee".to_owned()), (2, "c".to_owned())]));

    shift(&ui, 0, 1); // the only one at the top: nothing to move past
    shift(&ui, 1, 1);
    shift(&ui, 1, -1); // already the first of its folder
    shift(&ui, -1, 1);
    assert_eq!(names(&ui), ["a||a", "c|Letters|c", "Bee|Letters|b"]);
    remove(&ui, 2);
    remove(&ui, 5);
    assert_eq!(names(&ui), ["a||a", "c|Letters|c"]);
    edit(&ui, 1, "c", "");
    assert_eq!(ui.get_favourite_groups().row_count(), 0);
}

#[test]
fn the_favourites_window_lists_the_favourites_and_changes_them() {
    let s = Scratch::new("favourites-window");
    let ui = window(&s);
    add(&ui, "a");
    add(&ui, "b");
    open_window(&ui);
    let win = super::window().expect("the favourites window");
    let listed =
        |win: &FavouritesWindow| -> Vec<String> { win.get_favourites().iter().map(|f| f.name.to_string()).collect() };
    assert_eq!(listed(&win), ["a", "b"]);
    assert_eq!(win.get_favourite_picked(), -1);
    win.invoke_favourite_move(0, 1);
    win.invoke_favourite_edited(0, "Bee".into(), "Letters".into());
    assert_eq!(listed(&win), ["Bee", "a"]);
    win.invoke_favourite_remove(1);
    assert_eq!((listed(&win), names(&ui)), (vec!["Bee".to_owned()], vec!["Bee|Letters|b".to_owned()]));
    set_theme(2);
    set_accent();
    assert_eq!(win.get_theme_mode(), 2);
    win.invoke_close_window();
}

#[test]
fn opening_a_favourite_goes_to_its_place() {
    let s = game_folder();
    install_app(Some(&game_path(&s)));
    let ui = headless();
    add(&ui, "common.rpf");
    open(&ui, 3); // no such favourite
    assert_eq!(with_app(|a| a.listing.as_ref().map(|l| l.vpath.clone())), None);
    with_app(|a| assert_eq!(position(a, 0).map(|i| a.cfg.favourites[i].path.as_str()), Some("common.rpf")));
    assert_eq!(with_app(|a| position(a, -1)), None);
}

#[test]
fn the_context_menu_saves_into_a_folder_offers_the_last_three_and_asks_for_one() {
    let s = Scratch::new("favourites-folders");
    let ui = window(&s);
    let strings = |m: ModelRc<SharedString>| -> Vec<String> { m.iter().map(|f| f.to_string()).collect() };
    for (path, action) in [
        ("a", "favourite:Cars"),
        ("b", "favourite:Maps"),
        ("c", "favourite"),
        ("d", "favourite:Peds"),
        ("e", "favourite:Props"),
    ] {
        add_by_action(&ui, Place::at(path), action);
    }
    assert_eq!(ui.get_status(), "Added e to the favourites in Props");
    assert_eq!(names(&ui)[..3], ["a|Cars|a", "b|Maps|b", "c||c"]);
    assert_eq!(strings(ui.get_favourite_recent()), ["Props", "Peds", "Maps"]);
    let folders: Vec<String> = ui.get_favourite_folders().iter().map(|f| f.group.to_string()).collect();
    assert_eq!(folders, ["", "Cars", "Maps", "Peds", "Props"]);

    add_by_action(&ui, Place::file("x64", "notes.txt"), "favourite-pick");
    assert!(ui.get_favourite_pick_visible());
    assert_eq!(ui.get_favourite_pick_place(), "x64/notes.txt");
    assert_eq!(names(&ui).len(), 5, "nothing is saved before the folder is picked");
    pick_accepted(&ui, " New\tone ");
    assert!(!ui.get_favourite_pick_visible());
    assert_eq!(names(&ui)[5], "notes.txt|New one|x64/notes.txt");
    assert_eq!(strings(ui.get_favourite_recent())[0], "New one");
    pick_accepted(&ui, "Cars"); // nothing waits any more
    assert_eq!(names(&ui).len(), 6);
}

/// The tree of a window's favourites: a line per folder or favourite, indented by its depth.
fn lines(nodes: ModelRc<FavouriteNode>) -> Vec<String> {
    let line = |n: FavouriteNode| {
        let kind = if n.index < 0 { "+" } else { "" };
        format!("{}{kind}{}", "  ".repeat(n.depth as usize), n.title)
    };
    nodes.iter().map(line).collect()
}

#[test]
fn nested_folders_show_as_a_tree_in_the_window_the_folder_dialog_and_the_menu() {
    let s = Scratch::new("favourites-tree");
    let ui = window(&s);
    for (path, folder) in [
        ("a", "Cars / Sports"),
        ("b", ""),
        ("c", "Cars"),
        ("d", "Maps"),
        ("e", "Cars/Sports/Fast"),
        ("f", "Cars / Sports"),
    ] {
        add_by_action(&ui, Place::at(path), &format!("favourite:{folder}"));
    }
    open_window(&ui);
    let win = super::window().expect("the favourites window");
    let tree = ["+Cars", "  +Sports", "    +Fast", "      e", "    a", "    f", "  c", "+Maps", "  d", "b"];
    assert_eq!(lines(win.get_nodes()), tree);
    let folders = ["+", "  +Cars", "    +Sports", "      +Fast", "  +Maps"];
    assert_eq!(lines(ui.get_favourite_folders()), folders);

    let groups = ui.get_favourite_groups();
    let cars = groups.row_data(0).unwrap();
    let subgroups: Vec<String> = cars.subgroups.iter().map(|g| g.title.to_string()).collect();
    assert_eq!((cars.title.as_str(), subgroups), ("Cars", vec!["Sports".to_owned(), "Sports / Fast".to_owned()]));
    assert_eq!(cars.items.iter().map(|f| f.name.to_string()).collect::<Vec<_>>(), ["c"]);
    assert_eq!(ui.get_favourites_top().iter().map(|f| f.name.to_string()).collect::<Vec<_>>(), ["b"]);

    // "a" moves down past "b", "c", "d" and "e", which are in other folders, to below "f".
    win.set_favourite_picked(0);
    shift(&ui, 0, 1);
    assert_eq!(win.get_favourite_picked(), 5);
    assert!(!win.get_picked_first() && win.get_picked_last());
    assert_eq!(lines(win.get_nodes())[4..6], ["    f", "    a"]);
    shift(&ui, 5, 1); // the last of its folder
    assert_eq!(win.get_favourite_picked(), 5);

    edit(&ui, 5, "", " Maps/ Old ");
    assert_eq!(names(&ui)[5], "a|Maps / Old|a");
    win.invoke_close_window();
}

#[test]
fn folders_of_the_window_fold_away_what_is_in_them() {
    let s = Scratch::new("favourites-fold");
    let ui = window(&s);
    for (path, folder) in [("a", "Cars / Sports"), ("b", ""), ("c", "Cars"), ("d", "Maps")] {
        add_by_action(&ui, Place::at(path), &format!("favourite:{folder}"));
    }
    open_window(&ui);
    let win = super::window().expect("the favourites window");
    let folded = |win: &FavouritesWindow| win.get_nodes().iter().filter(|n| n.folded).count();
    win.invoke_folder_toggled("Cars / Sports".into());
    assert_eq!(lines(win.get_nodes()), ["+Cars", "  +Sports", "  c", "+Maps", "  d", "b"]);
    assert_eq!(folded(&win), 1);
    toggle_folder(&ui, "Cars");
    assert_eq!(lines(win.get_nodes()), ["+Cars", "+Maps", "  d", "b"]);
    toggle_folder(&ui, "Cars");
    toggle_folder(&ui, "Cars / Sports");
    assert_eq!(lines(win.get_nodes()).len(), 7);
    assert_eq!(folded(&win), 0);
    win.invoke_close_window();
}

#[test]
fn folders_are_renamed_moved_and_removed_in_the_window() {
    let s = Scratch::new("favourites-folders-edit");
    let ui = window(&s);
    for (path, folder) in [("a", "Cars"), ("b", "Cars / Sports"), ("c", "Maps"), ("d", "")] {
        add_by_action(&ui, Place::at(path), &format!("favourite:{folder}"));
    }
    open_window(&ui);
    let win = super::window().expect("the favourites window");
    let cars = win.get_nodes().row_data(0).unwrap();
    assert_eq!((cars.title.as_str(), cars.count, cars.parent.as_str()), ("Cars", 2, ""));

    win.set_folder_picked("Cars / Sports".into());
    win.invoke_folder_edited("Cars / Sports".into(), "Fast".into(), "Maps".into());
    assert_eq!(names(&ui)[1], "b|Maps / Fast|b");
    assert_eq!(win.get_folder_picked(), "Maps / Fast", "it stays picked");
    assert_eq!((win.get_favourite_name().as_str(), win.get_favourite_group().as_str()), ("Fast", "Maps"));
    edit_folder(&ui, "Maps", "", "Maps / Fast"); // not into itself
    edit_folder(&ui, "Cars", " Autos ", "");
    assert_eq!(names(&ui)[0], "a|Autos|a");

    win.invoke_folder_remove("Maps".into(), true);
    assert_eq!(names(&ui)[1..3], ["b|Fast|b", "c||c"], "what was in it moves up");
    win.invoke_folder_remove("Autos".into(), false);
    assert_eq!(names(&ui), ["b|Fast|b", "c||c", "d||d"]);
    win.invoke_close_window();
}

#[test]
fn the_import_starts_in_the_openiv_folder_of_the_open_game() {
    let folder = |game| openiv_folder(Some(game));
    assert_eq!((folder("GTA V"), folder("GTA V Enhanced")), (Some("Five"), Some("Five")));
    assert_eq!((folder("GTA IV"), folder("RDR2"), folder("Max Payne 3")), (Some("IV"), Some("RDR3"), Some("Payne")));
    assert_eq!((folder("GTA VI"), openiv_folder(None)), (None, None));
}
