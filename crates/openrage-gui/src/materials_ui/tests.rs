use slint::Model;

use super::*;
use crate::util::test_support::*;

/// A made-up GTA IV model with two materials of the preset `gta_normal_spec`, each with a texture and four numbers.
fn wdr() -> Vec<u8> {
    const ROOT: u32 = 0x5000_0000;
    let mut m = vec![0u8; 0x1000];
    let mut put = |at: usize, bytes: &[u8]| m[at..at + bytes.len()].copy_from_slice(bytes);
    let mut pointers = vec![(0x08, 0x100), (0x108, 0x140), (0x354, 0x440)];
    for (slot, shader) in [(0x140, 0x200), (0x144, 0x280)] {
        pointers.extend([(slot, shader), (shader + 0x14, 0x300), (shader + 0x24, 0x310), (shader + 0x34, 0x320)]);
        pointers.extend([(shader + 0x44, 0x400), (shader + 0x48, 0x420)]);
        put(shader as usize + 0x1C, &[2]);
    }
    pointers.extend([(0x300, 0x340), (0x304, 0x360)]);
    for (at, to) in pointers {
        put(at as usize, &(ROOT + to).to_le_bytes());
    }
    put(0x10C, &[2, 0, 2, 0]);
    put(0x310, &[0, 1]);
    put(0x320, &rage_core::hash::joaat("texturesampler").to_le_bytes());
    put(0x324, &rage_core::hash::joaat("specularfactor").to_le_bytes());
    put(0x360, &[8.0f32, 0.5, 0.0, 1.0].map(f32::to_le_bytes).concat());
    put(0x400, b"gta_normal_spec\0");
    put(0x420, b"gta_normal_spec.sps\0");
    put(0x440, b"brick\0");
    let pages = rage_resource::rsc5::place(rage_resource::rsc5::Pages::default(), &[m.len()], 16, 16).unwrap().0;
    m.resize(pages.size(), 0);
    let flags = rage_resource::rsc5::flags(pages, rage_resource::rsc5::Pages::default(), 0);
    rage_resource::write_rsc5(110, flags, &m, &[]).unwrap()
}

/// The model opened with the presets of a made-up game.
fn open_model(name: &str) -> (Scratch, Open) {
    let dir = Scratch::new(name);
    for (preset, bucket) in [("gta_normal_spec", 0), ("gta_normal_spec_alpha", 1)] {
        let text = format!("shader gta_normal_spec\n__rage_drawbucket {{\n\tint {bucket}\n}}\n");
        dir.write(&format!("common/shaders/db/{preset}.sps"), text.as_bytes());
    }
    let path = dir.write("wall.wdr", &wdr());
    let found = materials::read_on_disk(&path).unwrap();
    let root = path.parent().unwrap().to_path_buf();
    let presets = Presets::of_game(&root, None, found.layout);
    (dir, Open { vpath: "x.img/wall.wdr".into(), found: Some(found), presets, ..Open::default() })
}

#[test]
fn what_is_typed_is_kept_for_its_material_until_it_is_saved() {
    let (_dir, mut o) = open_model("materials-typed");
    let v = view(&o);
    assert_eq!((v.materials.row_count(), v.params.row_count(), v.changes, v.loading), (2, 2, 0, false));
    assert_eq!(v.params.row_data(1).unwrap().value, "8 0.5 0 1");
    o.typed(1, "9");
    o.material = 1;
    o.typed(0, "wood");
    let v = view(&o);
    assert_eq!((v.params.row_data(0).unwrap().value.as_str(), v.changes), ("wood", 2));
    assert!(v.materials.row_data(0).unwrap().changed && v.materials.row_data(1).unwrap().changed);
    let changes: Vec<(usize, Change)> = o.edits().unwrap().into_iter().map(|e| (e.material, e.change)).collect();
    let numbers = Change::Numbers(1, vec![9.0, 0.5, 0.0, 1.0]);
    assert_eq!(changes, [(0, numbers), (1, Change::Texture(0, Some("wood".into())))]);
    // The old text again is no change.
    o.typed(0, "brick");
    assert_eq!(view(&o).changes, 1);
}

#[test]
fn a_wrong_number_is_said_and_not_saved() {
    let (_dir, mut o) = open_model("materials-wrong");
    o.typed(1, "x");
    assert_eq!(o.error, "x is not a number");
    assert!(o.edits().is_err());
    o.typed(1, "7");
    assert!(o.error.is_empty() && o.edits().is_ok());
}

#[test]
fn a_preset_brings_its_draw_bucket() {
    let (_dir, mut o) = open_model("materials-preset");
    let v = view(&o);
    assert_eq!((v.presets.row_count(), v.preset, v.bucket), (2, 0, 0));
    o.choose_preset(1);
    let v = view(&o);
    assert_eq!((v.preset, v.bucket), (1, 1));
    // A bucket chosen after it counts, in the window and in the file.
    o.choose_bucket(2);
    assert_eq!(view(&o).bucket, 2);
    let changes: Vec<Change> = o.edits().unwrap().into_iter().map(|e| e.change).collect();
    assert_eq!(changes, [Change::Preset("gta_normal_spec_alpha".into(), 1), Change::Bucket(2)]);
    o.choose_preset(0);
    assert_eq!((view(&o).changes, view(&o).bucket), (0, 0));
}
