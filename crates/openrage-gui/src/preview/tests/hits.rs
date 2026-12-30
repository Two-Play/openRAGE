//! A file selected as a search hit shows what the same file shows when it is selected in its folder.

use super::hit_support::{as_hit, game, in_folder, tagged};
use super::support::{listing, value};
use crate::browser::{ItemKind, Location};
use crate::preview::*;
use crate::test_env::main_window;
use crate::util::kv;
use crate::with_app;

/// The file shows the same as a hit as in its folder, with the Mods view off and on, however it matched.
fn same_as_in_folder(vpath: &str) {
    let (_scratch, game) = game();
    for overlay in [false, true] {
        let folder = in_folder(&game, vpath, overlay);
        for reason in ["name", "hash", "text"] {
            assert_eq!(as_hit(&game, vpath, overlay, reason, "needle"), folder, "{vpath}, overlay {overlay}, {reason}");
        }
    }
}

#[test]
fn a_loose_text_file_is_the_same() {
    same_as_in_folder("readme.txt");
    same_as_in_folder("sub/loose.txt");
}

#[test]
fn a_text_file_in_an_archive_is_the_same() {
    same_as_in_folder("common.rpf/data/hello.txt");
}

#[test]
fn metadata_and_a_text_table_are_the_same() {
    same_as_in_folder("common.rpf/data/config.xml");
    same_as_in_folder("common.rpf/data/names.nametable");
}

#[test]
fn a_binary_file_is_the_same() {
    same_as_in_folder("common.rpf/data/blob.bin");
}

#[test]
fn a_texture_dictionary_shows_its_textures_as_a_hit_too() {
    let (_scratch, game) = game();
    let hit = as_hit(&game, "common.rpf/textures/test.ytd", false, "name", "test");
    let (width, _, _) = hit.image.as_ref().expect("a texture sheet");
    assert!(*width > 0);
    assert_eq!(value(&hit.meta, "Textures"), Some("2"));
    assert_eq!(value(&hit.meta, "Contains"), Some("alpha, beta"));
    same_as_in_folder("common.rpf/textures/test.ytd");
}

#[test]
fn a_sound_container_opens_the_same_preview() {
    same_as_in_folder("common.rpf/sounds.awc");
}

#[test]
fn a_nested_archive_shows_its_facts() {
    let (_scratch, game) = game();
    let hit = as_hit(&game, "common.rpf/inner.rpf", false, "name", "inner");
    assert_eq!(value(&hit.meta, "Format"), Some("RPF7"));
    same_as_in_folder("common.rpf/inner.rpf");
}

#[test]
fn an_archive_on_disk_shows_its_facts() {
    let (_scratch, game) = game();
    assert_eq!(value(&as_hit(&game, "common.rpf", false, "name", "common").meta, "Files"), Some("5"));
    same_as_in_folder("common.rpf");
}

#[test]
fn files_in_a_nested_archive_are_the_same() {
    same_as_in_folder("common.rpf/inner.rpf/deep/note.txt");
    same_as_in_folder("common.rpf/inner.rpf/deep/tex.ytd");
    let (_scratch, game) = game();
    assert!(as_hit(&game, "common.rpf/inner.rpf/deep/tex.ytd", false, "name", "tex").image.is_some());
}

#[test]
fn folders_are_the_same() {
    same_as_in_folder("sub");
    same_as_in_folder("common.rpf/data");
    same_as_in_folder("common.rpf/inner.rpf/deep");
}

#[test]
fn a_replaced_file_shows_the_mod_with_the_mods_view_on_and_the_original_with_it_off() {
    let (_scratch, game) = game();
    assert_eq!(as_hit(&game, "readme.txt", true, "name", "readme").body, "modded readme needle\n");
    assert_eq!(as_hit(&game, "readme.txt", false, "name", "readme").body, "loose readme needle\n");
    let inside = "common.rpf/data/hello.txt";
    assert_eq!(as_hit(&game, inside, true, "name", "hello").body, "modded hello needle\n");
    assert_eq!(as_hit(&game, inside, false, "name", "hello").body, "hello needle\n");
}

#[test]
fn a_replaced_file_shows_the_mod_in_its_folder_too() {
    let (_scratch, game) = game();
    assert_eq!(in_folder(&game, "readme.txt", true).body, "modded readme needle\n");
    assert_eq!(in_folder(&game, "readme.txt", false).body, "loose readme needle\n");
    // The archive's facts come from the one in mods as well.
    let original = in_folder(&game, "common.rpf", false);
    assert_eq!(value(&original.meta, "Files"), Some("5"));
    assert_eq!(in_folder(&game, "common.rpf", true), as_hit(&game, "common.rpf", true, "name", "common"));
}

#[test]
fn a_file_only_the_mods_folder_has_shows_its_content() {
    let (scratch, game) = game();
    scratch.write("game/mods/added.txt", b"only in mods\n");
    assert_eq!(in_folder(&game, "added.txt", true).body, "only in mods\n");
    assert_eq!(as_hit(&game, "added.txt", true, "name", "added").body, "only in mods\n");
}

