use super::*;

fn dictionary(shape: u8) -> (Vec<u8>, Vec<u8>) {
    let mut system = vec![0u8; 0x100];
    let put = |s: &mut Vec<u8>, at: usize, v: u64| s[at..at + 8].copy_from_slice(&v.to_le_bytes());
    put(&mut system, 8, SYSTEM + 0xf0);
    put(&mut system, 48, SYSTEM + 0xe0);
    system[56] = 1;
    put(&mut system, 0xe0, SYSTEM + 0x40);
    // 64×64 pixels of 4 bytes: 4 tiles of 4 KiB.
    put(&mut system, 0x48, 0x1000);
    put(&mut system, 0x58, GRAPHICS);
    put(&mut system, 0x70, SYSTEM + 0xa0);
    system[0x78..0x82].copy_from_slice(&[64, 0, 64, 0, 1, 0, shape, 28, 5, 0]);
    system[0x82] = 1;
    system[0xa8..0xac].copy_from_slice(b"tile");
    let mut graphics = vec![0u8; 0x4000];
    // The first pixel of the second tile is the 33rd of the first row.
    graphics[0x1000..0x1004].copy_from_slice(&[1, 2, 3, 4]);
    (system, graphics)
}

#[test]
fn reads_a_tiled_texture() {
    let (system, graphics) = dictionary(1);
    let dict = parse(&system, &graphics).unwrap();
    let t = &dict.textures[0];
    assert_eq!((t.name.as_str(), t.width, t.height, t.data.len()), ("tile", 64, 64, 0x4000));
    assert_eq!(t.data[32 * 4..33 * 4], [1, 2, 3, 4]);
}

#[test]
fn damaged_dictionaries_are_errors() {
    let (system, graphics) = dictionary(3);
    assert_eq!(parse(&system, &graphics).unwrap().errors.len(), 1);
    let (system, graphics) = dictionary(1);
    assert_eq!(parse(&system, &graphics[..100]).unwrap().errors.len(), 1);
    assert!(parse(&system[..40], &graphics).is_err());
    assert!(parse(&system[..0xe4], &graphics).is_err());
}

fn errors_of(system: &[u8], graphics: &[u8]) -> Vec<String> {
    parse(system, graphics).unwrap().errors
}

fn put(system: &mut [u8], at: usize, bytes: &[u8]) {
    system[at..at + bytes.len()].copy_from_slice(bytes);
}

fn reason(err: Result<TextureDictionary, TdError>) -> String {
    match err {
        Err(e) => e.to_string(),
        Ok(_) => panic!("expected an error"),
    }
}

#[test]
fn a_dictionary_without_the_resource_header_is_refused() {
    let (system, graphics) = dictionary(1);
    assert_eq!(reason(parse(&system[..63], &graphics)), "not a GTA VI texture dictionary: no resource header");
    let mut nonzero = system.clone();
    nonzero[0] = 1;
    assert_eq!(reason(parse(&nonzero, &graphics)), "not a GTA VI texture dictionary: no resource header");
    let mut outside = system.clone();
    put(&mut outside, 8, &(GRAPHICS + 0xf0).to_le_bytes());
    assert_eq!(reason(parse(&outside, &graphics)), "not a GTA VI texture dictionary: no resource header");
}

#[test]
fn a_missing_list_is_only_acceptable_without_textures() {
    let (mut system, graphics) = dictionary(1);
    put(&mut system, 48, &0u64.to_le_bytes());
    assert_eq!(reason(parse(&system, &graphics)), "not a GTA VI texture dictionary: no list of textures");
    system[56] = 0;
    assert!(parse(&system, &graphics).unwrap().textures.is_empty());
}

#[test]
fn a_list_running_past_the_system_part_is_cut_off() {
    let (system, graphics) = dictionary(1);
    let msg = reason(parse(&system[..0xe4], &graphics));
    assert_eq!(msg, "not a GTA VI texture dictionary: the list of textures is cut off");
}

#[test]
fn a_dictionary_holds_the_shape_of_a_cube_map_slice_by_slice() {
    let (mut system, _) = dictionary(2);
    put(&mut system, 0x48, &(6u64 * 4096).to_le_bytes());
    system[0x7c] = 6;
    let mut graphics = vec![0u8; 6 * 0x4000];
    for slice in 0..6 {
        graphics[slice * 0x4000..slice * 0x4000 + 4].copy_from_slice(&[slice as u8 + 1, 9, 9, 9]);
    }
    let dict = parse(&system, &graphics).unwrap();
    assert!(dict.errors.is_empty(), "{:?}", dict.errors);
    let t = &dict.textures[0];
    assert_eq!((t.dimension, t.depth, t.levels, t.format), (Dimension::Cube, 6, 1, Format::R8G8B8A8_UNORM));
    assert_eq!(t.data.len(), 6 * 0x4000);
    for slice in 0..6 {
        assert_eq!(t.data[slice * 0x4000], slice as u8 + 1);
    }
}

