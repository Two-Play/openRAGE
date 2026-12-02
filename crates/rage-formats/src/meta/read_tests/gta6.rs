//! GTA VI's additions to the meta format: arrays with 32-bit counts, arrays of
//! arrays, fixed arrays, vector arrays and short strings kept inline.

use super::support::{entry, info, lines, meta, ptr, put, single};
use super::*;

/// The 16 bytes of an `ARRAY32`: count, capacity, pointer.
fn array32(d: &mut Vec<u8>, at: usize, count: u32, pointer: u64) {
    put(d, at, &count.to_le_bytes());
    put(d, at + 4, &count.to_le_bytes());
    put(d, at + 8, &pointer.to_le_bytes());
}

#[test]
fn arrays_with_32_bit_counts_and_arrays_of_arrays() {
    let mut d = Vec::new();
    array32(&mut d, 0, 3, ptr(2, 0));
    array32(&mut d, 16, 2, ptr(3, 0));
    let numbers: Vec<u8> = [1u32, 2, 3].iter().flat_map(|v| v.to_le_bytes()).collect();
    let mut inner = Vec::new();
    array32(&mut inner, 0, 2, ptr(4, 0));
    array32(&mut inner, 16, 1, ptr(4, 4));
    // Items of 2 bytes: 5, 0 from the first array, 7 for the second.
    let hashes: Vec<u8> = [5u32, 7].iter().flat_map(|v| v.to_le_bytes()).collect();
    let m = meta(
        vec![(
            "TS",
            info(vec![
                entry("", 0, ty::UINT, 0),
                entry("tcount", 0, ty::ARRAY32, 0),
                // The items of tnest are arrays, whose items are numbers.
                entry("", 0, ty::USHORT, 0),
                entry("", 0, ty::ARRAY32, 0),
                entry("tnest", 16, ty::ARRAY32, 0),
            ]),
        )],
        vec![("TS", d), ("Num", numbers), ("Inner", inner), ("Hash", hashes)],
    );
    let (xml, errors) = m.to_xml();
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(
        xml,
        lines(&[
            "<TS>",
            " <tcount>1 2 3</tcount>",
            " <tnest>",
            "  <Item>5 0</Item>",
            "  <Item>7</Item>",
            " </tnest>",
            "</TS>",
        ])
    );
}

#[test]
fn an_array_info_only_describes_the_entry_right_after_it() {
    let mut d = Vec::new();
    array32(&mut d, 0, 1, ptr(2, 0));
    put(&mut d, 16, &[0xAB; 32]);
    let m = meta(
        vec![(
            "TS",
            info(vec![
                entry("", 0, ty::FLOAT, 0),
                entry("tarr", 0, ty::ARRAY32, 0),
                // No array info before it: 32 bytes shown as they are.
                entry("traw", 16, ty::FIXED_ARRAY, 4),
            ]),
        )],
        vec![("TS", d), ("Num", 1.5f32.to_le_bytes().to_vec())],
    );
    let (xml, errors) = m.to_xml();
    assert!(errors.is_empty(), "{errors:?}");
    assert!(xml.contains(" <tarr>1.5</tarr>\n"), "{xml}");
    assert!(xml.contains(&format!("  {}\n", ["AB"; 16].join(" "))), "{xml}");
}

#[test]
fn fixed_arrays_write_the_items_in_use() {
    let mut d = Vec::new();
    for (i, v) in [1.0f32, 2.0, 3.0].iter().enumerate() {
        put(&mut d, i * 4, &v.to_le_bytes());
    }
    put(&mut d, 12, &2u32.to_le_bytes());
    // A count larger than the array is cut to its length.
    put(&mut d, 16, &7u32.to_le_bytes());
    put(&mut d, 20, &9u32.to_le_bytes());
    let m = single(
        vec![
            entry("", 0, ty::FLOAT, 0),
            entry("tfixed", 0, ty::FIXED_ARRAY, 3),
            entry("", 0, ty::UINT, 0),
            entry("tfull", 16, ty::FIXED_ARRAY, 1),
        ],
        d,
    );
    let (xml, errors) = m.to_xml();
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(xml, lines(&["<TS>", " <tfixed>1 2</tfixed>", " <tfull>7</tfull>", "</TS>"]));
}

