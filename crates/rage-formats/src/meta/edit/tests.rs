use super::*;

fn enc(code: Code, old: &[u8], text: &str) -> R<Vec<u8>> {
    encode(code, old, text, &Enums::from([(7, vec![(0xA1, 0), (0xA2, 2), (0xA1, 5)])]))
}

#[test]
fn whole_numbers_must_fit() {
    let byte = Code::Int { size: 1, signed: true };
    assert_eq!(enc(byte, &[0], "-128"), Ok(vec![0x80]));
    assert!(enc(byte, &[0], "128").is_err());
    let word = Code::Int { size: 4, signed: false };
    assert_eq!(enc(word, &[0; 4], "0xFF000001"), Ok(vec![1, 0, 0, 0xFF]));
    assert!(enc(word, &[0; 4], "-1").is_err());
    assert!(enc(word, &[0; 4], "1.5").is_err());
    let long = Code::Int { size: 8, signed: false };
    assert_eq!(enc(long, &[0; 8], "18446744073709551615"), Ok(vec![0xFF; 8]));
}

#[test]
fn every_half_float_reads_back() {
    for bits in 0..=u16::MAX {
        let v = f16_to_f32(bits);
        let old = bits.to_le_bytes();
        assert_eq!(enc(Code::Half, &old, &crate::xml::float(v)), Ok(old.to_vec()), "{bits:#x}");
    }
    assert!(enc(Code::Half, &[0, 0], "70000").is_err());
}

#[test]
fn floats_keep_what_the_text_does_not_say() {
    let nan = 0x7FC0_1234u32.to_le_bytes();
    assert_eq!(enc(Code::Float, &nan, "NaN"), Ok(nan.to_vec()));
    assert_eq!(enc(Code::Float, &[0; 4], "-0"), Ok((-0f32).to_le_bytes().to_vec()));
    assert!(enc(Code::Float, &[0; 4], "1e99").is_err());
    let short = f64::from(0.95f32).to_le_bytes();
    assert_eq!(enc(Code::Double, &short, "0.95"), Ok(short.to_vec()));
    assert_eq!(enc(Code::Double, &0.25f64.to_le_bytes(), "0.95"), Ok(0.95f64.to_le_bytes().to_vec()));
    let third = (1.0f64 / 3.0).to_le_bytes();
    assert_eq!(enc(Code::ShortenedDouble, &third, "0.33333334"), Ok(third.to_vec()));
    assert_eq!(enc(Code::ShortenedDouble, &third, "0.5"), Ok(0.5f64.to_le_bytes().to_vec()));
}

#[test]
fn enums_and_flags_go_by_name() {
    let e = Code::Enum { key: 7, size: 2 };
    assert_eq!(enc(e, &[9, 9], "hash_000000A2"), Ok(vec![2, 0]));
    // Two values of one name: the stored one stays.
    assert_eq!(enc(e, &[5, 0], "hash_000000A1"), Ok(vec![5, 0]));
    assert_eq!(enc(e, &[0, 0], "300"), Ok(vec![0x2C, 1]));
    assert!(enc(e, &[0, 0], "nothing").is_err());

    // Bit 7 has no name and is not shown: it stays.
    let some = Code::Flags { key: 7, size: 1, all: false };
    assert_eq!(enc(some, &[0x81], "hash_000000A2"), Ok(vec![0x84]));
    assert_eq!(enc(some, &[0x81], ""), Ok(vec![0x80]));
    assert!(enc(some, &[0], "bit3").is_err());
    let all = Code::Flags { key: 7, size: 4, all: true };
    assert_eq!(enc(all, &[0xFF; 4], "hash_000000A2 bit31"), Ok(vec![4, 0, 0, 0x80]));
    assert_eq!(enc(Code::Flags { key: 8, size: 4, all: false }, &[0; 4], "-1"), Ok(vec![0xFF; 4]));
    // More than fit into a number.
    let wide = Code::Flags { key: 7, size: 12, all: true };
    assert_eq!(enc(wide, &[0xFF; 12], "hash_000000A2 bit95"), Ok(vec![4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x80]));
    assert!(enc(wide, &[0; 12], "bit96").is_err());
}

#[test]
fn texts_stay_in_their_buffer() {
    let old = *b"abc\0\xCD\xCD";
    assert_eq!(enc(Code::FixedText(6), &old, "abc"), Ok(old.to_vec()));
    assert_eq!(enc(Code::FixedText(6), &old, "x"), Ok(b"x\0\0\0\xCD\xCD".to_vec()));
    assert_eq!(enc(Code::FixedText(6), &old, "abcde"), Ok(b"abcde\0".to_vec()));
    assert!(enc(Code::FixedText(6), &old, "abcdef").is_err());
    assert_eq!(enc(Code::FixedText(3), b"abc", "xyz"), Ok(b"xyz".to_vec()));

    let mut short = *b"abc\0\0\0\0\0\0\0\0\0\0\0\0\x83";
    let longer = enc(Code::ShortText, &short, "fifteen letters").unwrap();
    assert_eq!(longer, b"fifteen letters\x8F");
    short[..3].copy_from_slice(b"x\0\0");
    short[15] = 0x81;
    assert_eq!(enc(Code::ShortText, &longer, "x"), Ok(short.to_vec()));
    assert!(enc(Code::ShortText, &short, "sixteen letters!").is_err());
}

#[test]
fn counted_texts_may_change_their_length() {
    assert_eq!(enc(Code::CountedText, &[1, 0, b'a'], "bcd"), Ok(vec![3, 0, b'b', b'c', b'd']));
    assert_eq!(enc(Code::Content, &[2, 0, 0, 0, b'a', 0], "bc"), Ok(vec![3, 0, 0, 0, b'b', b'c', 0]));
    assert_eq!(enc(Code::Content, &[1, 0, 0, 0, b'a'], ""), Ok(vec![0; 4]));
}

#[test]
fn hex_and_hashes() {
    assert_eq!(enc(Code::Hex(2), &[0, 0], "0aFF"), Ok(vec![0x0A, 0xFF]));
    assert!(enc(Code::Hex(1), &[0], "0").is_err());
    assert!(enc(Code::Hex(1), &[0], "+1").is_err());
    assert_eq!(enc(Code::Hash, &[0; 4], "hash_00000102"), Ok(vec![2, 1, 0, 0]));
    assert_eq!(enc(Code::Hash, &[1; 4], ""), Ok(vec![0; 4]));
    assert_eq!(enc(Code::Hash64, &[0; 8], "hash_0000000000000102"), Ok(vec![2, 1, 0, 0, 0, 0, 0, 0]));
    assert!(enc(Code::Hash64, &[0; 8], "name").is_err());
    assert_eq!(enc(Code::Bool, &[0x20], "true"), Ok(vec![0x20]));
    assert_eq!(enc(Code::Bool, &[0x20], "False"), Ok(vec![0]));
}

#[test]
fn overlapping_patches_are_refused() {
    let patch = |at, byte| Patch { at, len: 2, bytes: vec![byte; 2] };
    assert_eq!(separate(vec![patch(4, 1), patch(0, 1), patch(4, 1)]).unwrap().len(), 2);
    assert!(separate(vec![patch(4, 1), patch(4, 2)]).is_err());
    assert!(separate(vec![patch(4, 1), patch(5, 1)]).is_err());
    assert_eq!(splice(b"abcdef", &[Patch { at: 2, len: 1, bytes: b"XYZ".to_vec() }]), b"abXYZdef");
}
