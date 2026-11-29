//! The decode limit: what it counts, and that a texture over it is read from a smaller level that fits.

use rage_formats::ttpf::{Pool, TtpfError};

use super::builder::{Chunk, Pool as Spec, Record, Scratch, tile_offset};

const RGBA8: u32 = 28;

/// A 64×64 texture with two levels, each in a stored chunk of its own: the 32×32 level in page 1, the
/// 64×64 one (four tiles) in pages 2 to 5. Element (x, y) of a level holds `[x, y, mark, 255]`.
fn two_levels() -> Spec {
    let mut small = vec![0u8; 4096];
    for (x, y) in (0..32).flat_map(|x| (0..32).map(move |y| (x, y))) {
        let at = tile_offset(x, y);
        small[at..at + 4].copy_from_slice(&[x as u8, y as u8, 0xB1, 255]);
    }
    let mut large = vec![0u8; 4 * 4096];
    for (x, y) in (0..64).flat_map(|x| (0..64).map(move |y| (x, y))) {
        let at = ((y / 32) * 2 + x / 32) * 4096 + tile_offset(x % 32, y % 32);
        large[at..at + 4].copy_from_slice(&[x as u8, y as u8, 0xA0, 255]);
    }
    Spec {
        chunks: vec![Chunk { codec: 0, page: 1, bytes: small }, Chunk { codec: 0, page: 2, bytes: large }],
        end_page: 6,
        records: vec![Record::plain(64, 64, 2, RGBA8, 1)],
        keys: vec![0x100],
    }
}

fn limited(dir: &Scratch, limit: usize) -> Pool {
    Pool::open(&dir.path("p.ttpf")).unwrap().with_decode_limit(limit)
}

fn written(spec: &Spec) -> Scratch {
    let dir = Scratch::new();
    dir.write("p.ttpf", &spec.build());
    dir
}

#[test]
fn the_bytes_of_a_stored_chunk_count_once() {
    let dir = written(&two_levels());
    // The 64×64 level: its 16 KiB of pixels, and its chunk's 16 KiB, which need no second buffer.
    let t = limited(&dir, 2 * 16384).texture(0, None).unwrap();
    assert_eq!((t.width, t.height), (64, 64));
}

#[test]
fn a_level_over_the_limit_gives_way_to_the_largest_smaller_one_that_fits() {
    let dir = written(&two_levels());
    let t = limited(&dir, 20000).texture(0, None).unwrap();
    assert_eq!((t.width, t.height, t.levels, t.data.len()), (32, 32, 1, 4096));
    assert_eq!(&t.data[(5 * 32 + 3) * 4..][..4], [3, 5, 0xB1, 255]);
    let t = limited(&dir, 20000).texture_with_mips(0, None).unwrap();
    assert_eq!((t.width, t.levels), (32, 1));
}

#[test]
fn a_texture_fails_only_when_not_even_its_smallest_level_fits() {
    let dir = written(&two_levels());
    // The 32×32 level: 4 KiB of pixels and 4 KiB of its chunk.
    assert!(limited(&dir, 8192).texture(0, None).is_ok());
    assert!(matches!(limited(&dir, 5000).texture(0, None), Err(TtpfError::TooLarge { needed: 8192, limit: 5000 })));
    assert!(matches!(limited(&dir, 4000).texture(0, None), Err(TtpfError::TooLarge { needed: 4096, limit: 4000 })));
}

#[test]
fn a_smaller_level_that_cannot_be_read_ends_the_mip_chain() {
    let mut spec = two_levels();
    spec.chunks[0] = Chunk { codec: 8, page: 1, bytes: vec![0xFF; 64] };
    let dir = written(&spec);
    let t = limited(&dir, usize::MAX).texture_with_mips(0, None).unwrap();
    assert_eq!((t.width, t.levels, t.data.len()), (64, 1, 16384));
    assert_eq!(&t.data[(9 * 64 + 40) * 4..][..4], [40, 9, 0xA0, 255]);
}

#[test]
fn errors_over_the_limit_are_one_kind_whatever_they_needed() {
    let a = TtpfError::TooLarge { needed: 5000, limit: 4096 };
    let b = TtpfError::TooLarge { needed: 90000, limit: 4096 };
    assert_ne!(a.to_string(), b.to_string());
    assert_eq!(a.kind(), b.kind());
    assert_eq!(a.kind(), "more than the decode limit of 4096 bytes");
    assert_eq!(TtpfError::Unsupported("x".into()).kind(), "x");
}
