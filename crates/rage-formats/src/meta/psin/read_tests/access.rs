use super::support::*;
use super::*;

/// A root with a map from 64-bit names to structs of a number and a name.
fn mapped(kind: u8, root: Vec<u8>, pairs: Vec<u8>) -> Vec<u8> {
    let members = vec![(ELEMENT, 0, 0x4F, 0, 0), (ELEMENT, 0, 0x05, 0, 0xB001), (0xC001, 0, kind, 0, 1 << 16)];
    let value = Sd { name: 0xB001, size: 8, members: vec![(0xD001, 0, 0x15, 0, 0), (0xD002, 4, 0x4A, 0, 0)] };
    let blocks = [(ROOT, root), (0x100, pairs), (0xB001, vec![9; 16])];
    file(&blocks, &[Sd { name: ROOT, size: 24, members }, value], &[], 1)
}

fn pair(key: u64, number: u32, name: u32) -> Vec<u8> {
    [&key.to_le_bytes()[..], &number.to_le_bytes(), &name.to_le_bytes()].concat()
}

#[test]
fn the_pairs_of_a_map_of_the_root() {
    let mut root = vec![0u8; 24];
    put(&mut root, 8, &pointer(2, 0));
    put(&mut root, 16, &2u16.to_le_bytes());
    let data = mapped(0x71, root, [pair(1 << 40, 10, 11), pair(2, 20, 21)].concat());
    let psin = parse(&data).unwrap();
    let map = psin.root_map(0xC001).unwrap();
    assert_eq!(map.value_type, Some(0xB001));
    let keys: Vec<u64> = map.pairs.iter().map(|(key, _)| *key).collect();
    assert_eq!(keys, [1 << 40, 2]);
    assert_eq!(map.pairs[1].1, &pair(2, 20, 21)[8..]);
    // No such member, and a member that is no map.
    assert!(psin.root_map(0xC002).is_none());
    assert!(psin.root_map(ELEMENT).is_none());
}

#[test]
fn a_map_outside_its_block_has_no_pairs() {
    let mut root = vec![0u8; 24];
    put(&mut root, 8, &pointer(2, 0));
    put(&mut root, 16, &3u16.to_le_bytes());
    let data = mapped(0x71, root, pair(1, 10, 11));
    assert!(parse(&data).unwrap().root_map(0xC001).is_none());
}

#[test]
fn blocks_members_and_pointers_can_be_read_directly() {
    let data = mapped(0x71, vec![0u8; 24], Vec::new());
    let psin = parse(&data).unwrap();
    assert_eq!(psin.blocks_of(0xB001), [&[9u8; 16][..]]);
    assert!(psin.blocks_of(0xB002).is_empty());
    assert_eq!((psin.struct_size(0xB001), psin.struct_size(1)), (Some(8), None));
    assert_eq!((psin.member_offset(0xB001, 0xD002), psin.member_offset(0xB001, 1)), (Some(4), None));
    let target = |block, offset| psin.target(u64::from_le_bytes(pointer(block, offset)));
    assert_eq!(target(3, 12), Some(&[9u8; 4][..]));
    assert_eq!((target(0, 0), target(9, 0), target(3, 16)), (None, None, None));
    // An empty map has no pairs, but is a map.
    assert!(psin.root_map(0xC001).is_some_and(|map| map.pairs.is_empty()));
}
