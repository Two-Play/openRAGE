//! New DLC packs: sorting the files, the manifests, dlclist.xml and undo.

mod common;

use common::Scratch;
use openrage_app::dlc_pack::{
    Destination, Kind, Spec, add_to_list, check_name, content_xml, create, plan, read_list, setup2_xml,
};
use openrage_app::journal::Journal;
use rage_rpf::{ArchiveWriter, Rpf7};

const LIST: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<SMandatoryPacksData>\n\t<Paths>\n\t\t<Item>dlcpacks:/mpluxe/</Item>\n\t</Paths>\t\n</SMandatoryPacksData>\n";

/// A GTA V folder whose update.rpf has a dlclist.xml.
fn game(s: &Scratch) -> std::path::PathBuf {
    let mut w = ArchiveWriter::new();
    w.add_file("common/data/dlclist.xml", LIST.as_bytes().to_vec()).unwrap();
    s.write("game/update/update.rpf", &w.build().unwrap());
    std::fs::create_dir_all(s.join("game/update/x64/dlcpacks/mpluxe")).unwrap();
    s.join("game")
}

fn vehicle_source(s: &Scratch) -> std::path::PathBuf {
    s.write("src/data/vehicles.meta", b"<CVehicleModelInfo__InitDataList />");
    s.write("src/data/handling.meta", b"<CHandlingDataMgr />");
    s.write("src/data/carcols.meta", b"<CVehicleModelInfoVarGlobal />");
    s.write("src/stream/mycar.yft", b"model");
    s.write("src/stream/mycar.ytd", b"textures");
    s.write("src/readme.txt", b"by me");
    s.join("src")
}

fn read(rpf: &Rpf7, path: &str) -> Vec<u8> {
    let mut id = 0;
    for part in path.split('/') {
        id = rpf.find_child(id, part).unwrap_or_else(|| panic!("{path} missing"));
    }
    rpf.read(id).unwrap()
}

#[test]
fn names_are_lowercase_identifiers() {
    for ok in ["mycars", "a", "pack_2"] {
        check_name(ok).unwrap();
    }
    for (bad, why) in [
        ("", "needs a name"),
        ("MyCars", "starts with a lowercase letter"),
        ("2fast", "starts with a lowercase letter"),
        ("my-cars", "not '-'"),
        (&"a".repeat(33), "at most 32"),
    ] {
        let err = check_name(bad).unwrap_err().to_string();
        assert!(err.contains(why), "{bad}: {err}");
    }
}

#[test]
fn vehicle_files_go_where_the_games_packs_keep_them() {
    let s = Scratch::new("dlc-plan");
    let mut spec = Spec::new("mycars", Kind::Vehicles);
    spec.source = Some(vehicle_source(&s));
    let plan = plan(&spec).unwrap();
    let dests: Vec<&str> = plan.files.iter().map(|(_, d)| d.as_str()).collect();
    assert_eq!(
        dests,
        [
            "common/data/carcols.meta",
            "common/data/handling.meta",
            "common/data/levels/gta5/vehicles.meta",
            "x64/levels/gta5/vehicles/mycars.rpf/mycar.yft",
            "x64/levels/gta5/vehicles/mycars.rpf/mycar.ytd",
        ]
    );
    assert_eq!(
        plan.data_files.iter().map(|d| d.file_type).collect::<Vec<_>>(),
        ["CARCOLS_FILE", "HANDLING_FILE", "VEHICLE_METADATA_FILE", "RPF_FILE"]
    );
    assert_eq!(plan.warnings, ["readme.txt is left out: OpenRAGE does not know where it belongs in a vehicles pack"]);
}

#[test]
fn a_pack_needs_files_of_its_kind() {
    let s = Scratch::new("dlc-plan-empty");
    s.write("src/readme.txt", b"x");
    let mut spec = Spec::new("p", Kind::Stream);
    assert!(plan(&spec).unwrap_err().to_string().contains("needs a folder"));
    spec.source = Some(s.join("src"));
    assert!(plan(&spec).unwrap_err().to_string().contains("has no files that go into a stream pack"));
    s.write("src/a/x.ydr", b"1");
    s.write("src/b/x.ydr", b"2");
    assert!(plan(&spec).unwrap_err().to_string().contains("would both become"));
    let mut empty = Spec::new("p", Kind::Empty);
    empty.source = Some(s.join("src"));
    assert!(plan(&empty).unwrap_err().to_string().contains("takes no folder"));
}

