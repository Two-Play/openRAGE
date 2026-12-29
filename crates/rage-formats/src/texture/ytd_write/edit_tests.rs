use rage_resource::Resource;

use super::*;
use crate::texture::{Dimension, Format};
use crate::ytd::{Stored, parse};

fn texture(name: &str, size: u32, format: Format, fill: u8) -> Texture {
    let t = Texture {
        name: name.into(),
        width: size,
        height: size,
        depth: 1,
        levels: 1,
        format,
        dimension: Dimension::Texture2D,
        usage: 20,
        data: Vec::new(),
    };
    let n = t.expected_size().unwrap();
    Texture { data: vec![fill; n], ..t }
}

fn dictionary(layout: Layout, textures: Vec<Texture>, pages_info: bool) -> TextureDictionary {
    let mut root = vec![0u8; 64];
    root[8] = pages_info as u8;
    TextureDictionary {
        stored: textures.iter().map(|_| Stored { template: vec![0; layout.texture_size()], data_ptr: 0 }).collect(),
        textures,
        errors: Vec::new(),
        layout,
        version: if layout == Layout::Enhanced { 5 } else { 13 },
        root,
    }
}

fn sample(layout: Layout) -> TextureDictionary {
    dictionary(
        layout,
        vec![texture("alpha", 8, Format::BC1_UNORM, 1), texture("beta", 4, Format::B8G8R8A8_UNORM, 2)],
        true,
    )
}

fn flags(file: &[u8]) -> (u32, u32) {
    let word = |i: usize| u32::from_le_bytes(file[i..i + 4].try_into().unwrap());
    (word(8), word(12))
}

/// A rebuilt dictionary as the resource a reader would see, with its parsed form and page flags.
fn written(layout: Layout) -> (Resource, TextureDictionary, (u32, u32)) {
    let file = rebuild(&sample(layout)).unwrap();
    let res = Resource::from_rsc7(&file).unwrap();
    let dict = parse(&res).unwrap();
    (res, dict, flags(&file))
}

fn find<'a>(d: &'a TextureDictionary, name: &str) -> &'a Texture {
    d.textures.iter().find(|t| t.name == name).unwrap()
}

#[test]
fn the_name_hash_ignores_case_and_hashes_nothing_to_zero() {
    assert_eq!(name_hash(""), 0);
    assert_eq!(name_hash("AdDeR"), name_hash("adder"));
    assert_ne!(name_hash("adder"), name_hash("adders"));
}

#[test]
fn usage_is_guessed_from_the_name() {
    for name in ["rock_n", "ROCK_N", "rock_normal_map"] {
        assert_eq!(guess_usage(name), 22, "{name}");
    }
    for name in ["rock_s", "rock_spec_a"] {
        assert_eq!(guess_usage(name), 23, "{name}");
    }
    for name in ["rock", "snow", "n_rock"] {
        assert_eq!(guess_usage(name), 20, "{name}");
    }
}

#[test]
fn block_counts_of_uncompressed_cube_and_volume_textures() {
    let t = |depth, levels, format| Texture { depth, levels, ..texture("t", 4, format, 0) };
    assert_eq!(gen9_block_count(&t(1, 3, Format::R8G8B8A8_UNORM)), 16 + 4 + 1);
    assert_eq!(gen9_block_count(&t(6, 1, Format::BC1_UNORM)), 6);
    assert_eq!(gen9_block_count(&t(0, 2, Format::BC1_UNORM)), 2);
}

#[test]
fn a_dictionary_with_unreadable_textures_is_not_rewritten() {
    let mut dict = sample(Layout::Legacy);
    dict.errors.push("texture #2: broken".into());
    let err = rebuild(&dict).unwrap_err();
    assert_eq!(err.to_string(), "dictionary has unreadable textures (texture #2: broken); refusing to rewrite it");
    let res = Resource { version: 13, system: Vec::new(), graphics: Vec::new() };
    assert!(apply(&res, 0, 0, &dict, &[]).is_err());
}

