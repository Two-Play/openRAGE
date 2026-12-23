use super::*;

/// Values read from the game's own collision files.
#[test]
fn material_hashes_are_those_of_the_games_files() {
    for (name, hash) in [("ROCK", 0x744B), ("GRAVEL_DIRT", 0x75AC), ("SANDSTONE_SOLID", 0x5D32)] {
        assert_eq!(material_hash(name), hash, "{name}");
    }
    assert_eq!(material_hash("DEFAULT"), DEFAULT_MATERIAL);
    assert_eq!(material_hash(""), DEFAULT_MATERIAL);
}

#[test]
fn a_material_is_the_games_eight_bytes() {
    // A rock material of room 2 that is not cover, from an interior of the game.
    let bytes = [0x4B, 0x74, 0x00, 0x02, 0x10, 0x00, 0x00, 0x00];
    let m = BoundMaterial::from_bytes(bytes);
    assert_eq!(m, BoundMaterial { hash: 0x744B, room: 2, flags: 0x10, ..Default::default() });
    assert_eq!(m.to_bytes(), bytes);
    let packed = BoundMaterial { procedural: 9, ped_density: 5, unknown: 1024, ..m };
    assert_eq!(BoundMaterial::from_bytes(packed.to_bytes()), packed);
}

#[test]
fn flag_names_give_the_games_values() {
    let mover = "CF_MAP_TYPE_MOVER, CF_MAP_TYPE_HORSE, CF_COVER_TYPE, CF_MAP_TYPE_VEHICLE";
    assert_eq!(parse_flags(mover, FlagSet::Type), Ok(0x3C));
    assert_eq!(parse_flags(&format!("CF_MAP_TYPE_WEAPON, {mover}"), FlagSet::Type), Ok(0x3E));
    assert_eq!(parse_flags("CF_MAP_TYPE_CAMERA", FlagSet::Type), Ok(1 << 35));
    assert_eq!(parse_flags("CF_CAMERA_TEST", FlagSet::Include), Ok(0x40_0000));
    assert_eq!(
        parse_flags("FLAG_NOT_COVER, FLAG_TOO_STEEP_FOR_PLAYER, FLAG_NO_NETWORK_SPAWN", FlagSet::Material),
        Ok(0x6010)
    );
}

#[test]
fn material_flags_seen_in_the_games_files() {
    assert_eq!(parse_flags("FLAG_NOT_CLIMBABLE", FlagSet::Material), Ok(0x2));
    assert_eq!(parse_flags("FLAG_SEE_THROUGH, FLAG_SHOOT_THROUGH_FX", FlagSet::Material), Ok(0x84));
    assert_eq!(parse_flags("FLAG_NOT_COVER, FLAG_NO_NETWORK_SPAWN", FlagSet::Material), Ok(0x4010));
}

#[test]
fn flags_can_be_numbers_and_unknown_names_are_refused() {
    assert_eq!(parse_flags("0x3c", FlagSet::Type), Ok(0x3C));
    assert_eq!(parse_flags("2, CF_COVER_TYPE", FlagSet::Type), Ok(0x12));
    assert_eq!(parse_flags("", FlagSet::Type), Ok(0));
    assert!(parse_flags("CF_NOT_A_FLAG", FlagSet::Type).unwrap_err().contains("CF_NOT_A_FLAG"));
}

#[test]
fn flags_are_named_back() {
    assert_eq!(
        flag_names(0x3C, FlagSet::Type),
        "CF_MAP_TYPE_MOVER, CF_MAP_TYPE_HORSE, CF_COVER_TYPE, CF_MAP_TYPE_VEHICLE"
    );
    assert_eq!(flag_names(0x1_0000_0000, FlagSet::Type), "0x100000000");
    assert_eq!(flag_names(0, FlagSet::Include), "");
}
