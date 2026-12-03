use super::*;

/// A kit file: blocks by type, numbered from 1 for pointers (the block in
/// the low 20 bits, the offset above).
struct Kit(Vec<(u32, Vec<u8>)>);

impl Typed for Kit {
    fn blocks_of(&self, kind: u32) -> Vec<&[u8]> {
        self.0.iter().filter(|block| block.0 == kind).map(|block| block.1.as_slice()).collect()
    }
    fn struct_size(&self, kind: u32) -> Option<usize> {
        (kind == STATE).then_some(0x40)
    }
    fn member_offset(&self, kind: u32, name: u32) -> Option<usize> {
        match (kind, name) {
            (STATE, LOOK) => Some(8),
            (LOOK_TYPE, MODEL) => Some(0),
            (LOOK_TYPE, ALBEDO) => Some(8),
            (LOOK_TYPE, SLOTS) => Some(0x20),
            _ => None,
        }
    }
    fn target(&self, pointer: u64) -> Option<&[u8]> {
        let block = self.0.get(((pointer & 0xF_FFFF) as usize).checked_sub(1)?)?;
        block.1.get((pointer >> 20) as usize..)
    }
}

/// A state with a look: model, colour picture, and where its slots are.
fn state(model: u64, albedo: u64, slots: u64, count: u16) -> Vec<u8> {
    let mut state = vec![0u8; 0x40];
    state[8..16].copy_from_slice(&model.to_le_bytes());
    state[16..24].copy_from_slice(&albedo.to_le_bytes());
    state[0x30..0x38].copy_from_slice(&slots.to_le_bytes());
    state[0x38..0x3A].copy_from_slice(&count.to_le_bytes());
    state
}

fn pair(name: u32, pointer: u64) -> Vec<u8> {
    [&u64::from(name).to_le_bytes()[..], &pointer.to_le_bytes()].concat()
}

#[test]
fn a_kit_lists_its_looks_with_their_wrinkles() {
    let states = [state(1, 10, 2, 2), state(0, 11, 0, 0), state(2, 0, 0, 0), state(3, 12, 0, 0), state(4, 13, 2, 1)];
    // The second pair is the wrinkles: a struct in block 3, 16 bytes in.
    let pairs = [pair(7, 3), pair(WRINKLES, 3 | 16 << 20)].concat();
    let assets = [[0u64, 70].map(u64::to_le_bytes).concat(), [0u64, 71].map(u64::to_le_bytes).concat()].concat();
    let kit = Kit(vec![(STATE, states.concat()), (0x101, pairs), (9, assets)]);
    assert_eq!(
        looks(&kit),
        [
            Look { model: 1, albedo: 10, wrinkles: 71 },
            Look { model: 3, albedo: 12, wrinkles: 0 },
            // Only the first slot is counted: it is not the wrinkles.
            Look { model: 4, albedo: 13, wrinkles: 0 },
        ]
    );
    // A file without the kit's structs has no looks.
    struct Other;
    impl Typed for Other {
        fn blocks_of(&self, _: u32) -> Vec<&[u8]> {
            Vec::new()
        }
        fn struct_size(&self, _: u32) -> Option<usize> {
            None
        }
        fn member_offset(&self, _: u32, _: u32) -> Option<usize> {
            None
        }
        fn target(&self, _: u64) -> Option<&[u8]> {
            None
        }
    }
    assert!(looks(&Other).is_empty());
}

#[test]
fn the_most_used_picture_of_a_model_comes_first() {
    let look = |model, albedo| Look { model, albedo, wrinkles: 0 };
    let albedos = by_use(&[look(1, 10), look(1, 11), look(2, 20), look(1, 11)]);
    assert_eq!(albedos[&1], [11, 10]);
    assert_eq!(albedos[&2], [20]);
}

#[test]
fn a_named_character_wears_the_face_with_its_wrinkles() {
    let look = |model, albedo, wrinkles| Look { model, albedo, wrinkles };
    // The base head with everyone's face, the character's own, and a hand.
    let kit = [look(5, 50, 90), look(5, 51, 91), look(5, 52, 0), look(6, 60, 0)];
    assert_eq!(own_faces(&kit, 5, 91, &[50]), [51, 52]);
    // Without known wrinkles: the faces that are not everyone's.
    assert_eq!(own_faces(&kit, 5, 0, &[50]), [51, 52]);
    assert_eq!(own_faces(&kit, 5, 90, &[50]), [50, 51, 52]);
    assert!(own_faces(&kit, 7, 0, &[]).is_empty());
}

#[test]
fn heads_name_their_character_and_their_base_head() {
    assert_eq!(character("cs_raul_head_mr1_lat_000_m_full"), Some("cs_raul"));
    assert_eq!(character("head_mr1_cau_116_m_full"), None);
    assert_eq!(character("cs_raul_hand"), None);
    assert_eq!(base_head("head_mr1_cau_116_m_full").as_deref(), Some("head_mr1_base_000_m_full"));
    assert_eq!(base_head("cs_raul_head_fr1_lat_000_m_full").as_deref(), Some("head_fr1_base_000_m_full"));
    assert_eq!(base_head("hand_mr1_000_nude_cull"), None);
    assert_eq!(base_head("head_"), None);
}

#[test]
fn a_skin_is_a_stored_picture_or_else_an_average_colour() {
    let name = |name: &str| hash64(name.as_bytes());
    let skins = Skins {
        albedos: HashMap::from([
            (name("hand_mr1_000_nude_cull"), vec![1, 2]),
            (name("head_mr1_base_000_m_full"), vec![3]),
            (name("head_mr1_cau_001_m_full"), vec![4]),
        ]),
        colours: HashMap::from([(2, [9, 8, 7])]),
        ..Default::default()
    };
    // No pool has the hand's pictures: the colour of the one that has one.
    assert_eq!(skins.of("Hand_MR1_000_nude_cull", &|_| false), Some(Skin::Colour(2, [9, 8, 7])));
    assert_eq!(skins.of("hand_mr1_000_nude_cull", &|key| key == 1), Some(Skin::Texture(1)));
    // A head's own look comes before the faces of its base head.
    assert_eq!(skins.of("head_mr1_cau_001_m_full", &|_| true), Some(Skin::Texture(4)));
    assert_eq!(skins.of("head_mr1_cau_002_m_full", &|_| true), Some(Skin::Texture(3)));
    // Without the kit of the character: the base head's.
    assert_eq!(skins.of("cs_raul_head_mr1_lat_000_m_full", &|_| true), Some(Skin::Texture(3)));
    assert_eq!(skins.of("head_mr1_cau_002_m_full", &|_| false), None);
    assert_eq!(skins.of("feet_mr1_000_nude_cull", &|_| true), None);
}