#[test]
fn pixel_data_shorter_than_the_format_requires_is_refused() {
    let (res, dict, (sf, gf)) = written(Layout::Legacy);
    let short = Texture { data: vec![0; 3], ..texture("alpha", 8, Format::BC1_UNORM, 0) };
    let err = apply(&res, sf, gf, &dict, &[Edit::Set(short)]).unwrap_err();
    assert_eq!(err.to_string(), "alpha: pixel data is shorter than its format and size require");
    let odd = Texture { format: Format(200), ..texture("alpha", 8, Format::BC1_UNORM, 0) };
    assert!(apply(&res, sf, gf, &dict, &[Edit::Set(odd)]).is_err());
}

#[test]
fn removing_a_missing_texture_names_it() {
    let (res, dict, (sf, gf)) = written(Layout::Legacy);
    let err = apply(&res, sf, gf, &dict, &[Edit::Remove("nope".into())]).unwrap_err();
    assert_eq!(err.to_string(), "nope: no such texture");
}

#[test]
fn no_edits_is_an_in_place_edit_that_changes_nothing() {
    let (res, dict, (sf, gf)) = written(Layout::Enhanced);
    let r = apply(&res, sf, gf, &dict, &[]).unwrap();
    assert!(r.in_place);
    assert_eq!((r.replaced, r.added, r.removed), (0, 0, 0));
    assert_eq!(Resource::from_rsc7(&r.file).unwrap().system, res.system);
    assert_eq!(Resource::from_rsc7(&r.file).unwrap().graphics, res.graphics);
}

#[test]
fn an_in_place_edit_counts_every_replacement_and_keeps_the_layout() {
    let (res, dict, (sf, gf)) = written(Layout::Legacy);
    let edits = [
        Edit::Set(texture("alpha", 8, Format::BC1_UNORM, 8)),
        Edit::Set(texture("BETA", 4, Format::B8G8R8A8_UNORM, 9)),
    ];
    let r = apply(&res, sf, gf, &dict, &edits).unwrap();
    assert!(r.in_place);
    assert_eq!((r.replaced, r.added, r.removed), (2, 0, 0));
    let back = Resource::from_rsc7(&r.file).unwrap();
    assert_eq!(back.system, res.system);
    let d = parse(&back).unwrap();
    assert_eq!((find(&d, "alpha").data[0], find(&d, "beta").data[0]), (8, 9));
}

#[test]
fn a_different_mip_count_or_size_forces_a_rebuild() {
    let (res, dict, (sf, gf)) = written(Layout::Legacy);
    let more_levels = Texture { levels: 2, data: vec![5; 40], ..texture("alpha", 8, Format::BC1_UNORM, 5) };
    let r = apply(&res, sf, gf, &dict, &[Edit::Set(more_levels)]).unwrap();
    assert!(!r.in_place);
    let d = parse(&Resource::from_rsc7(&r.file).unwrap()).unwrap();
    assert_eq!(find(&d, "alpha").levels, 2);
    let r = apply(&res, sf, gf, &dict, &[Edit::Set(texture("alpha", 16, Format::BC1_UNORM, 5))]).unwrap();
    assert!(!r.in_place);
}

#[test]
fn a_replacement_keeps_the_stored_name_and_usage_when_it_has_none() {
    let (res, dict, (sf, gf)) = written(Layout::Enhanced);
    let new = Texture { usage: 0, ..texture("ALPHA", 16, Format::BC3_UNORM, 5) };
    let r = apply(&res, sf, gf, &dict, &[Edit::Set(new)]).unwrap();
    let d = parse(&Resource::from_rsc7(&r.file).unwrap()).unwrap();
    let alpha = find(&d, "alpha");
    assert_eq!((alpha.usage, alpha.width, alpha.format), (20, 16, Format::BC3_UNORM));
    assert!(d.textures.iter().all(|t| t.name != "ALPHA"));
}

#[test]
fn an_added_texture_without_a_usage_gets_one_from_its_name() {
    let (res, dict, (sf, gf)) = written(Layout::Legacy);
    let edits = [
        Edit::Set(Texture { usage: 0, ..texture("rock_n", 4, Format::BC1_UNORM, 1) }),
        Edit::Set(Texture { usage: 0, ..texture("rock_s", 4, Format::BC1_UNORM, 1) }),
        Edit::Set(Texture { usage: 0, ..texture("rock", 4, Format::BC1_UNORM, 1) }),
        Edit::Set(Texture { usage: 24, ..texture("glow", 4, Format::BC1_UNORM, 1) }),
    ];
    let r = apply(&res, sf, gf, &dict, &edits).unwrap();
    assert_eq!((r.replaced, r.added, r.removed), (0, 4, 0));
    let d = parse(&Resource::from_rsc7(&r.file).unwrap()).unwrap();
    let usage: Vec<_> = ["rock_n", "rock_s", "rock", "glow"].iter().map(|n| find(&d, n).usage).collect();
    assert_eq!(usage, [22, 23, 20, 24]);
}

