use super::*;

/// A dictionary of `hashes.len()` drawables: only the header and lists, enough to pick one.
fn dictionary(hashes: &[u32]) -> Resource {
    let mut s = vec![0u8; 0x100];
    let sys = Resource::ROOT;
    s[0x20..0x28].copy_from_slice(&(sys + 0x40).to_le_bytes());
    s[0x30..0x38].copy_from_slice(&(sys + 0x80).to_le_bytes());
    s[0x38..0x3A].copy_from_slice(&(hashes.len() as u16).to_le_bytes());
    for (i, hash) in hashes.iter().enumerate() {
        s[0x40 + i * 4..0x44 + i * 4].copy_from_slice(&hash.to_le_bytes());
        s[0x80 + i * 8..0x88 + i * 8].copy_from_slice(&(sys + 0xC0).to_le_bytes());
    }
    let version = rage_formats::ydr_write::VERSION_YDR_RDR2;
    Resource { version, system: s, graphics: Vec::new() }
}

#[test]
fn the_drawable_of_a_dictionary_is_picked_by_name_hash_or_index() {
    let hashes = [rage_core::hash::joaat("head_000"), 7];
    let names = ["x#head".to_owned(), "x#00000007".to_owned()];
    let pick = |wanted| entry(&hashes, &names, wanted);
    assert_eq!(pick("Head_000"), Some(0));
    assert_eq!(pick("0x7"), Some(1));
    assert_eq!(pick("x#00000007"), Some(1));
    assert_eq!(pick("1"), Some(1));
    assert_eq!(pick("2"), None);
}

#[test]
fn a_drawable_named_like_its_file_follows_the_new_file_name() {
    let hashes = |r: &Resource| w::entry_hashes_rdr2(r).unwrap();
    let mut named = dictionary(&[rage_core::hash::joaat("vest_000")]);
    assert!(follow_file_name(&mut named, "vest_000", "hair_000").unwrap());
    assert_eq!(hashes(&named), [rage_core::hash::joaat("hair_000")]);
    let mut other = dictionary(&[7]);
    assert!(!follow_file_name(&mut other, "vest_000", "hair_000").unwrap());
    assert_eq!(hashes(&other), [7]);
}

#[test]
fn a_part_with_only_its_own_bones_is_bound_by_the_peds() {
    let skeleton = |tags: &[u16]| Skeleton {
        bones: tags.iter().map(|&tag| rage_formats::drawable::Bone { tag, ..bone() }).collect(),
    };
    let slots = |by_tag| [w::BoneSlots { bones: vec![5, 9], by_tag }];
    let (ped, face) = (skeleton(&[0, 5, 9]), skeleton(&[9]));
    assert!(knows_more(&ped, &face, slots(true).iter()));
    assert!(!knows_more(&ped, &face, slots(false).iter()), "numbers are of its own skeleton");
    assert!(!knows_more(&ped, &skeleton(&[5, 9]), slots(true).iter()));
    assert!(!knows_more(&face, &ped, slots(true).iter()));
}

fn bone() -> rage_formats::drawable::Bone {
    rage_formats::drawable::Bone {
        name: String::new(),
        parent: -1,
        tag: 0,
        translation: [0.0; 3],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0; 3],
    }
}
