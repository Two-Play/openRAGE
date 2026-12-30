use super::*;
use rage_formats::texture::{Dimension, Format};

fn texture(levels: u32) -> Texture {
    let sizes = (0..levels).map(|l| (8usize >> l) * (4 >> l) * 4);
    Texture {
        name: "000001".into(),
        width: 8,
        height: 4,
        depth: 1,
        levels,
        format: Format::R8G8B8A8_UNORM,
        dimension: Dimension::Texture2D,
        usage: 0,
        data: sizes.enumerate().flat_map(|(l, size)| vec![l as u8; size]).collect(),
    }
}

#[test]
fn pools_and_their_pages_are_told_from_other_paths() {
    assert_eq!(pool_of("data/a.TTPF"), Some("data/a.TTPF"));
    assert_eq!(pool_of("data/a.ttpf/000000-000063"), Some("data/a.ttpf"));
    assert_eq!(pool_of("data/a.ttpf/other"), None);
    assert_eq!(pool_of("data/a.rpf/a.#td"), None);
}

#[test]
fn only_a_texture_of_the_same_shape_is_taken() {
    let old = texture(2);
    let new = Texture { data: vec![7; old.data.len()], ..old.clone() };
    let file = checked(&old, &new).unwrap();
    assert_eq!(dds::from_dds("x", &file).unwrap().data, new.data);
    assert!(checked(&old, &texture(1)).is_err());
    assert!(checked(&old, &Texture { width: 4, height: 8, ..new.clone() }).is_err());
    assert!(checked(&old, &Texture { format: Format::R8G8B8A8_UNORM_SRGB, ..new }).is_err());
}

#[test]
fn a_smaller_side_leaves_the_larger_levels_out() {
    let dir = std::env::temp_dir().join(format!("openrage-gta6-pool-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.dds");
    std::fs::write(&file, dds::to_dds(&texture(3))).unwrap();
    let small = read(&file, "n".into(), Some(4)).unwrap();
    assert_eq!((small.width, small.height, small.levels, small.data[0], small.data.len()), (4, 2, 2, 1, 32 + 8));
    assert_eq!(read(&file, "n".into(), Some(1)).unwrap().levels, 1);
    assert_eq!(read(&file, "n".into(), None).unwrap().data, texture(3).data);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn several_textures_are_one_step_to_undo() {
    let dir = std::env::temp_dir().join(format!("openrage-gta6-pool-step-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let plan = |first: &[u8], second: &[u8]| vec![(1, Some(first.to_vec())), (2, Some(second.to_vec()))];
    let now = || {
        [1, 2]
            .map(|key| std::fs::read(dir.join(format!("mods/{FOLDER}/{}.dds", texture_name(key)))).unwrap_or_default())
    };
    write(&dir, "a.ttpf", plan(b"one", b"two")).unwrap();
    // The same change again is a step of its own.
    write(&dir, "a.ttpf", plan(b"three", b"four")).unwrap();
    assert_eq!(now(), [b"three".to_vec(), b"four".to_vec()]);
    crate::install::undo_last(&dir).unwrap();
    assert_eq!(now(), [b"one".to_vec(), b"two".to_vec()]);
    crate::install::undo_last(&dir).unwrap();
    assert_eq!(now(), [Vec::<u8>::new(), Vec::new()]);
    std::fs::remove_dir_all(&dir).unwrap();
}
