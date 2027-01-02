use slint::Model;

use super::super::*;
use crate::util::test_support::*;

fn marked(name: &str, kind: ItemKind, mark: Mark) -> Item {
    Item { mark: Some(mark), ..item(name, kind) }
}

#[test]
fn every_mark_has_an_index_the_ui_knows() {
    assert_eq!(mark_index(None), 0);
    assert_eq!(mark_index(Some(Mark::Added)), 1);
    assert_eq!(mark_index(Some(Mark::New)), 1);
    assert_eq!(mark_index(Some(Mark::Changed)), 2);
    assert_eq!(mark_index(Some(Mark::Replaced)), 2);
    assert_eq!(mark_index(Some(Mark::ContainsMods)), 3);
    assert_eq!(mark_index(Some(Mark::Removed)), 4);
}

#[test]
fn models_are_resources_with_a_model_name_and_peds() {
    assert!(is_model_item(&item("adder.ydr", ItemKind::Resource)));
    assert!(is_model_item(&item("adder.YFT", ItemKind::Resource)));
    assert!(is_model_item(&item("car.wdr", ItemKind::Resource)));
    for name in ["a.ynv", "a.ywr", "a.yvr"] {
        let it = item(name, ItemKind::Resource);
        assert!(is_model_item(&it) && is_viewable(&it), "{name}");
    }
    assert!(is_model_item(&item("anything", ItemKind::Ped)));
    assert!(!is_model_item(&item("adder.ydr", ItemKind::File)));
    assert!(!is_model_item(&item("walk.ycd", ItemKind::Resource)));
    assert!(!is_model_item(&marked("adder.ydr", ItemKind::Resource, Mark::Removed)));
}

#[test]
fn viewable_items_are_models_textures_and_images() {
    assert!(is_viewable(&item("adder.ydr", ItemKind::Resource)));
    assert!(is_viewable(&item("alpha", ItemKind::Texture)));
    assert!(is_viewable(&item("props.YTD", ItemKind::Resource)));
    assert!(is_viewable(&item("tex.dds", ItemKind::File)));
    assert!(is_viewable(&item("logo.png", ItemKind::File)));
    assert!(!is_viewable(&item("readme.txt", ItemKind::File)));
    assert!(!is_viewable(&item("folder", ItemKind::Dir)));
}

#[test]
fn text_files_are_told_by_extension_and_kind() {
    for name in ["a.xml", "A.META", "a.txt", "a.ini", "a.json", "a.ide", "a.ipl", "a.lua", "a.gxt2", "a.nametable"] {
        assert!(is_text_file(&item(name, ItemKind::File)), "{name}");
    }
    assert!(!is_text_file(&item("a.xml", ItemKind::Resource)));
    assert!(!is_text_file(&item("a.ydr", ItemKind::File)));
    assert!(!is_text_file(&item("noextension", ItemKind::File)));
    assert!(!is_text_file(&marked("a.xml", ItemKind::File, Mark::Removed)));
}

#[test]
fn a_cutscene_is_text_only_in_gta_four() {
    let cut = item("scene.cut", ItemKind::File);
    set_game_label("GTA V");
    assert!(!is_gta4_cutscene(&cut) && !is_text_file(&cut));
    assert!(is_meta_file(&cut));
    set_game_label("GTA IV");
    assert!(is_gta4_cutscene(&cut) && is_text_file(&cut));
    assert!(!is_meta_file(&cut));
    assert!(!is_gta4_cutscene(&item("scene.xml", ItemKind::File)));
}

#[test]
fn resources_of_gta_four_open_as_text_unless_there_is_more_to_see() {
    set_game_label("GTA IV");
    let text = |name| is_text_file(&item(name, ItemKind::Resource));
    assert!(text("head.wbs") && text("core.wpfl") && text("mesh.wnv"));
    assert!(!text("walk.wad"), "its animations are played");
    assert_eq!(file_types::edit(&item("walk.wad", ItemKind::Resource)), Edit::Text, "from the menu");
}

#[test]
fn some_extensions_are_text_only_in_gta_four() {
    // (Shader presets are text in GTA V as well.)
    for name in ["a.tune", "a.DCL", "a.cmb", "carrec1.rrr", "index.whm", "custom.rbs"] {
        set_game_label("GTA V");
        assert!(!is_text_file(&item(name, ItemKind::File)), "{name}");
        set_game_label("GTA IV");
        assert!(is_text_file(&item(name, ItemKind::File)), "{name}");
    }
}

