use openrage_app::assets::{self, Category};
use openrage_app::vehicle_mods::{ModPart, mod_parts};

use crate::support::{Game, build};

const CARCOLS: &str = "<CVehicleModelInfoVarGlobal><Kits><Item><visibleMods>\
    <Item><modelName>sultan_hood_1</modelName><type>VMT_BONNET</type><bone>bonnet</bone></Item>\
    <Item><modelName>sultan_wing_1</modelName><type>VMT_SPOILER</type><bone>boot</bone></Item>\
    </visibleMods></Item></Kits></CVehicleModelInfoVarGlobal>";

fn mods_archive(parts: &[&str]) -> Vec<u8> {
    let files: Vec<(&str, &[u8])> = parts.iter().map(|p| (*p, &b"fragment"[..])).collect();
    build(&files, &[])
}

#[test]
fn a_vehicles_mod_parts_are_found_with_the_bone_and_kind_carcols_gives() {
    let game = Game::new();
    let mods = mods_archive(&["sultan_hood_1.yft", "sultan_wing_1.yft", "sultan_plain.yft"]);
    let outer =
        build(&[("data/carcols.meta", CARCOLS.as_bytes()), ("other/readme.txt", b"x")], &[("sultan_mods.rpf", mods)]);
    game.put("x64.rpf", &outer);
    let parts = mod_parts(&game.root, None, "Sultan");
    let summary: Vec<(&str, Option<&str>, Option<&str>)> =
        parts.iter().map(|p| (p.name.as_str(), p.bone.as_deref(), p.kind.as_deref())).collect();
    assert_eq!(
        summary,
        [
            ("sultan_hood_1", Some("bonnet"), Some("VMT_BONNET")),
            ("sultan_plain", None, None),
            ("sultan_wing_1", Some("boot"), Some("VMT_SPOILER")),
        ]
    );
    assert_eq!(parts[0].vpath, "x64.rpf/sultan_mods.rpf/sultan_hood_1.yft");
    assert!(mod_parts(&game.root, None, "adder").is_empty());
}

#[test]
fn an_update_replaces_the_part_of_the_base_game() {
    let game = Game::new();
    let base = build(&[], &[("sultan_mods.rpf", mods_archive(&["sultan_hood_1.yft"]))]);
    let update = build(&[], &[("sultan_mods.rpf", mods_archive(&["sultan_hood_1.yft", "sultan_bumper.yft"]))]);
    game.put("x64.rpf", &base);
    game.put("update/update.rpf", &update);
    let parts: Vec<ModPart> = mod_parts(&game.root, None, "sultan");
    let paths: Vec<(&str, &str)> = parts.iter().map(|p| (p.name.as_str(), p.vpath.as_str())).collect();
    assert_eq!(
        paths,
        [
            ("sultan_bumper", "update/update.rpf/sultan_mods.rpf/sultan_bumper.yft"),
            ("sultan_hood_1", "update/update.rpf/sultan_mods.rpf/sultan_hood_1.yft"),
        ]
    );
}

#[test]
fn only_yft_files_in_a_mods_archive_are_parts() {
    let game = Game::new();
    let mods = build(&[("sultan_hood_1.yft", b"x"), ("sultan_hood_1.ytd", b"x"), ("sultan_hood_1+hi.yft", b"x")], &[]);
    game.put("x64.rpf", &build(&[("sultan_hood_1.yft", b"outside a mods archive")], &[("sultan_mods.rpf", mods)]));
    let names: Vec<String> = mod_parts(&game.root, None, "sultan").into_iter().map(|p| p.name).collect();
    assert_eq!(names, ["sultan_hood_1", "sultan_hood_1+hi"]);
}

#[test]
fn the_vehicles_of_a_pack_only_the_mods_folder_has_are_marked() {
    let game = Game::new();
    game.put("GTA5.exe", b"");
    let meta = |names: &[&str], handling: &str| {
        let items: String = names
            .iter()
            .map(|n| format!("<Item><modelName>{n}</modelName><handlingId>{handling}</handlingId></Item>"))
            .collect();
        format!("<CVehicleModelInfo__InitDataList><InitDatas>{items}</InitDatas></CVehicleModelInfo__InitDataList>")
    };
    let own = meta(&["zz_old", "zz_both"], "OWN");
    let cars = |names: &[&str]| build(&names.iter().map(|n| (*n, &b"x"[..])).collect::<Vec<_>>(), &[]);
    game.put(
        "update/update.rpf",
        &build(&[("vehicles.meta", own.as_bytes())], &[("vehicles.rpf", cars(&["zz_old.yft", "zz_both.yft"]))]),
    );
    let pack = "mods/update/x64/dlcpacks/zz/dlc.rpf";
    let added = meta(&["zz_new", "zz_both"], "MOD");
    game.put(
        pack,
        &build(&[("vehicles.meta", added.as_bytes())], &[("vehicles.rpf", cars(&["zz_new.yft", "zz_both.yft"]))]),
    );

    let mods = assets::modded::Mods::read(&game.root, None);
    let list = assets::catalogue(Category::Vehicles, &game.root, None);
    let found: Vec<(&str, Option<&str>, bool)> =
        list.iter().map(|a| (a.name.as_str(), a.dlc(), mods.changed(a).is_some())).collect();
    assert_eq!(found, [("zz_both", Some("zz"), true), ("zz_new", Some("zz"), true), ("zz_old", None, false)]);
    for asset in &list[..2] {
        let path = asset.model_path.as_deref().unwrap();
        assert_eq!(path, format!("{pack}/vehicles.rpf/{}.yft", asset.name));
        assert!(rage_mods::resolve(&game.root, path, None).is_ok(), "{path} opens");
    }

    std::fs::remove_dir_all(game.root.join("mods")).unwrap();
    let mods = assets::modded::Mods::read(&game.root, None);
    let list = assets::catalogue(Category::Vehicles, &game.root, None);
    assert!(list.len() == 2 && list.iter().all(|a| a.dlc().is_none() && mods.changed(a).is_none()));
}