#[test]
fn the_rebuilt_hash_list_is_sorted() {
    let (res, dict, (sf, gf)) = written(Layout::Enhanced);
    let edits =
        [Edit::Set(texture("gamma", 4, Format::BC1_UNORM, 1)), Edit::Set(texture("delta", 4, Format::BC1_UNORM, 1))];
    let r = apply(&res, sf, gf, &dict, &edits).unwrap();
    let d = parse(&Resource::from_rsc7(&r.file).unwrap()).unwrap();
    let hashes: Vec<u32> = d.textures.iter().map(|t| name_hash(&t.name)).collect();
    assert!(hashes.windows(2).all(|w| w[0] <= w[1]), "{hashes:?}");
    assert_eq!(d.textures.len(), 4);
}

fn rename(from: &str, to: &str) -> Edit {
    Edit::Rename { from: from.into(), to: to.into() }
}

#[test]
fn a_new_dictionary_can_be_empty_and_then_gets_textures() {
    for (layout, size) in [(Layout::Legacy, 0x90), (Layout::Enhanced, 0x80)] {
        let file = create(layout, &[]).unwrap();
        let res = Resource::from_rsc7(&file).unwrap();
        let empty = parse(&res).unwrap();
        assert!(empty.textures.is_empty() && empty.errors.is_empty());
        // The game's empty dictionaries have no lists, a reference count of one and a pages-info block.
        assert_eq!(empty.root[0x18..0x40], [&[1][..], &[0; 39]].concat());
        assert!(res.bytes(res.u64(Resource::ROOT + 8).unwrap(), 16).is_ok());

        let (f, g) = flags(&file);
        let new = [texture("rock", 64, Format::BC1_UNORM, 1), texture("rock_n", 32, Format::B8G8R8A8_UNORM, 2)];
        let r = apply(&res, f, g, &empty, &new.clone().map(Edit::Set)).unwrap();
        assert_eq!((r.added, r.in_place), (2, false));
        let dict = parse(&Resource::from_rsc7(&r.file).unwrap()).unwrap();
        assert!(dict.errors.is_empty(), "{:?}", dict.errors);
        for want in &new {
            let got = find(&dict, &want.name);
            assert_eq!((got.width, got.format, &got.data), (want.width, want.format, &want.data));
        }
        assert!(dict.stored.iter().all(|s| s.template.len() == size && s.template[..8] != [0; 8]));
    }
}

#[test]
fn the_structure_of_a_texture_without_a_template_is_that_of_the_games_own() {
    // What the writer does not fill in, as the game's own dictionaries have it.
    let t = texture("rock", 64, Format::BC1_UNORM, 1);
    let legacy = new_structure(Layout::Legacy, &t);
    assert_eq!(legacy[..8], 0x1_4061_7568u64.to_le_bytes());
    assert_eq!((&legacy[0x30..0x34], &legacy[0x40..0x44]), (&[1, 0, 0x80, 0][..], &[0x40, 0xB0, 0, 0x20][..]));
    let enhanced = new_structure(Layout::Enhanced, &t);
    assert_eq!(enhanced[..8], 0x1_406B_7940u64.to_le_bytes());
    assert_eq!(enhanced[0x10..0x14], 0x26_0208u32.to_le_bytes());
    let plain = new_structure(Layout::Enhanced, &texture("rock", 64, Format::B8G8R8A8_UNORM, 1));
    assert_eq!(plain[0x10..0x14], 0x26_0228u32.to_le_bytes());
    assert_eq!((&enhanced[0x1E..0x21], enhanced[0x26], enhanced[0x44]), (&[1, 0, 0xFF][..], 1, 2));
    assert_eq!(enhanced[0x58..0x60], 0x1_406B_77D8u64.to_le_bytes());
    assert_eq!(enhanced[0x68..0x70], [0x41, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]);
}