#[test]
fn audio_data_has_xml_only_in_gta_five() {
    let rel = item("sounds.dat54.rel", ItemKind::File);
    set_game_label("GTA V Enhanced");
    assert!(is_meta_file(&rel));
    set_game_label("RDR2");
    assert!(!is_meta_file(&rel));
}

#[test]
fn metadata_files_are_files_resources_and_peds_that_are_not_removed() {
    assert!(is_meta_file(&item("a.ymap", ItemKind::Resource)));
    assert!(is_meta_file(&item("a.ymt", ItemKind::Ped)));
    assert!(is_meta_file(&item("a.pso", ItemKind::File)));
    assert!(!is_meta_file(&item("a.ymap", ItemKind::Dir)));
    assert!(!is_meta_file(&item("a.txt", ItemKind::File)));
    assert!(!is_meta_file(&marked("a.ymap", ItemKind::File, Mark::Removed)));
}

#[test]
fn double_clicking_opens_containers_hits_dictionaries_and_audio() {
    assert!(is_openable(&item("x", ItemKind::Dir)));
    assert!(is_openable(&item("x.rpf", ItemKind::Archive)));
    assert!(is_openable(&item("props.ytd", ItemKind::Resource)));
    assert!(is_openable(&item("sounds.awc", ItemKind::File)));
    assert!(is_openable(&Item { vpath: Some("a/b".into()), ..item("hit.txt", ItemKind::File) }));
    assert!(!is_openable(&item("props.ytd", ItemKind::File)));
    assert!(!is_openable(&item("sounds.awc", ItemKind::Resource)));
    assert!(!is_openable(&item("a.txt", ItemKind::File)));
}

#[test]
fn plugin_actions_apply_to_files_and_to_containers() {
    assert_eq!(plugin_target(&item("a.txt", ItemKind::File)), Some(false));
    assert_eq!(plugin_target(&item("a.ydr", ItemKind::Resource)), Some(false));
    assert_eq!(plugin_target(&item("a.ymt", ItemKind::Ped)), Some(false));
    assert_eq!(plugin_target(&item("d", ItemKind::Dir)), Some(true));
    assert_eq!(plugin_target(&item("a.rpf", ItemKind::Archive)), Some(true));
    assert_eq!(plugin_target(&item("alpha", ItemKind::Texture)), None);
    assert_eq!(plugin_target(&item("0001", ItemKind::Sound)), None);
    assert_eq!(plugin_target(&marked("a.txt", ItemKind::File, Mark::Removed)), None);
}

#[test]
fn without_plugins_the_menu_has_no_extra_entries() {
    assert_eq!(plugin_actions(&item("a.txt", ItemKind::File)).row_count(), 0);
    assert_eq!(plugin_actions(&item("alpha", ItemKind::Texture)).row_count(), 0);
}

#[test]
fn a_file_row_describes_a_plain_file() {
    set_game_label("GTA V");
    let row = file_row(&Item { size: 2048, ..item("readme.txt", ItemKind::File) });
    assert_eq!(row.name, "readme.txt");
    assert_eq!(
        (row.icon.as_str(), row.kind.as_str(), row.size.as_str(), row.info.as_str()),
        ("text", "Text", "2.0K", "")
    );
    assert!(row.can_edit_text && !row.can_open && !row.can_view && !row.is_meta);
    assert_eq!((row.mark, row.dim), (0, false));
}

#[test]
fn a_particle_file_has_an_editor_of_its_own_in_every_game_that_reads_its_effects() {
    let offers = |game: &str, name: &str, kind| {
        set_game_label(game);
        let row = file_row(&item(name, kind));
        (row.can_edit_particles, row.can_open, row.can_edit_text)
    };
    assert_eq!(offers("RDR2", "core.ypt", ItemKind::Resource), (true, false, false));
    assert_eq!(offers("RDR2", "core.ypt", ItemKind::File), (true, false, false));
    assert_eq!(offers("RDR2", "a.ytd", ItemKind::Resource), (false, true, false));
    // Here a double-click still shows the textures it holds.
    assert_eq!(offers("GTA V", "core.ypt", ItemKind::Resource), (true, true, false));
    assert!(!navigate::opens_effects(&item("core.ypt", ItemKind::Resource)));
    assert_eq!(offers("GTA IV", "gta_core.wpfl", ItemKind::File), (true, false, true));
    assert_eq!(offers("GTA VI", "core.#pt", ItemKind::Resource), (true, false, false));
    assert_eq!(offers("GTA V", "gta_core.wpfl", ItemKind::File), (false, false, false));
    set_game_label("GTA V");
}

