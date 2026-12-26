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
