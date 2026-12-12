use super::*;

fn asset(name: &str, title: &str, class: &str) -> Asset {
    Asset { name: name.into(), title: title.into(), class: class.into(), ..Asset::default() }
}

#[test]
fn classes_are_counted_most_common_first() {
    let list = [asset("a", "", "suv"), asset("b", "", "boat"), asset("c", "", "suv")];
    assert_eq!(class_counts(&list), vec![("suv".to_owned(), 2), ("boat".to_owned(), 1)]);
}

#[test]
fn search_finds_names_titles_and_hashes() {
    let v = asset("adder", "Truffade Adder", "super");
    let hash = rage_core::hash::joaat("adder");
    assert!(matches(&v, ""));
    assert!(matches(&v, "ADD"));
    assert!(matches(&v, "truffade"));
    assert!(matches(&v, &format!("0x{hash:08x}")));
    assert!(matches(&v, &hash.to_string()));
    assert!(matches(&v, &(hash as i32).to_string()));
    assert!(!matches(&v, "zentorno"));
}

#[test]
fn weapon_hashes_ignore_case() {
    let w = asset("WEAPON_PISTOL", "Pistol", "pistol");
    assert!(matches(&w, &format!("0x{:08X}", rage_core::hash::joaat("weapon_pistol"))));
}

#[test]
fn the_detail_rows_name_hash_then_the_assets_own() {
    let mut v = asset("adder", "", "super");
    v.ids = vec![("handling".into(), "ADDER".into()), ("meta".into(), "update/update.rpf/vehicles.meta".into())];
    let rows = id_rows(&v);
    let hash = rage_core::hash::joaat("adder");
    assert_eq!(rows[0], ("hash".to_owned(), format!("0x{hash:08X}")));
    assert_eq!(rows[3], ("handling".to_owned(), "ADDER".to_owned()));
    assert_eq!(rows.len(), 5);
}

#[test]
fn the_card_model_shows_the_filtered_assets() {
    let list = Arc::new(vec![asset("a", "Alpha", "suv"), asset("b", "Beta", "boat")]);
    let model = CardModel::new(list, Rc::new(vec![1]), None);
    assert_eq!(model.row_count(), 1);
    let card = model.row_data(0).unwrap();
    assert_eq!(card.name, "b");
    assert_eq!(card.title, "Beta");
    assert!(model.row_data(1).is_none());
}

#[test]
fn tags_are_not_repeated() {
    let mut v = asset("alkonost", "", "plane");
    v.info = "plane".into();
    assert_eq!(tags(&v), ["plane"]);
    v.info = "heli".into();
    assert_eq!(tags(&v), ["plane", "heli"]);
}

#[test]
fn sections_map_to_categories() {
    assert_eq!(category_of(SECTION_FILES), None);
    assert_eq!(category_of(1), None);
    assert_eq!(category_of(10), Some(Category::Vehicles));
    assert_eq!(category_of(11), Some(Category::Weapons));
    assert_eq!(category_of(12), Some(Category::Peds));
    assert_eq!(category_of(13), Some(Category::Props));
    assert_eq!(category_of(14), None);
}

#[test]
fn missing_pictures_count_the_shown_assets_with_a_model() {
    let mut with = asset("no_such_prop_xyz", "", "roadside");
    with.category = Category::Props;
    with.model_path = Some("x.rpf/no_such_prop_xyz.ydr".into());
    let mut without = with.clone();
    without.model_path = None;
    let list = vec![with, without];
    assert_eq!(missing(&list, &[0, 1]).len(), 1);
    assert_eq!(missing(&list, &[1]).len(), 0);
    assert!(missing(&list, &[]).is_empty());
}

#[test]
fn thumbs_arguments_name_folder_categories_and_models() {
    let args: Vec<String> =
        ["--category", "weapons", "/tmp/out", "--only", "WEAPON_PISTOL", "--missing"].map(String::from).to_vec();
    let a = thumbs_args(&args).unwrap();
    assert_eq!(a.root, PathBuf::from("/tmp/out"));
    assert_eq!(a.categories, [Category::Weapons]);
    assert_eq!(a.only, ["WEAPON_PISTOL"]);
    assert!(a.missing);
    let a = thumbs_args(&["/tmp/out".to_owned()]).unwrap();
    assert_eq!(a.categories, SHIPPED);
    assert!(thumbs_args(&["--category".to_owned(), "boats".to_owned()]).is_err());
}

#[test]
fn dlcs_are_counted_base_game_first() {
    let mut list = [asset("a", "", "suv"), asset("b", "", "suv"), asset("c", "", "suv"), asset("d", "", "roadside")];
    list[0].meta_path = "update/x64/dlcpacks/mpbiker/dlc.rpf/vehicles.meta".into();
    list[1].meta_path = "common.rpf/data/levels/gta5/vehicles.meta".into();
    list[2].meta_path = "update/x64/dlcpacks/mpBeach/dlc.rpf/vehicles.meta".into();
    // A prop without an archetype: the pack of its model.
    list[3].model_path = Some("update/x64/dlcpacks/mpbiker/dlc.rpf/x64/levels/gta5/props/p.rpf/p.ydr".into());
    assert_eq!(dlc_counts(&list), vec![(None, 1), (Some("mpBeach".to_owned()), 1), (Some("mpbiker".to_owned()), 2)]);
}