#[test]
fn a_renamed_texture_keeps_everything_else_and_is_found_by_its_new_name() {
    for layout in [Layout::Legacy, Layout::Enhanced] {
        let (res, dict, (f, g)) = written(layout);
        let r = apply(&res, f, g, &dict, &[rename("ALPHA", "a much longer name")]).unwrap();
        assert!(!r.in_place);
        let new = Resource::from_rsc7(&r.file).unwrap();
        let after = parse(&new).unwrap();
        let (was, is) = (find(&dict, "alpha"), find(&after, "a much longer name"));
        assert_eq!((was.width, was.format, &was.data), (is.width, is.format, &is.data));
        assert_eq!(find(&after, "beta").data, find(&dict, "beta").data);
        assert_eq!(after.textures.len(), 2);
        // The game searches the sorted hashes.
        let hashes = new.u64(Resource::ROOT + 0x20).unwrap();
        for (i, t) in after.textures.iter().enumerate() {
            assert_eq!(new.u32(hashes + i as u64 * 4).unwrap(), name_hash(&t.name));
        }
        assert!(after.textures.is_sorted_by_key(|t| name_hash(&t.name)));
    }
}

#[test]
fn names_that_are_taken_missing_or_unusable_are_refused() {
    let (res, dict, (f, g)) = written(Layout::Legacy);
    let refused = |edit: Edit| apply(&res, f, g, &dict, &[edit]).unwrap_err().to_string();
    assert!(refused(rename("alpha", "BETA")).to_lowercase().contains("beta"));
    assert!(refused(rename("gamma", "delta")).contains("gamma"));
    refused(rename("alpha", ""));
    refused(rename("alpha", "a\nb"));
    // Only the case differs: the same texture.
    apply(&res, f, g, &dict, &[rename("alpha", "Alpha")]).unwrap();
}

#[test]
fn removing_the_last_texture_leaves_an_empty_dictionary() {
    let dict = dictionary(Layout::Enhanced, vec![texture("a", 4, Format::BC1_UNORM, 1)], true);
    let res = Resource { version: 5, system: Vec::new(), graphics: Vec::new() };
    let r = apply(&res, 0, 0, &dict, &[Edit::Remove("A".into())]).unwrap();
    assert_eq!((r.replaced, r.added, r.removed, r.in_place), (0, 0, 1, false));
    let d = parse(&Resource::from_rsc7(&r.file).unwrap()).unwrap();
    assert!(d.textures.is_empty() && d.errors.is_empty());
}

#[test]
fn a_legacy_dictionary_cannot_hold_dxgi_only_formats() {
    let dict = dictionary(Layout::Legacy, vec![texture("a", 4, Format::BC6H_UF16, 1)], true);
    let err = rebuild(&dict).unwrap_err();
    assert_eq!(err.to_string(), "a: BC6H_UF16 is not available in GTA V Legacy");
}

#[test]
fn a_new_srgb_texture_is_stored_as_each_edition_can() {
    for (srgb, plain) in [
        (Format::BC1_UNORM_SRGB, Format::BC1_UNORM),
        (Format::BC3_UNORM_SRGB, Format::BC3_UNORM),
        (Format::BC7_UNORM_SRGB, Format::BC7_UNORM),
        (Format::R8G8B8A8_UNORM_SRGB, Format::R8G8B8A8_UNORM),
    ] {
        let new = texture("new", 8, srgb, 5);
        // Legacy has no sRGB formats: the same bytes under the plain one. Enhanced keeps the flag.
        for (layout, stored) in [(Layout::Legacy, plain), (Layout::Enhanced, srgb)] {
            let (res, dict, (system, graphics)) = written(layout);
            let r = apply(&res, system, graphics, &dict, &[Edit::Set(new.clone())]).unwrap();
            let back = parse(&Resource::from_rsc7(&r.file).unwrap()).unwrap();
            let got = find(&back, "new");
            assert_eq!((got.format, &got.data), (stored, &new.data), "{layout:?}");
        }
    }
}

#[test]
fn an_enhanced_dictionary_keeps_dxgi_only_formats() {
    let dict = dictionary(Layout::Enhanced, vec![texture("a", 4, Format::BC6H_UF16, 1)], true);
    let d = parse(&Resource::from_rsc7(&rebuild(&dict).unwrap()).unwrap()).unwrap();
    assert_eq!(d.textures[0].format, Format::BC6H_UF16);
}