#[test]
fn a_file_row_of_a_model_can_be_viewed_and_exported() {
    let row = file_row(&Item { size: 10, ..item("adder.ydr", ItemKind::Resource) });
    assert!(row.can_view);
    assert_eq!((row.icon.as_str(), row.kind.as_str(), row.size.as_str()), ("model", "Model", "10B"));
}

#[test]
fn a_file_row_of_a_container_has_no_size_unless_it_has_one() {
    assert_eq!(file_row(&item("data", ItemKind::Dir)).size, "");
    assert!(file_row(&item("data", ItemKind::Dir)).can_open);
    assert_eq!(file_row(&Item { size: 1536, ..item("a.rpf", ItemKind::Archive) }).size, "1.5K");
}

#[test]
fn a_file_row_shows_the_mark_with_the_info() {
    let removed = file_row(&marked("gone.bin", ItemKind::File, Mark::Removed));
    assert!(removed.dim);
    assert_eq!((removed.mark, removed.info.as_str()), (4, "removed"));
    let both = file_row(&Item { info: "v13".into(), ..marked("a.ytd", ItemKind::Resource, Mark::Changed) });
    assert_eq!(both.info, "changed · v13");
    let hit = file_row(&Item {
        info: "name".into(),
        vpath: Some("x/y.rpf/a.ytd".into()),
        ..marked("a.ytd", ItemKind::Resource, Mark::Added)
    });
    assert_eq!(hit.info, "name");
}

#[test]
fn a_search_hit_shows_where_it_is() {
    let hit = Item { vpath: Some("common.rpf/data/a.txt".into()), ..item("a.txt", ItemKind::File) };
    assert_eq!(file_row(&hit).kind, "common.rpf/data");
    let history = Item { detail: Some("mods/x64a.rpf".into()), ..hit };
    assert_eq!(file_row(&history).kind, "mods/x64a.rpf");
}

#[test]
fn breadcrumbs_lead_from_the_game_to_the_folder() {
    set_game_label("RDR2");
    let labels = |v: &str| crumbs(v).iter().map(|c| (c.label.to_string(), c.path.to_string())).collect::<Vec<_>>();
    assert_eq!(labels(""), [("RDR2".to_owned(), String::new())]);
    assert_eq!(
        labels("a.rpf/b"),
        [("RDR2".into(), "".into()), ("a.rpf".into(), "a.rpf".into()), ("b".into(), "a.rpf/b".into())]
    );
}

#[test]
fn special_places_have_one_breadcrumb() {
    set_game_label("GTA V");
    let last = |v: &str| crumbs(v).last().map(|c| (c.label.to_string(), c.path.to_string())).unwrap();
    assert_eq!(last("?adder"), ("Search: adder".into(), "?adder".into()));
    assert_eq!(last("!mods"), ("Mod changes".into(), "!mods".into()));
    assert_eq!(last("!history"), ("History".into(), "!history".into()));
    assert_eq!(crumbs("!history").len(), 2);
}

#[test]
fn deep_paths_keep_the_root_and_the_last_levels() {
    set_game_label("GTA V");
    let c = crumbs("a/b/c/d/e/f/g/h");
    let labels: Vec<_> = c.iter().map(|c| c.label.to_string()).collect();
    assert_eq!(labels, ["GTA V", "…", "d", "e", "f", "g", "h"]);
    assert_eq!(c[1].path, "a/b/c");
    assert_eq!(crumbs("a/b/c/d/e/f").len(), 7, "a path just short enough is shown whole");
    assert_eq!(crumbs("a/b/c/d/e/f/g").len(), 7);
}

#[test]
fn the_list_heading_is_the_folder_name_or_what_the_list_shows() {
    set_game_label("GTA V Enhanced");
    let title = |vpath: &str, location| location_title(&listing(vpath, location, Vec::new()));
    let disk = || Location::Disk(PathBuf::new());
    assert_eq!(title("", disk()), "GTA V Enhanced");
    assert_eq!(title("a/b.rpf", disk()), "b.rpf");
    assert_eq!(title("?x", Location::Search { query: "x".into(), summary: String::new() }), "Search: x");
    assert_eq!(title("!mods", Location::Changes { summary: String::new() }), "Mod changes");
    assert_eq!(title("!history", Location::History), "History");
}

#[test]
fn the_game_label_is_what_browsing_set() {
    set_game_label("GTA VI");
    assert_eq!(game_label(), "GTA VI");
}
