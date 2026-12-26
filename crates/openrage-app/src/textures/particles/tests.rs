use rage_formats::texture::{Dimension, Format};
use rage_formats::ytd::Stored;

use super::*;

const PAGE: usize = 0x2000;

fn texture(name: &str, side: u32, fill: u8) -> Texture {
    let t = Texture {
        name: name.into(),
        width: side,
        height: side,
        depth: 1,
        levels: 1,
        format: Format::BC1_UNORM,
        dimension: Dimension::Texture2D,
        usage: 20,
        data: Vec::new(),
    };
    Texture { data: vec![fill; t.expected_size().unwrap()], ..t }
}

/// A particle dictionary with the textures `smoke` and `spark`, and one particle rule `puff` using `smoke`:
/// a texture dictionary moved up by one page, with the particles in front of it. Also its page flags.
fn dictionary(layout: Layout) -> (Resource, (u32, u32)) {
    let textures = vec![texture("smoke", 32, 1), texture("spark", 16, 2)];
    let stored = textures.iter().map(|_| Stored { template: vec![0; layout.texture_size()], data_ptr: 0 }).collect();
    let version = if layout == Layout::Enhanced { 5 } else { 13 };
    let dict = TextureDictionary { textures, errors: Vec::new(), layout, version, root: vec![0; 64], stored };
    let file = rage_formats::ytd_write::rebuild(&dict).unwrap();
    let ytd = Resource::from_rsc7(&file).unwrap();
    assert_eq!(ytd.system.len(), PAGE);
    let at = |offset: usize| Resource::ROOT + offset as u64;
    let mut system = vec![0u8; PAGE];
    for word in ytd.system.as_chunks::<8>().0 {
        let value = u64::from_le_bytes(*word);
        let inside = (at(0)..at(PAGE)).contains(&value);
        system.extend((if inside { value + PAGE as u64 } else { value }).to_le_bytes());
    }
    let smoke = {
        let moved = Resource { version: 68, system: system.clone(), graphics: Vec::new() };
        let list = moved.u64(at(PAGE + 0x30)).unwrap();
        let named = |i: u64| moved.string(moved.u64(moved.u64(list + i * 8).unwrap() + 0x28).unwrap()).unwrap();
        let i = (0..2).find(|&i| named(i) == "smoke").unwrap();
        moved.u64(list + i * 8).unwrap()
    };
    let mut put = |offset: usize, bytes: &[u8]| system[offset..offset + bytes.len()].copy_from_slice(bytes);
    put(0x20, &at(PAGE).to_le_bytes());
    // The particle rules: one, whose name is at 0x120 and which uses the texture.
    put(0x38, &at(0x100).to_le_bytes());
    put(0x130, &at(0x180).to_le_bytes());
    put(0x138, &1u16.to_le_bytes());
    put(0x180, &at(0x200).to_le_bytes());
    put(0x320, &at(0x400).to_le_bytes());
    put(0x340, &smoke.to_le_bytes());
    put(0x400, b"puff\0");
    let graphics_flags = u32::from_le_bytes(file[12..16].try_into().unwrap());
    let flags = ((2 << 17) | (68 >> 4) << 28, (graphics_flags & 0x0FFF_FFFF) | (68 & 0xF) << 28);
    (Resource { version: 68, system, graphics: ytd.graphics }, flags)
}

fn textures(file: &[u8]) -> Vec<(String, u32, u8)> {
    let d = ypt::parse(&Resource::from_rsc7(file).unwrap()).unwrap();
    assert_eq!(d.particles, ["puff"]);
    let mut list: Vec<_> =
        d.textures.unwrap().textures.into_iter().map(|t| (t.name, t.width, *t.data.last().unwrap())).collect();
    list.sort();
    list
}

#[test]
fn textures_are_replaced_and_added_with_the_particles_kept() {
    for layout in [Layout::Legacy, Layout::Enhanced] {
        let (res, flags) = dictionary(layout);
        let set = |t| Edit::Set(t);
        let r = edit(&res, "a.ypt", flags, &[set(texture("SMOKE", 32, 9))]).unwrap();
        assert!(r.in_place);
        assert_eq!(textures(&r.file), [("smoke".into(), 32, 9), ("spark".into(), 16, 2)]);
        let r = edit(&res, "a.ypt", flags, &[set(texture("smoke", 128, 7)), set(texture("ash", 8, 5))]).unwrap();
        assert_eq!((r.in_place, r.replaced, r.added), (false, 1, 1));
        assert_eq!(textures(&r.file), [("ash".into(), 8, 5), ("smoke".into(), 128, 7), ("spark".into(), 16, 2)]);
    }
}

#[test]
fn a_texture_the_particles_use_is_not_removed() {
    let (res, flags) = dictionary(Layout::Legacy);
    assert_eq!(ypt::textures_in_use(&res).unwrap(), ["smoke"]);
    let error = edit(&res, "a.ypt", flags, &[Edit::Remove("Smoke".into())]).unwrap_err();
    assert!(error.to_string().contains("used by the particles"), "{error}");
    let r = edit(&res, "a.ypt", flags, &[Edit::Remove("spark".into())]).unwrap();
    assert_eq!(textures(&r.file), [("smoke".into(), 32, 1)]);
}

#[test]
fn the_check_of_the_writer_passes_on_a_made_up_dictionary() {
    let (res, flags) = dictionary(Layout::Enhanced);
    assert_eq!(check_writer(&res, flags).unwrap(), Some(Checked { textures: 2, in_use: 1, grown: true }));
    let none = Resource { version: 68, system: vec![0; PAGE], graphics: Vec::new() };
    assert_eq!(check_writer(&none, flags).unwrap(), None);
    assert!(edit(&none, "a.ypt", flags, &[]).unwrap_err().to_string().contains("no textures"));
}