#[test]
fn vector_arrays_have_one_item_per_vector() {
    let mut d = Vec::new();
    array32(&mut d, 0, 1, ptr(2, 0));
    array32(&mut d, 16, 1, ptr(3, 0));
    array32(&mut d, 32, 1, ptr(4, 0));
    let floats = |v: &[f32]| v.iter().flat_map(|f| f.to_le_bytes()).collect::<Vec<u8>>();
    let m = meta(
        vec![(
            "TS",
            info(vec![
                entry("", 0, ty::VEC3_PADDED, 0),
                entry("tpadded", 0, ty::ARRAY32, 0),
                entry("", 0, ty::VEC3, 0),
                entry("tvec3", 16, ty::ARRAY32, 0),
                entry("", 0, ty::VEC2, 0),
                entry("tvec2", 32, ty::ARRAY32, 0),
            ]),
        )],
        vec![
            ("TS", d),
            ("Padded", floats(&[1.0, 2.0, 3.0, 9.0])),
            ("Vec3", floats(&[4.0, 5.0, 6.0])),
            ("Vec2", floats(&[7.0, 8.0])),
        ],
    );
    let (xml, errors) = m.to_xml();
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(
        xml,
        lines(&[
            "<TS>",
            " <tpadded>",
            "  <Item>1, 2, 3</Item>",
            " </tpadded>",
            " <tvec3>",
            "  <Item>4, 5, 6</Item>",
            " </tvec3>",
            " <tvec2>",
            "  <Item>7, 8</Item>",
            " </tvec2>",
            "</TS>",
        ])
    );
}

#[test]
fn short_strings_are_kept_in_the_entry_itself() {
    let mut d = Vec::new();
    put(&mut d, 0, b"Astern Look");
    put(&mut d, 15, &[0x80 | 11]);
    // A long string: pointer and length, the last byte 0.
    put(&mut d, 16, &ptr(2, 0).to_le_bytes());
    put(&mut d, 24, &5u16.to_le_bytes());
    let m = meta(
        vec![("TS", info(vec![entry("tshort", 0, ty::CHAR_POINTER, 0), entry("tlong", 16, ty::CHAR_POINTER, 0)]))],
        vec![("TS", d), ("Str", b"hello\0".to_vec())],
    );
    let (xml, errors) = m.to_xml();
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(xml, lines(&["<TS>", " <tshort>Astern Look</tshort>", " <tlong>hello</tlong>", "</TS>"]));
}

#[test]
fn boolean_and_enum_arrays() {
    let mut d = Vec::new();
    array32(&mut d, 0, 2, ptr(2, 0));
    array32(&mut d, 16, 2, ptr(3, 0));
    let mut m = meta(
        vec![(
            "TS",
            info(vec![
                entry("", 0, ty::BOOLEAN, 0),
                entry("tbools", 0, ty::ARRAY32, 0),
                entry("", 0, ty::INT_ENUM, 0xE1),
                entry("tenums", 16, ty::ARRAY32, 0),
            ]),
        )],
        vec![("TS", d), ("Bools", vec![1, 0]), ("Enums", [1i32, 5].iter().flat_map(|v| v.to_le_bytes()).collect())],
    );
    m.enums.insert(0xE1, vec![(super::support::nm("one"), 1)]);
    let (xml, errors) = m.to_xml();
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(
        xml,
        lines(&[
            "<TS>",
            " <tbools>true false</tbools>",
            " <tenums>",
            "  <Item>one</Item>",
            "  <Item>5</Item>",
            " </tenums>",
            "</TS>",
        ])
    );
}
