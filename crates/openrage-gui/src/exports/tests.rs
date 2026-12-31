use slint::Model;

use super::*;
use crate::util::test_support::*;

fn disk() -> Listing {
    listing("x64", Location::Disk(PathBuf::from("/game/x64")), Vec::new())
}

fn exports(name: &str, kind: ItemKind) -> Vec<Format> {
    of(&disk(), &item(name, kind))
}

#[test]
fn texture_dictionaries_export_to_pictures_and_openformats() {
    assert_eq!(exports("props.ytd", ItemKind::Resource), [Format::Png, Format::Dds, Format::OpenFormats]);
    assert_eq!(exports("props.wtd", ItemKind::Resource), [Format::Png, Format::Dds, Format::OpenFormats]);
}

#[test]
fn models_export_to_gltf_obj_and_openformats() {
    for name in ["adder.ydr", "adder.yft", "peds.ydd"] {
        assert_eq!(exports(name, ItemKind::Resource), [Format::Gltf, Format::Obj, Format::OpenFormats], "{name}");
    }
    assert_eq!(exports("car.wdr", ItemKind::Resource), [Format::Gltf, Format::Obj, Format::OpenFormats]);
    for name in ["car.wbn", "door.#dr", "Car.#FT"] {
        assert_eq!(exports(name, ItemKind::Resource), [Format::Gltf, Format::Obj], "{name}");
    }
    assert_eq!(exports("player_zero", ItemKind::Ped), [Format::Gltf]);
}

#[test]
fn metadata_text_tables_and_movies_have_their_format() {
    assert_eq!(exports("map.ymap", ItemKind::Resource), [Format::Xml]);
    assert_eq!(exports("global.gxt2", ItemKind::File), [Format::Text]);
    assert_eq!(exports("hud.gfx", ItemKind::File), [Format::Swf]);
    assert_eq!(exports("readme.txt", ItemKind::File), []);
}

#[test]
fn collisions_have_xml_where_it_can_be_put_back() {
    for (game, xml) in [("GTA V", true), ("GTA V Enhanced", true), ("RDR2", true), ("GTA IV", false)] {
        crate::navigate::set_game_label(game);
        assert_eq!(exports("wall.ybn", ItemKind::Resource).contains(&Format::Xml), xml, "{game}");
    }
    crate::navigate::set_game_label("GTA V");
}

#[test]
fn audio_containers_export_to_openformats_and_wav() {
    assert_eq!(exports("boar_near.awc", ItemKind::File), [Format::Wav, Format::OpenFormats]);
}

#[test]
fn folders_removed_files_and_container_entries_have_none() {
    assert_eq!(exports("levels", ItemKind::Dir), []);
    assert_eq!(exports("dlc.rpf", ItemKind::Archive), []);
    let removed = Item { mark: Some(Mark::Removed), ..item("adder.ydr", ItemKind::Resource) };
    assert_eq!(of(&disk(), &removed), []);
    let history = listing("", Location::History, Vec::new());
    assert_eq!(of(&history, &item("map.ymap", ItemKind::Resource)), []);
}

#[test]
fn a_menu_entry_leads_back_to_its_format() {
    let l = disk();
    let entries: Vec<String> =
        export_actions(&l, &item("adder.ydr", ItemKind::Resource)).iter().map(|e| e.to_string()).collect();
    let formats: Vec<Option<Format>> = entries.iter().map(|e| format_of(e, "export")).collect();
    assert_eq!(formats, [Some(Format::Gltf), Some(Format::Obj), Some(Format::OpenFormats)]);
    assert_eq!((format_of("extract", "export"), format_of("export:xml", "import")), (None, None));
}

#[test]
fn every_menu_entry_has_a_title() {
    let titles = include_str!("../../../openrage-ui/ui/windows/export_names.slint");
    for f in Format::ALL {
        assert!(titles.contains(&format!("action == \"export:{}\"", f.key())), "{f:?}");
        assert!(titles.contains(&format!("format == \"{}\"", f.key())), "{f:?} of a folder");
        // Textures and sounds are replaced in the opened file.
        if !matches!(f, Format::Png | Format::Dds | Format::Wav) {
            assert!(titles.contains(&format!("action == \"import:{}\"", f.key())), "import of {f:?}");
        }
    }
}