#[test]
fn rdr2_and_gta4_dictionaries_cannot_be_rebuilt() {
    let rdr2 = rebuild(&dictionary(Layout::Rdr2, vec![texture("a", 4, Format::BC1_UNORM, 1)], true)).unwrap_err();
    assert_eq!(rdr2.to_string(), "Red Dead Redemption 2 dictionaries are written by ytd_rdr2");
    let gta4 = rebuild(&dictionary(Layout::Gta4, vec![texture("a", 4, Format::BC1_UNORM, 1)], true)).unwrap_err();
    assert_eq!(gta4.to_string(), "GTA IV texture dictionaries cannot be written yet");
}

#[test]
fn a_texture_in_an_unsupported_format_cannot_be_rebuilt() {
    let t = Texture { format: Format(200), data: vec![0; 16], ..texture("a", 4, Format::BC1_UNORM, 1) };
    let err = rebuild(&dictionary(Layout::Enhanced, vec![t], true)).unwrap_err();
    assert_eq!(err.to_string(), "a: unsupported format");
}

#[test]
fn a_dictionary_without_a_pages_info_block_is_rebuilt_without_one() {
    let with = rebuild(&dictionary(Layout::Legacy, vec![texture("a", 4, Format::BC1_UNORM, 1)], true)).unwrap();
    let without = rebuild(&dictionary(Layout::Legacy, vec![texture("a", 4, Format::BC1_UNORM, 1)], false)).unwrap();
    let info = |f: &[u8]| Resource::from_rsc7(f).unwrap().u64(Resource::ROOT + 8).unwrap();
    assert_ne!(info(&with), 0);
    assert_eq!(info(&without), 0);
    assert_eq!(parse(&Resource::from_rsc7(&without).unwrap()).unwrap().textures.len(), 1);
}

#[test]
fn legacy_fields_hold_size_stride_format_and_usage() {
    let mut t = vec![0u8; 144];
    let tex = Texture { depth: 1, levels: 2, usage: 0x2B, ..texture("a", 8, Format::B8G8R8A8_UNORM, 0) };
    write_fields(Layout::Legacy, &mut t, &tex, false).unwrap();
    assert_eq!(&t[0x50..0x58], &[8, 0, 8, 0, 1, 0, 32, 0]);
    assert_eq!(u32::from_le_bytes(t[0x58..0x5C].try_into().unwrap()), 21);
    assert_eq!(t[0x5D], 2);
    assert_eq!(u32::from_le_bytes(t[0x40..0x44].try_into().unwrap()), 0x0B);
}

#[test]
fn enhanced_fields_hold_blocks_size_format_and_usage() {
    let mut t = vec![0u8; 128];
    t[0x40..0x44].copy_from_slice(&0xFFE0u32.to_le_bytes());
    let tex = Texture { levels: 3, usage: 22, ..texture("a", 16, Format::BC7_UNORM, 0) };
    write_fields(Layout::Enhanced, &mut t, &tex, true).unwrap();
    assert_eq!(u32::from_le_bytes(t[0x08..0x0C].try_into().unwrap()), 16 + 4 + 1);
    assert_eq!(u32::from_le_bytes(t[0x0C..0x10].try_into().unwrap()), 16);
    assert_eq!(&t[0x18..0x1E], &[16, 0, 16, 0, 1, 0]);
    assert_eq!((t[0x1F], t[0x22]), (98, 3));
    assert_eq!(u32::from_le_bytes(t[0x40..0x44].try_into().unwrap()), 0xFFF6);
}

#[test]
fn a_zero_usage_leaves_the_stored_usage_alone_unless_the_texture_is_new() {
    let tex = Texture { usage: 0, ..texture("a", 4, Format::BC1_UNORM, 0) };
    let mut old = vec![0u8; 128];
    old[0x40] = 0x15;
    write_fields(Layout::Enhanced, &mut old, &tex, false).unwrap();
    assert_eq!(old[0x40], 0x15);
    write_fields(Layout::Enhanced, &mut old, &tex, true).unwrap();
    assert_eq!(old[0x40], 0);
}