#[test]
fn assets_a_mod_changes_are_marked_and_rendered_again() {
    use openrage_app::assets::modded::Mods;
    use rage_mods::{Change, ChangeKind};
    let pack = "update/x64/dlcpacks/zz_openrage_test/dlc.rpf/x64/vehicles.rpf";
    let mut changed = asset("zz_openrage_test_car", "", "suv");
    changed.model_path = Some(format!("{pack}/zz_openrage_test_car.yft"));
    let mut same = asset("zz_openrage_test_other", "", "suv");
    same.model_path = Some(format!("{pack}/zz_openrage_test_other.yft"));
    let change = Change {
        vpath: format!("{pack}/zz_openrage_test_car_hi.yft"),
        kind: ChangeKind::Modified,
        is_dir: false,
        size: 1,
    };
    let mods = Arc::new(Mods::from_changes(&[change], |_| None));
    let list = Arc::new(vec![changed, same]);
    let model = CardModel::new(list.clone(), Rc::new(vec![0, 1]), Some(mods.clone()));
    assert!(model.row_data(0).unwrap().modded);
    assert!(!model.row_data(1).unwrap().modded);
    // No picture with the mod yet: it is to be rendered again; without mods nothing is.
    let names: Vec<String> = stale(&list, &[0, 1], Some(&mods)).into_iter().map(|a| a.name).collect();
    assert_eq!(names, ["zz_openrage_test_car"]);
    assert!(stale(&list, &[0, 1], None).is_empty());
}

/// The navigation bar's asset areas on screen, by label.
fn nav_shows(ui: &AppWindow, label: &str) -> bool {
    use slint::ComponentHandle;
    ui.show().expect("shown");
    i_slint_backend_testing::ElementHandle::find_by_accessible_label(ui, label).next().is_some()
}

/// A scratch folder holding only the program file `exe`.
fn game_with(name: &str, exe: &str) -> crate::util::test_support::Scratch {
    let scratch = crate::util::test_support::Scratch::new(name);
    scratch.write(&format!("game/{exe}"), b"");
    scratch
}

/// Opens the game in `scratch`'s `game` folder in a headless window showing `section`.
fn open_game(scratch: &crate::util::test_support::Scratch, section: i32) -> AppWindow {
    use crate::util::test_support::{headless, install_app};
    install_app(Some(&scratch.path().join("game")));
    let ui = headless();
    wire_assets(&ui);
    ui.set_section(section);
    game_opened(&ui);
    ui
}

#[test]
fn gta5_shows_the_asset_areas() {
    let game = game_with("assets-gta5", "GTA5.exe");
    let ui = open_game(&game, SECTION_FILES);
    assert!(ui.get_assets_available());
    assert_eq!(ui.get_asset_games(), "GTA V");
    for label in ["Vehicles", "Weapons", "Peds", "Props"] {
        assert!(nav_shows(&ui, label), "{label}");
    }
}

#[test]
fn games_without_a_catalogue_leave_the_asset_areas_out() {
    for (name, exe) in [("rdr2", "RDR2.exe"), ("gta4", "GTAIV.exe"), ("gta6", "game_scarlett_master.exe")] {
        let game = game_with(&format!("assets-{name}"), exe);
        let ui = open_game(&game, SECTION_FILES);
        assert!(!ui.get_assets_available(), "{name}");
        assert_eq!(ui.get_section(), SECTION_FILES, "{name}");
        assert!(nav_shows(&ui, "File Explorer"), "{name}");
        for label in ["Vehicles", "Weapons", "Peds", "Props"] {
            assert!(!nav_shows(&ui, label), "{name}: {label}");
        }
    }
}

#[test]
fn opening_a_game_without_a_catalogue_leaves_the_asset_explorer_for_the_files() {
    let game = game_with("assets-switch", "RDR2.exe");
    let ui = open_game(&game, SECTION_VEHICLES + 1);
    assert_eq!(ui.get_section(), SECTION_FILES);
    assert!(!ui.get_assets_available());
}

#[test]
fn an_asset_area_asked_for_anyway_names_the_supported_games() {
    let game = game_with("assets-notice", "game_scarlett_master.exe");
    let ui = open_game(&game, SECTION_FILES);
    ui.invoke_section_chosen(SECTION_VEHICLES);
    assert_eq!(ui.get_section(), SECTION_VEHICLES);
    assert_eq!(ui.get_asset_state(), STATE_UNAVAILABLE);
    assert_eq!(ui.get_asset_games(), assets::SUPPORTED_GAMES.join(", "));
}
