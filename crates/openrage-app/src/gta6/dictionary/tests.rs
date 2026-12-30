use std::path::PathBuf;

use rage_formats::texture::Format;

use super::*;

const SYSTEM: u64 = 0x5000_0000;

/// A dictionary with one texture, "tile": 64×64 pixels of 4 bytes, in the form Extract saves it.
fn loose_file() -> Vec<u8> {
    let mut data = vec![0u8; 0x100 + 0x4000];
    let mut put = |at: usize, v: u64| data[at..at + 8].copy_from_slice(&v.to_le_bytes());
    put(8, SYSTEM + 0xf0);
    put(48, SYSTEM + 0xe0);
    put(56, 1);
    put(0xe0, SYSTEM + 0x40);
    put(0x48, 0x1000);
    put(0x58, 0x6000_0000);
    put(0x70, SYSTEM + 0xa0);
    put(0xa8, u64::from_le_bytes(*b"tile\0\0\0\0"));
    data[0x78..0x83].copy_from_slice(&[64, 0, 64, 0, 1, 0, 1, 28, 5, 0, 1]);
    for (i, byte) in data[0x100..].iter_mut().enumerate() {
        *byte = (i * 13 + i / 97) as u8;
    }
    let trailer = loose::Trailer {
        prefix: [0; 16],
        system_flags: 0x100,
        graphics_flags: 0x4000,
        type_id: 0,
        name_hash64: None,
        name_hash32: None,
    };
    [&data[..], &trailer.encode()].concat()
}

struct Loose(PathBuf, Rpf9);

impl Loose {
    fn new(name: &str) -> Loose {
        let path = std::env::temp_dir().join(format!("openrage-gta6-td-{name}-{}.#td", std::process::id()));
        std::fs::write(&path, loose_file()).unwrap();
        let rpf = Rpf9::open_loose(&path).unwrap();
        Loose(path, rpf)
    }

    fn texture(&self) -> Texture {
        crate::textures::gta6_dictionary(&self.1, 0).unwrap().textures.remove(0)
    }
}

impl Drop for Loose {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[test]
fn only_the_changed_pixels_of_a_replaced_texture_change() {
    let game = Loose::new("replace");
    let old = game.texture();
    let mut rgba = old.to_rgba().unwrap();
    let same = texture_from_picture(&old, (64, 64), &rgba, &ImportOptions::default()).unwrap();
    assert!(edit(&game.1, 0, "a.#td", &[Edit::Set(same)]).unwrap().file == loose_file());
    rgba[4 * 65] ^= 0x55;
    let new = texture_from_picture(&old, (64, 64), &rgba, &ImportOptions::default()).unwrap();
    let file = edit(&game.1, 0, "a.#td", &[Edit::Set(new)]).unwrap().file;
    assert_eq!(file.iter().zip(loose_file()).filter(|(a, b)| *a != b).count(), 1);
}

#[test]
fn what_does_not_fit_is_refused() {
    let game = Loose::new("refuse");
    let old = game.texture();
    let removed = edit(&game.1, 0, "a.#td", &[Edit::Remove("tile".into())]).unwrap_err();
    assert!(removed.to_string().contains("not removed"));
    let small = texture_from_picture(&old, (4, 4), &[0; 64], &ImportOptions::default()).unwrap_err();
    assert!(small.to_string().contains("choose the size"), "{small}");
    let other = ImportOptions { codec: Some(Codec::Bc1), ..Default::default() };
    let other = texture_from_picture(&old, (64, 64), &[0; 0x4000], &other).unwrap_err();
    assert!(other.to_string().contains("must stay so"), "{other}");
    let added = texture_from_file(None, "new", Path::new("new.png"), &ImportOptions::default()).unwrap_err();
    assert!(added.to_string().contains("not added"), "{added}");
}

#[test]
fn blocks_the_picture_leaves_alone_keep_their_bytes_in_all_levels() {
    // 16×16 in BC1 with three levels: 16, 4 and 1 blocks.
    let data: Vec<u8> = (0..21u8).flat_map(|i| [i, 0xf8, i, 0, i, 0x1b, i, 0xe4]).collect();
    let old = Texture {
        name: "blocks".into(),
        width: 16,
        height: 16,
        depth: 1,
        levels: 3,
        format: Format::BC1_UNORM,
        dimension: Dimension::Texture2D,
        usage: 0,
        data,
    };
    let mut rgba = old.to_rgba().unwrap();
    // The last pixel: the last block of every level.
    let last = rgba.len() - 4;
    rgba[last..].copy_from_slice(&[0, 255, 0, 255]);
    let new = texture_from_picture(&old, (16, 16), &rgba, &ImportOptions::default()).unwrap();
    let changed: Vec<usize> = (0..21).filter(|i| old.data[i * 8..i * 8 + 8] != new.data[i * 8..i * 8 + 8]).collect();
    assert_eq!(changed, [15, 19, 20]);
}