#[test]
fn a_text_hit_names_the_matching_line_and_keeps_the_rest_of_the_preview() {
    let (_scratch, game) = game();
    let hit = tagged(&game, "common.rpf/data/hello.txt", "text");
    let l = listing("?needle", Location::Search { query: "needle".into(), summary: String::new() }, vec![hit.clone()]);
    let source = preview_source(&l, &hit, 0, &Some(game.clone()), false).expect("a source");
    let (meta, body, image) = load_preview(source, None);
    assert_eq!(meta, vec![kv("Match", "hello needle")]);
    assert_eq!(body, "hello needle\n");
    assert!(image.is_none());
}

#[test]
fn the_matching_line_comes_from_the_file_the_mods_view_shows() {
    let (_scratch, game) = game();
    let hit = tagged(&game, "readme.txt", "text");
    let l = listing("?needle", Location::Search { query: "needle".into(), summary: String::new() }, vec![hit.clone()]);
    let source = preview_source(&l, &hit, 0, &Some(game.clone()), true).expect("a source");
    assert_eq!(load_preview(source, None).0, vec![kv("Match", "modded readme needle")]);
}

#[test]
fn a_hit_in_a_folder_the_mods_folder_lacks_falls_back_to_its_path() {
    let (_scratch, game) = game();
    let found = resolve_job_source(
        PreviewSource::Virtual { game_dir: game, vpath: "nowhere/x.txt".into(), query: None, overlay: false },
        &None,
    );
    assert!(found.item.is_none());
    assert!(matches!(found.source, PreviewSource::Virtual { .. }));
}

#[test]
fn a_hit_resolves_to_the_source_its_folder_gives() {
    let (_scratch, game) = game();
    let at = |vpath: &str| {
        let virt = PreviewSource::Virtual { game_dir: game.clone(), vpath: vpath.into(), query: None, overlay: false };
        resolve_job_source(virt, &None)
    };
    assert!(matches!(at("common.rpf/data/hello.txt").source, PreviewSource::Entry(..)));
    assert!(matches!(at("common.rpf/inner.rpf/deep/note.txt").source, PreviewSource::Entry(..)));
    assert!(matches!(at("readme.txt").source, PreviewSource::DiskFile(_)));
    assert!(matches!(at("common.rpf").source, PreviewSource::DiskArchive(_)));
    assert!(matches!(at("sub").source, PreviewSource::Virtual { .. }));
    assert_eq!(at("sub").item.map(|i| i.kind), Some(ItemKind::Dir));
}

#[test]
fn what_the_folder_says_a_file_is_decides_its_kind_in_the_list() {
    let hit = HitJob { item: tagged_item("a.ymt", ItemKind::Resource), search: true };
    let ped = tagged_item("a.ymt", ItemKind::Ped);
    let panel = hit.panel_item(Some(ped));
    assert_eq!(panel.kind, ItemKind::Ped);
    assert!(matches!(special_preview(&panel, None), Some(SpecialPreview::Model)));
    // Without the folder's word the tag stays, and the reason a file matched is not a detail of it.
    let unknown = hit.panel_item(None);
    assert_eq!((unknown.kind, unknown.info.as_str()), (ItemKind::Resource, ""));
}

fn tagged_item(name: &str, kind: ItemKind) -> crate::browser::Item {
    let mut it = super::support::item(name, kind);
    it.info = "name".into();
    it.vpath = Some(format!("x.rpf/{name}"));
    it
}

#[test]
fn the_details_of_a_hit_are_the_files_own() {
    let hit = HitJob { item: tagged_item("a.ydr", ItemKind::Resource), search: true };
    let mut found = tagged_item("a.ydr", ItemKind::Resource);
    found.info = "v171".into();
    assert_eq!(value(&selection_info(&hit.panel_item(Some(found)), false), "Version"), Some("v171"));
    // A change keeps what says how it changed.
    let change = HitJob { item: tagged_item("a.ydr", ItemKind::File), search: false };
    assert_eq!(change.panel_item(Some(tagged_item("a.ydr", ItemKind::File))).info, "name");
}

#[test]
fn selecting_a_hit_shows_what_the_file_is_not_why_it_matched() {
    let ui = main_window();
    let (_scratch, game) = game();
    let hit = tagged(&game, "readme.txt", "name");
    with_app(|a| {
        a.game_dir = Some(game.clone());
        a.listing =
            Some(listing("?readme", Location::Search { query: "readme".into(), summary: String::new() }, vec![hit]));
        a.visible = vec![0];
    });
    select_row(&ui, 0);
    let rows = ui.get_info_rows();
    let keys: Vec<String> = (0..slint::Model::row_count(&rows))
        .filter_map(|i| slint::Model::row_data(&rows, i))
        .map(|r| r.key.to_string())
        .collect();
    assert_eq!(keys, ["Type", "Size"]);
    assert!(ui.get_preview_loading());
    assert_eq!(ui.get_info_path(), "readme.txt");
}