#[test]
fn each_unreadable_texture_is_listed_with_its_reason() {
    let (system, graphics) = dictionary(1);
    let edit = |at: usize, bytes: &[u8]| {
        let mut s = system.clone();
        put(&mut s, at, bytes);
        s
    };
    assert_eq!(errors_of(&edit(0x7f, &[200]), &graphics), ["tile: unknown pixel format 200"]);
    assert_eq!(errors_of(&edit(0x78, &[0, 0]), &graphics), ["tile: impossible size"]);
    assert_eq!(errors_of(&edit(0x7a, &[0, 0]), &graphics), ["tile: impossible size"]);
    assert_eq!(errors_of(&edit(0x7c, &[0, 0]), &graphics), ["tile: impossible size"]);
    assert_eq!(errors_of(&edit(0x7c, &[0x01, 0x10]), &graphics), ["tile: impossible size"]);
    assert_eq!(errors_of(&edit(0x7e, &[3]), &graphics), ["tile: a volume, which is not read yet"]);
    assert_eq!(
        errors_of(&edit(0x58, &0x5000_0000u64.to_le_bytes()), &graphics),
        ["tile: its data is not in this file"]
    );
    let far = (GRAPHICS + PART).to_le_bytes();
    assert_eq!(errors_of(&edit(0x58, &far), &graphics), ["tile: its data is not in this file"]);
    assert_eq!(errors_of(&system, &graphics[..0x3fff]), ["tile: its data is cut off"]);
    assert_eq!(errors_of(&edit(0x48, &0x0800u64.to_le_bytes()), &graphics), ["tile: its layout is not understood"]);
}

#[test]
fn a_record_cut_off_by_the_end_of_the_system_part_is_listed() {
    let (mut system, graphics) = dictionary(1);
    put(&mut system, 0xe0, &(SYSTEM + 0xd0).to_le_bytes());
    assert_eq!(errors_of(&system, &graphics), ["texture_0: its record is cut off"]);
}

#[test]
fn a_list_entry_outside_the_system_part_names_no_texture() {
    let (mut system, graphics) = dictionary(1);
    put(&mut system, 0xe0, &0x1234u64.to_le_bytes());
    assert_eq!(errors_of(&system, &graphics), ["texture_0: no such texture"]);
}

#[test]
fn unusable_names_are_replaced_by_the_texture_number() {
    let (mut system, graphics) = dictionary(1);
    system[0xa8] = 0;
    assert_eq!(parse(&system, &graphics).unwrap().textures[0].name, "texture_0");
    system[0xa8..0xac].copy_from_slice(b"a\x07b\0");
    assert_eq!(parse(&system, &graphics).unwrap().textures[0].name, "texture_0");
    system[0xa8..0xac].copy_from_slice(&[0xFF, 0xFE, b'x', 0]);
    assert_eq!(parse(&system, &graphics).unwrap().textures[0].name, "texture_0");
    put(&mut system, 0x70, &0x1234u64.to_le_bytes());
    assert_eq!(parse(&system, &graphics).unwrap().textures[0].name, "texture_0");
}

#[test]
fn a_dictionary_reads_as_the_enhanced_layout_without_stored_structures() {
    let (system, graphics) = dictionary(1);
    let dict = parse(&system, &graphics).unwrap();
    assert_eq!((dict.layout, dict.version), (Layout::Enhanced, 0));
    assert!(dict.root.is_empty() && dict.stored.is_empty());
}

/// `texture` with every byte turned around, so that each is another one.
fn changed(texture: &Texture) -> Texture {
    Texture { data: texture.data.iter().map(|b| !b).collect(), ..texture.clone() }
}

#[test]
fn a_texture_put_back_is_read_again() {
    for (mips, elements) in [(1u8, 0x1000u64), (7, 0x1800)] {
        let (mut system, _) = dictionary(1);
        put(&mut system, 0x48, &elements.to_le_bytes());
        system[0x82] = mips;
        let graphics: Vec<u8> = (0..elements as usize * 4).map(|i| (i * 7 + i / 251) as u8).collect();
        let dict = parse(&system, &graphics).unwrap();
        assert!(dict.errors.is_empty(), "{:?}", dict.errors);
        let old = &dict.textures[0];
        assert_eq!(old.levels, u32::from(mips));
        let mut same = graphics.clone();
        replace(&system, &mut same, old).unwrap();
        assert!(same == graphics);
        replace(&system, &mut same, &changed(old)).unwrap();
        assert_eq!(parse(&system, &same).unwrap().textures[0].data, changed(old).data);
        replace(&system, &mut same, old).unwrap();
        assert!(same == graphics);
    }
}

#[test]
fn a_texture_of_another_shape_is_refused() {
    let (system, graphics) = dictionary(1);
    let old = parse(&system, &graphics).unwrap().textures.remove(0);
    let refused = |new: Texture| {
        let mut data = graphics.clone();
        let reason = replace(&system, &mut data, &new).unwrap_err();
        assert!(data == graphics);
        reason
    };
    assert!(refused(Texture { width: 32, ..old.clone() }).contains("only the same fits"));
    assert!(refused(Texture { levels: 2, ..old.clone() }).contains("only the same fits"));
    assert!(refused(Texture { format: Format::BC3_UNORM, ..old.clone() }).contains("stored as"));
    assert!(refused(Texture { name: "other".into(), ..old.clone() }).contains("no texture of this name"));
    assert!(refused(Texture { data: vec![0; 5], ..old.clone() }).contains("do not fit"));
    // Only the flag for colours differs: the same pixels.
    let mut data = graphics.clone();
    replace(&system, &mut data, &Texture { format: Format::R8G8B8A8_UNORM_SRGB, ..old }).unwrap();
    assert!(data == graphics);
}
