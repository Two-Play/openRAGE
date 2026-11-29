//! How a member's stored bytes become its data: whole members and members cut into chunks.

use std::io::Cursor;

use flate2::Compression;
use flate2::write::{DeflateEncoder, ZlibEncoder};

use super::*;

fn member(data: &[u8]) -> Member<'static, Cursor<Vec<u8>>> {
    Member { file: Cursor::new(data.to_vec()), start: 0, len: data.len() as u64, at: 0, cipher: None }
}

fn deflate(data: &[u8]) -> Vec<u8> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data).unwrap();
    encoder.finish().unwrap()
}

fn zlib(data: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data).unwrap();
    encoder.finish().unwrap()
}

/// A member of layout 1 (one raw DEFLATE stream) whose index says it decodes to `size` bytes.
fn whole(stored: &[u8], size: u64) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let written = copy_whole(&mut member(stored), (1, false), size, &mut out)?;
    assert_eq!(written, out.len() as u64);
    Ok(out)
}

fn text() -> Vec<u8> {
    b"a member of one raw DEFLATE stream, padded like the member, a member".repeat(30)
}

#[test]
fn a_raw_deflate_member_is_padded_to_sixteen_bytes() {
    let text = text();
    let data = deflate(&text);
    assert_ne!(data.len() % 16, 0, "the test needs a stream that is not aligned by itself");
    let mut padded = data.clone();
    padded.resize(data.len().next_multiple_of(16), 0);
    assert_eq!(whole(&padded, text.len() as u64).as_deref(), Ok(&text[..]));
    // Stored bytes that end with the stream, not on the next multiple of 16, disagree with the index.
    assert_eq!(whole(&data, text.len() as u64), Err("compressed stream size differs from the index".into()));
}

#[test]
fn a_raw_deflate_member_must_decode_to_the_size_of_the_index() {
    let text = text();
    let mut padded = deflate(&text);
    padded.resize(padded.len().next_multiple_of(16), 0);
    let size = text.len() as u64;
    assert_eq!(whole(&padded, size + 1), Err("decoded size differs from the index".into()));
    assert_eq!(whole(&padded, size - 1), Err("decoded data is longer than the index says".into()));
}

#[test]
fn an_empty_member_decodes_to_nothing() {
    assert_eq!(whole(&[], 0), Ok(Vec::new()));
    assert!(whole(&[], 1).is_err());
}

#[test]
fn a_stored_member_is_copied_as_it_is() {
    let mut out = Vec::new();
    assert_eq!(copy_whole(&mut member(b"plain bytes, padded"), (0, false), 11, &mut out), Ok(11));
    assert_eq!(out, b"plain bytes");
    let refused = copy_whole(&mut member(b"short"), (0, false), 11, &mut Vec::new());
    assert_eq!(refused, Err("storage layout 0 is not supported".into()));
    let resource = copy_whole(&mut member(b"plain bytes"), (1, true), 11, &mut Vec::new());
    assert_eq!(resource, Err("storage layout 1 is not supported".into()));
}

fn chunked(stored: &[u8], chunks: &[Chunk], size: u64) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    assert_eq!(copy_chunks(&mut member(stored), chunks, size, &mut out)?, size);
    Ok(out)
}

#[test]
fn chunks_are_not_padded_and_follow_each_other_in_the_output() {
    let first = b"the first chunk, packed with zlib, the first chunk".repeat(5);
    let packed = zlib(&first);
    assert_ne!(packed.len() % 16, 0, "the test needs a chunk that is not aligned by itself");
    let mut stored = packed.clone();
    stored.extend_from_slice(b"then plain");
    let chunks = [
        Chunk { offset: 0, stored: packed.len() as u64, size: first.len() as u64, zlib: true },
        Chunk { offset: packed.len() as u64, stored: 10, size: 10, zlib: false },
    ];
    let size = first.len() as u64 + 10;
    let mut expected = first.clone();
    expected.extend_from_slice(b"then plain");
    assert_eq!(chunked(&stored, &chunks, size), Ok(expected));
}

#[test]
fn chunks_that_disagree_with_the_member_are_refused() {
    let plain = |offset, stored, size| Chunk { offset, stored, size, zlib: false };
    let data = b"0123456789";
    assert_eq!(chunked(data, &[plain(0, 4, 4)], 5), Err("chunk sizes do not add up to the member size".into()));
    assert_eq!(chunked(data, &[plain(8, 4, 4)], 4), Err("a chunk lies outside its member".into()));
    assert_eq!(chunked(data, &[plain(u64::MAX, 4, 4)], 4), Err("a chunk lies outside its member".into()));
    assert_eq!(chunked(data, &[plain(0, 3, 4)], 4), Err("decoded size differs from the index".into()));
    assert_eq!(chunked(data, &[plain(0, 4, 4), plain(4, 6, 6)], 10), Ok(data.to_vec()));
}
