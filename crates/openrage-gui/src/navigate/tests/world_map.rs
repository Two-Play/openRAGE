use super::super::*;
use crate::util::test_support::Scratch;

/// A folder with only this file in it (a game's program).
fn folder_of(program: &str) -> Scratch {
    let scratch = Scratch::new("world-map");
    scratch.write(program, b"");
    scratch
}

#[test]
fn the_whole_map_is_offered_for_gta_v_gta_iv_and_gta_vi() {
    for program in ["GTA5.exe", "GTAIV.exe", detect::GTA6_EXE] {
        assert!(has_world_map(folder_of(program).path()), "{program}");
    }
}

#[test]
fn red_dead_redemption_2_and_other_folders_have_no_whole_map() {
    assert!(!has_world_map(folder_of(detect::RDR2_EXE).path()));
    assert!(!has_world_map(folder_of("readme.txt").path()));
    assert!(!has_world_map(Path::new("/nowhere/at/all")));
}
