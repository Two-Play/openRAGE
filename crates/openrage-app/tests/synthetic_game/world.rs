use std::path::Path;

use openrage_app::metadata::{self, Encoding};
use openrage_app::world::{self, Archetype, Files, NearField, World};

use crate::support::Game;

const TYPES: &str = "<CMapTypes><archetypes>\
    <Item type=\"CBaseArchetypeDef\"><name>Prop_Chair</name><textureDictionary>tx_chair</textureDictionary></Item>\
    <Item type=\"CMloArchetypeDef\"><name>int_room</name><entities><Item><archetypeName>wall</archetypeName>\
    <position x=\"1\" y=\"0\" z=\"0\" /><rotation x=\"0\" y=\"0\" z=\"0\" w=\"1\" /></Item></entities></Item>\
    </archetypes></CMapTypes>";

fn entity(name: &str, lod: &str, x: u32) -> String {
    format!(
        "<Item type=\"CEntityDef\"><archetypeName>{name}</archetypeName><lodLevel>{lod}</lodLevel>\
         <position x=\"{x}\" y=\"0\" z=\"0\" /><rotation x=\"0\" y=\"0\" z=\"0\" w=\"1\" /></Item>"
    )
}

fn ymap(max_x: u32, entities: &str) -> String {
    format!(
        "<CMapData><streamingExtentsMin x=\"0\" y=\"0\" z=\"0\" /><streamingExtentsMax x=\"{max_x}\" y=\"10\" z=\"10\" />\
         <entities>{entities}</entities></CMapData>"
    )
}

fn game() -> Game {
    let game = Game::new();
    let city = ymap(
        100,
        &[entity("prop_chair", "LODTYPES_DEPTH_HD", 10), entity("prop_chair", "LODTYPES_DEPTH_HD", 90)].concat(),
    );
    game.archive(
        "common.rpf",
        &[
            ("levels/gta5/city.ymap", city.as_bytes()),
            ("levels/gta5/far.ymap", ymap(5000, "").as_bytes()),
            ("levels/gta5/types.ytyp", TYPES.as_bytes()),
            ("levels/gta5/broken.ymap", b"<CMapData><streaming"),
            ("levels/gta5/notes.txt", b"ignored"),
        ],
    );
    game.archive("update/update.rpf", &[("levels/gta5/city.ymap", ymap(200, "").as_bytes())]);
    game
}

#[test]
fn building_the_world_reads_maps_and_archetypes_from_every_archive() {
    let game = game();
    let world = world::build(&game.root, None).unwrap();
    let mut maps: Vec<(String, [f32; 3], [f32; 3])> = world.maps.clone();
    maps.sort_by(|a, b| a.0.cmp(&b.0));
    let names: Vec<&str> = maps.iter().map(|m| m.0.as_str()).collect();
    assert_eq!(names, ["common.rpf/levels/gta5/far.ymap", "update/update.rpf/levels/gta5/city.ymap"]);
    assert_eq!(maps[0].2, [5000.0, 10.0, 10.0]);
    assert_eq!(maps[1].2, [200.0, 10.0, 10.0]);
    let mut archetypes: Vec<&String> = world.archetypes.keys().collect();
    archetypes.sort();
    assert_eq!(archetypes, ["int_room", "prop_chair"]);
    assert_eq!(world.archetypes["prop_chair"].textures.as_deref(), Some("tx_chair"));
    assert_eq!(world.archetypes["int_room"].interior.len(), 1);
}

#[test]
fn a_game_folder_without_archives_gives_an_empty_world() {
    let game = Game::new();
    let world = world::build(&game.root, None).unwrap();
    assert!(world.maps.is_empty() && world.archetypes.is_empty());
}

#[test]
fn a_map_is_read_as_xml_from_the_game() {
    let game = game();
    let text = world::read_map(&game.root, None, "common.rpf/levels/gta5/city.ymap").unwrap();
    assert!(text.starts_with("<CMapData>") && text.contains("prop_chair"));
    assert!(world::read_map(&game.root, None, "common.rpf/levels/gta5/nothing.ymap").is_none());
    assert!(world::read_map(&game.root, None, "common.rpf/levels/gta5/notes.txt").is_none());
}

fn world_with_chair() -> World {
    let mut world = World::default();
    world.maps.push(("common.rpf/levels/gta5/city.ymap".into(), [0.0; 3], [100.0, 10.0, 10.0]));
    world.maps.push(("common.rpf/levels/gta5/far.ymap".into(), [5000.0, 0.0, 0.0], [5100.0, 10.0, 10.0]));
    world.archetypes.insert("prop_chair".into(), Archetype::default());
    world
}

#[test]
fn objects_near_a_point_come_from_the_maps_that_reach_it() {
    let game = game();
    let world = world_with_chair();
    let near = world::objects_near(&world, &game.root, None, [10.0, 0.0, 0.0], 20.0);
    let xs: Vec<f32> = near.iter().map(|p| p.transform[12]).collect();
    assert_eq!(xs, [10.0]);
    assert_eq!(near[0].archetype, "prop_chair");
    let wide = world::objects_near(&world, &game.root, None, [50.0, 0.0, 0.0], 60.0);
    assert_eq!(wide.len(), 2);
    assert!(world::objects_near(&world, &game.root, None, [2000.0, 0.0, 0.0], 20.0).is_empty());
}