#[test]
fn the_manifests_name_the_device_change_set_and_files() {
    let s = Scratch::new("dlc-xml");
    let mut spec = Spec::new("mycars", Kind::Vehicles);
    spec.source = Some(vehicle_source(&s));
    spec.order = 42;
    let setup = setup2_xml(&spec);
    for part in [
        "<deviceName>dlc_mycars</deviceName>",
        "<nameHash>mycars</nameHash>",
        "<Item>MYCARS_AUTOGEN</Item>",
        "<type>EXTRACONTENT_COMPAT_PACK</type>",
        "<order value=\"42\" />",
    ] {
        assert!(setup.contains(part), "{part} missing in\n{setup}");
    }
    let content = content_xml(&spec, &plan(&spec).unwrap().data_files);
    for part in [
        "<filename>dlc_mycars:/common/data/handling.meta</filename>\n      <fileType>HANDLING_FILE</fileType>",
        "<filename>dlc_mycars:/%PLATFORM%/levels/gta5/vehicles/mycars.rpf</filename>\n      <fileType>RPF_FILE</fileType>\n      <overlay value=\"false\" />\n      <disabled value=\"true\" />\n      <persistent value=\"true\" />",
        "<changeSetName>MYCARS_AUTOGEN</changeSetName>",
        "        <Item>dlc_mycars:/%PLATFORM%/levels/gta5/vehicles/mycars.rpf</Item>",
    ] {
        assert!(content.contains(part), "{part} missing in\n{content}");
    }
    let empty = content_xml(&Spec::new("e", Kind::Empty), &[]);
    assert!(empty.contains("<dataFiles />") && empty.contains("<filesToEnable />"), "{empty}");
}

#[test]
fn the_list_gets_the_pack_once() {
    let added = add_to_list(LIST, "mycars").unwrap().unwrap();
    assert!(
        added.contains("\t\t<Item>dlcpacks:/mpluxe/</Item>\n\t\t<Item>dlcpacks:/mycars/</Item>\n\t</Paths>"),
        "{added}"
    );
    assert_eq!(add_to_list(&added, "MYCARS").unwrap(), None);
    let one_line = add_to_list("<Paths><Item>a</Item></Paths>", "b").unwrap().unwrap();
    assert_eq!(one_line, "<Paths><Item>a</Item><Item>dlcpacks:/b/</Item></Paths>");
    assert!(add_to_list("<x/>", "b").is_err());
}

#[test]
fn a_pack_in_the_game_is_listed_and_one_undo_takes_both_back() {
    let s = Scratch::new("dlc-game");
    let game = game(&s);
    let mut spec = Spec::new("mycars", Kind::Vehicles);
    spec.source = Some(vehicle_source(&s));
    let created = create(Some(&game), None, &spec, &Destination::Game).unwrap();
    assert!(created.listed);
    assert_eq!(created.files, 5);
    assert!(created.path.ends_with("mods/update/x64/dlcpacks/mycars/dlc.rpf"), "{}", created.path.display());

    let pack = Rpf7::open(&created.path, None).unwrap();
    assert!(String::from_utf8(read(&pack, "setup2.xml")).unwrap().contains("dlc_mycars"));
    assert_eq!(read(&pack, "common/data/handling.meta"), b"<CHandlingDataMgr />");
    let stream = pack
        .open_child(
            pack.find_child(
                pack.find_child(
                    pack.find_child(pack.find_child(pack.find_child(0, "x64").unwrap(), "levels").unwrap(), "gta5")
                        .unwrap(),
                    "vehicles",
                )
                .unwrap(),
                "mycars.rpf",
            )
            .unwrap(),
        )
        .unwrap();
    assert_eq!(read(&stream, "mycar.yft"), b"model");

    let list = read_list(&game, None).unwrap();
    assert!(list.contains("<Item>dlcpacks:/mycars/</Item>"), "{list}");
    assert!(
        create(Some(&game), None, &spec, &Destination::Game).unwrap_err().to_string().contains("already has a pack")
    );
    assert!(
        create(Some(&game), None, &Spec::new("mpluxe", Kind::Empty), &Destination::Game)
            .unwrap_err()
            .to_string()
            .contains("already has a pack named mpluxe")
    );

    Journal::new(&game.join("mods")).undo_last().unwrap();
    assert!(!created.path.exists());
    assert!(!read_list(&game, None).unwrap().contains("mycars"));
}

#[test]
fn an_empty_pack_without_the_list_and_one_in_a_folder() {
    let s = Scratch::new("dlc-folder");
    let game = game(&s);
    let mut spec = Spec::new("later", Kind::Empty);
    spec.add_to_list = false;
    let created = create(Some(&game), None, &spec, &Destination::Game).unwrap();
    assert!(!created.listed);
    assert!(!read_list(&game, None).unwrap().contains("later"));
    let pack = Rpf7::open(&created.path, None).unwrap();
    assert!(pack.find_child(0, "x64").is_some() && pack.find_child(0, "content.xml").is_some());

    let out = create(None, None, &Spec::new("shared", Kind::Empty), &Destination::Folder(s.join("out"))).unwrap();
    assert_eq!(out.path, s.path().canonicalize().unwrap().join("out/shared/dlc.rpf"));
    assert!(!out.listed);
    let err = create(Some(&game), None, &Spec::new("x", Kind::Empty), &Destination::Folder(game.join("update")));
    assert!(err.unwrap_err().to_string().contains("choose the game as the destination"));
}
