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

/// Two vehicles in the game's `archive`; its copy in the mods folder has other values and one vehicle more.
fn game_with_a_copy_of(archive: &str) -> Game {
    let game = Game::new();
    game.put("GTA5.exe", b"");
    let fill = |cars: &[&str], class: &str, mass: &str, bone: &str| {
        let items: String = cars
            .iter()
            .map(|n| {
                format!(
                    "<Item><modelName>{n}</modelName><handlingId>ZZ</handlingId><vehicleClass>{class}</vehicleClass></Item>"
                )
            })
            .collect();
        let vehicles = format!(
            "<CVehicleModelInfo__InitDataList><InitDatas>{items}</InitDatas></CVehicleModelInfo__InitDataList>"
        );
        let handling = format!(
            "<CHandlingDataMgr><HandlingData><Item type=\"CHandlingData\"><handlingName>ZZ</handlingName>\
             <fMass value=\"{mass}\" /></Item></HandlingData></CHandlingDataMgr>"
        );
        let carcols = CARCOLS.replace(">bonnet<", &format!(">{bone}<"));
        let models: Vec<String> = cars.iter().map(|n| format!("{n}.yft")).collect();
        let models: Vec<(&str, &[u8])> = models.iter().map(|n| (n.as_str(), class.as_bytes())).collect();
        build(
            &[
                ("vehicles.meta", vehicles.as_bytes()),
                ("handling.meta", handling.as_bytes()),
                ("carcols.meta", carcols.as_bytes()),
            ],
            &[("vehicles.rpf", build(&models, &[])), ("sultan_mods.rpf", mods_archive(&["sultan_hood_1.yft"]))],
        )
    };
    game.put(archive, &fill(&["zz_a", "zz_b"], "VC_OWN", "1000.0", "bonnet"));
    game.put(&format!("mods/{archive}"), &fill(&["zz_a", "zz_b", "zz_c"], "VC_MODDED", "2000.0", "boot"));
    game
}

#[test]
fn a_copy_in_the_mods_folder_is_read_in_the_place_of_the_games_archive() {
    for archive in ["update/update.rpf", "x64e.rpf", "common.rpf"] {
        let game = game_with_a_copy_of(archive);
        let read = || {
            let list = assets::catalogue(Category::Vehicles, &game.root, None);
            let cars: Vec<(String, String)> = list
                .iter()
                .map(|a| (a.name.clone(), format!("{:?}", a.stats.iter().find(|s| s.0 == "mass"))))
                .collect();
            let bone = mod_parts(&game.root, None, "sultan")[0].bone.clone().unwrap();
            (list, cars, bone)
        };
        let (list, cars, bone) = read();
        assert_eq!(cars.len(), 3);
        assert!(cars.iter().all(|c| c.1.contains("2000")), "{archive}: {cars:?}");
        assert_eq!(bone, "boot");

        // The model opened from the list is the mod's, and marked as changed.
        let mods = assets::modded::Mods::read(&game.root, None);
        for asset in &list {
            let path = format!("{archive}/vehicles.rpf/{}.yft", asset.name);
            assert_eq!(asset.model_path, Some(path), "listed by its path in the game");
            assert!(asset.older_models.is_empty() && !asset.meta_path.contains("mods/"));
            let node = rage_mods::resolve(&game.root, asset.model_path.as_deref().unwrap(), None).unwrap();
            assert_eq!(node.1, rage_mods::Origin::Mods);
            let rage_rpf::vfs::Node::ArchiveFile(rpf, id) = node.0 else { panic!("no file") };
            assert_eq!(rpf.read(id).unwrap(), b"VC_MODDED");
            assert!(mods.changed(asset).is_some(), "{}", asset.name);
        }

        let part = &mod_parts(&game.root, None, "sultan")[0];
        assert_eq!(part.vpath, format!("{archive}/sultan_mods.rpf/sultan_hood_1.yft"));

        // Without the mod the game's own values are back, in the same run of the program.
        std::fs::remove_dir_all(game.root.join("mods")).unwrap();
        let (_, cars, bone) = read();
        assert!(cars.len() == 2 && cars.iter().all(|c| c.1.contains("1000")), "{archive}: {cars:?}");
        assert_eq!(bone, "bonnet");
    }
}
