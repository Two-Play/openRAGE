//! `openrage dlc new`: a pack in the game (listed, undone in one step) and one in a folder.
#![cfg(unix)]

mod common;

use common::{Sandbox, path_str, write};
use rage_rpf::ArchiveWriter;

const LIST: &str =
    "<SMandatoryPacksData>\n\t<Paths>\n\t\t<Item>dlcpacks:/mpluxe/</Item>\n\t</Paths>\n</SMandatoryPacksData>\n";

fn game_with_list() -> Sandbox {
    let s = Sandbox::with_game();
    let mut w = ArchiveWriter::new();
    w.add_file("common/data/dlclist.xml", LIST.as_bytes().to_vec()).unwrap();
    write(&s.game.join("update/update.rpf"), &w.build().unwrap());
    s
}

fn list_in_mods(s: &Sandbox) -> String {
    let out = s.path("extracted");
    s.run(&["extract", "mods/update/update.rpf/common/data/dlclist.xml", "-o", &path_str(&out)]).success();
    std::fs::read_to_string(out.join("dlclist.xml")).unwrap()
}

#[test]
fn a_vehicle_pack_goes_into_the_mods_folder_and_the_list() {
    let s = game_with_list();
    write(&s.path("cars/vehicles.meta"), b"<CVehicleModelInfo__InitDataList />");
    write(&s.path("cars/carcols.meta"), b"<x/>");
    write(&s.path("cars/mycar.yft"), b"model");

    let dry = s.run(&["dlc", "new", "mycars", "--kind", "vehicles", "--from", &path_str(&s.path("cars")), "--dry-run"]);
    let dry = dry.success();
    assert!(dry.stdout.contains("  x64/levels/gta5/vehicles/mycars.rpf/mycar.yft  <- "), "{}", dry.stdout);
    assert!(dry.stdout.contains("dlclist.xml: dlcpacks:/mycars/ would be added."), "{}", dry.stdout);
    assert!(!s.game.join("mods").exists(), "a dry run writes nothing");

    let out = s.run(&["dlc", "new", "mycars", "--kind", "vehicles", "--from", &path_str(&s.path("cars"))]).success();
    let pack = s.game.join("mods/update/x64/dlcpacks/mycars/dlc.rpf");
    assert!(out.lines()[0].starts_with(&format!("Written to {} (3 files, ", path_str(&pack))), "{}", out.stdout);
    assert_eq!(out.lines()[1], "Added dlcpacks:/mycars/ to dlclist.xml. Undo both with `openrage undo`.");
    assert!(list_in_mods(&s).contains("\t\t<Item>dlcpacks:/mycars/</Item>\n\t</Paths>"));
    let listing = s.run(&["ls", "mods/update/x64/dlcpacks/mycars/dlc.rpf", "-r"]).success();
    for name in ["setup2.xml", "content.xml", "common/data/carcols.meta", "mycars.rpf/mycar.yft"] {
        assert!(listing.stdout.contains(name), "{name} missing in {}", listing.stdout);
    }

    s.run(&["undo"]).success();
    assert!(!pack.exists());
    assert!(!s.game.join("mods/update/update.rpf").exists(), "the copy of update.rpf made for the list goes too");
}

#[test]
fn a_pack_in_a_folder_needs_no_game_and_bad_input_is_explained() {
    let s = Sandbox::new();
    let out = s.run_without_game(&["dlc", "new", "shared", "--out", &path_str(&s.path("out"))]).success();
    assert!(s.path("out/shared/dlc.rpf").is_file());
    assert_eq!(
        out.lines()[1],
        "To load it, put the shared folder into update/x64/dlcpacks and add dlcpacks:/shared/ to dlclist.xml."
    );
    let err = s.run_without_game(&["dlc", "new", "x", "--kind", "planes", "--out", "o"]).failure();
    assert!(err.stderr.contains("unknown kind planes; one of: empty, vehicles, stream"), "{}", err.stderr);
    let err = s.run_without_game(&["dlc", "new", "My-Pack", "--out", "o"]).failure();
    assert!(err.stderr.contains("starts with a lowercase letter"), "{}", err.stderr);
}
