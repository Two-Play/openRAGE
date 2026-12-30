//! `openrage new-map`: empty `.ymap` and `.ytyp` files in the game.
#![cfg(unix)]

mod common;

use common::Sandbox;

#[test]
fn an_empty_map_is_written_into_the_mods_folder_and_shown_as_xml() {
    let s = Sandbox::with_game();
    s.run(&["new-map", "x64/mine.ymap"]).success();
    assert!(s.game.join("mods/x64/mine.ymap").is_file());
    let xml = s.run(&["xml", "x64/mine.ymap"]).success();
    assert!(xml.stdout.contains("<CMapData>") && xml.stdout.contains("<entities />"), "{}", xml.stdout);
    let again = s.run(&["new-map", "x64/mine.ymap"]).failure();
    assert!(again.stderr.contains("is there already"), "{}", again.stderr);
    let other = s.run(&["new-map", "x64/mine.ymt"]).failure();
    assert!(other.stderr.contains(".ymap or .ytyp"), "{}", other.stderr);
    s.run(&["undo"]).success();
    assert!(!s.game.join("mods/x64/mine.ymap").exists());
}