#[test]
fn an_import_is_offered_where_it_can_be_written() {
    let imports = |game: &str, l: &Listing, name: &str, kind| {
        crate::navigate::set_game_label(game);
        imports_of(l, &item(name, kind))
    };
    let s = game_folder();
    install_app(Some(&game_path(&s)));
    open_listing(&game_path(&s), "common.rpf");
    let archive = with_app(|a| a.listing.take()).expect("an archive");
    use ItemKind::{File, Resource};
    assert_eq!(imports("GTA V", &archive, "a.ydr", Resource), [Format::Gltf, Format::Obj, Format::OpenFormats]);
    assert_eq!(imports("GTA V", &archive, "a.ybn", Resource), [Format::Gltf, Format::Obj, Format::Xml]);
    assert_eq!(imports("GTA V", &disk(), "a.ydr", Resource), [], "a model goes into an archive");
    assert_eq!(imports("GTA V", &archive, "a.gfx", File), [Format::Swf]);
    assert_eq!(imports("GTA V", &disk(), "a.ymt", File), [Format::Xml]);
    assert_eq!(imports("GTA V", &archive, "a.awc", File), [Format::Wav, Format::OpenFormats]);
    assert_eq!(imports("GTA V", &disk(), "a.awc", File), [], "sounds go into an archive");
    for (game, name) in [("GTA IV", "bank"), ("RDR2", "a.awc"), ("GTA VI", "a.awc")] {
        assert_eq!(imports(game, &archive, name, File), [Format::Wav], "{game}");
    }
    assert_eq!(imports("GTA VI", &archive, "a.#dr", Resource), [Format::Obj]);
    assert_eq!(imports("GTA VI", &archive, "a.#map", Resource), [Format::Xml]);
    crate::navigate::set_game_label("GTA V");
}

#[test]
fn every_kind_of_texture_exports_to_png_and_dds() {
    for (name, kind) in [
        ("props.wtd", ItemKind::Resource),
        ("props.#td", ItemKind::Resource),
        ("core.ypt", ItemKind::Resource),
        ("logo.dds", ItemKind::File),
    ] {
        let exports = exports(name, kind);
        assert!(exports.starts_with(&[Format::Png, Format::Dds]), "{name}: {exports:?}");
    }
    assert_eq!(exports("photo.png", ItemKind::File), [], "a picture is not a texture of the game");
}

#[test]
fn a_texture_of_an_opened_dictionary_exports_to_png_and_dds() {
    let s = game_folder();
    install_app(Some(&game_path(&s)));
    open_listing(&game_path(&s), "common.rpf/textures/test.ytd");
    with_app(|a| {
        let listing = a.listing.as_ref().expect("the dictionary");
        assert!(matches!(listing.location, Location::Textures { .. }));
        for item in &listing.items {
            assert_eq!(of(listing, item), [Format::Png, Format::Dds], "{}", item.name);
        }
    });
}

/// The files of GTA IV and GTA V have openFormats, both ways; those of the other games do not.
#[test]
fn openformats_are_offered_for_gta4_and_gta5() {
    let s = game_folder();
    install_app(Some(&game_path(&s)));
    open_listing(&game_path(&s), "common.rpf");
    let archive = with_app(|a| a.listing.take()).expect("an archive");
    for (game, names, there) in [
        ("GTA IV", ["a.wdr", "a.wdd", "a.wft", "a.wtd"], true),
        ("GTA V", ["a.ydr", "a.ydd", "a.yft", "a.ytd"], true),
        ("RDR2", ["a.ydr", "a.ydd", "a.yft", "a.ytd"], false),
        ("GTA VI", ["a.#dr", "a.#dd", "a.#ft", "a.#td"], false),
    ] {
        crate::navigate::set_game_label(game);
        for name in names {
            let it = item(name, ItemKind::Resource);
            let offered = [of(&archive, &it), imports_of(&archive, &it)].map(|f| f.contains(&Format::OpenFormats));
            assert_eq!(offered, [there; 2], "{game}: {name}");
        }
        // Sounds have this form in GTA V only.
        let sounds = of(&archive, &item("a.awc", ItemKind::File)).contains(&Format::OpenFormats);
        assert_eq!(sounds, game == "GTA V", "{game}");
    }
    crate::navigate::set_game_label("GTA V");
}