#[test]
fn a_flight_finds_the_detailed_objects_near_the_camera_horizontally() {
    let game = game();
    let mut field = world::Field::new(world_with_chair(), Files::default(), &game.root, None);
    let near = field.objects_near([10.0, 0.0, 500.0], 20.0);
    assert_eq!(near.len(), 1, "high above it, too");
    assert_eq!((near[0].0.as_str(), near[0].1[12]), ("prop_chair", 10.0));
    assert_eq!(field.objects_near([50.0, 0.0, 0.0], 60.0).len(), 2);
    assert!(field.objects_near([2000.0, 0.0, 0.0], 20.0).is_empty());
    assert_eq!(field.objects_near([10.0, 0.0, 0.0], 20.0).len(), 1, "read again after flying away");
    assert!(field.load(&["prop_chair".to_owned()]).is_empty(), "no model files");
}

#[test]
fn a_flight_starts_amid_the_most_map_files() {
    let mut w = world_with_chair();
    w.maps.push(("b.ymap".into(), [5010.0, 0.0, 0.0], [5050.0, 10.0, 10.0]));
    let field = world::Field::new(w, Files::default(), Path::new("/nowhere"), None);
    // Two map files in the square from 4800 to 5200 m, one elsewhere.
    assert_eq!(world::CELL, 400.0);
    assert_eq!(field.start(), Some([5000.0, 200.0, 5.0]));
    let empty = world::Field::new(World::default(), Files::default(), Path::new("/nowhere"), None);
    assert_eq!(empty.start(), None);
}

#[test]
fn a_map_scene_counts_its_objects_and_the_models_it_lacks() {
    let game = game();
    let world = world_with_chair();
    let scene =
        world::load_map(&world, &Files::default(), &game.root, None, "common.rpf/levels/gta5/city.ymap", &|_, _| {})
            .unwrap();
    assert_eq!(scene.objects, 2);
    assert!(scene.models.is_empty());
    assert_eq!(scene.missing, [("prop_chair".to_owned(), 2)]);
}

#[test]
fn a_map_scene_of_a_missing_file_is_an_error() {
    let game = game();
    let e = world::load_map(&World::default(), &Files::default(), &game.root, None, "common.rpf/none.ymap", &|_, _| {});
    assert!(e.err().unwrap().to_string().starts_with("cannot read common.rpf/none.ymap"));
}

#[test]
fn metadata_in_an_archive_is_read_as_xml_text() {
    let game = game();
    let xml = metadata::load(&game.root, None, "common.rpf/levels/gta5/types.ytyp").unwrap();
    assert_eq!((xml.encoding, xml.root), (Encoding::Text, None));
    assert!(xml.text.contains("Prop_Chair"));
}

#[test]
fn a_loose_metadata_file_is_read_too() {
    let game = game();
    game.put("data/loose.xml", b"<root />");
    assert_eq!(metadata::load(&game.root, None, "data/loose.xml").unwrap().text, "<root />");
}

#[test]
fn metadata_that_is_not_there_or_not_a_file_is_an_error() {
    let game = game();
    assert!(metadata::load(&game.root, None, "common.rpf/levels/gta5/missing.ymap").is_err());
    assert!(metadata::load(&game.root, None, "common.rpf/levels/gta5/notes.txt").is_err());
    assert!(metadata::load(&game.root, None, "common.rpf/levels").is_err());
    assert!(metadata::load(&game.root, None, "nowhere.rpf/a.ymap").is_err());
}

#[test]
fn a_pack_only_the_mods_folder_has_is_on_the_map() {
    let game = game();
    let types = TYPES.replace("tx_chair", "tx_mod");
    let pack = "mods/update/x64/dlcpacks/zz/dlc.rpf";
    game.archive(
        pack,
        &[
            ("zz.ymap", ymap(70, "").as_bytes()),
            ("city.ymap", ymap(300, &entity("prop_chair", "LODTYPES_DEPTH_HD", 10)).as_bytes()),
            ("types.ytyp", types.as_bytes()),
        ],
    );
    let world = world::build(&game.root, None).unwrap();
    let mut names: Vec<&str> = world.maps.iter().map(|m| m.0.as_str()).collect();
    names.sort();
    let (zz, city) = (format!("{pack}/zz.ymap"), format!("{pack}/city.ymap"));
    assert_eq!(names, ["common.rpf/levels/gta5/far.ymap", &city, &zz]);
    assert_eq!(world.archetypes["prop_chair"].textures.as_deref(), Some("tx_mod"));
    assert_eq!(world::objects_near(&world, &game.root, None, [10.0, 0.0, 0.0], 5.0).len(), 1);
}

#[test]
fn a_copied_archive_in_the_mods_folder_gives_the_map_its_files() {
    for (archive, map) in [("common.rpf", "far.ymap"), ("update/update.rpf", "city.ymap")] {
        let game = game();
        let types = TYPES.replace("tx_chair", "tx_mod");
        let map = format!("levels/gta5/{map}");
        let changed = ymap(700, &entity("prop_chair", "LODTYPES_DEPTH_HD", 600));
        game.archive(
            &format!("mods/{archive}"),
            &[
                (&map, changed.as_bytes()),
                ("levels/gta5/new.ymap", ymap(70, "").as_bytes()),
                ("levels/gta5/types.ytyp", types.as_bytes()),
            ],
        );
        let world = world::build(&game.root, None).unwrap();
        let reach = |file: &str| {
            let path = format!("{archive}/{file}");
            world.maps.iter().find(|m| m.0 == path).map(|m| m.2[0])
        };
        assert_eq!((reach(&map), reach("levels/gta5/new.ymap")), (Some(700.0), Some(70.0)), "{:?}", world.maps);
        assert!(world.maps.iter().all(|m| !m.0.starts_with("mods/")));
        assert_eq!(world.archetypes["prop_chair"].textures.as_deref(), Some("tx_mod"));
        // The objects come from the mod's file as well.
        assert_eq!(world::objects_near(&world, &game.root, None, [600.0, 0.0, 0.0], 5.0).len(), 1);
    }
}
