use rage_resource::builder::{Builder, Segment};
use rage_resource::rsc5;

use super::*;

const ALL: [Layout; 4] = [Layout::Gta4, Layout::Legacy, Layout::Enhanced, Layout::Rdr2];

/// Where the made-up models have their parts.
const SHADER: u64 = Resource::ROOT + 0x200;
const REFERENCE: u64 = Resource::ROOT + 0x300;
const NAME: u64 = Resource::ROOT + 0x380;
const OWN: u64 = Resource::ROOT + 0x400;
const BLOCK: u64 = Resource::ROOT + 0x600;

struct Memory(Vec<u8>);

impl Memory {
    fn put(&mut self, at: u64, bytes: &[u8]) {
        let at = (at - Resource::ROOT) as usize;
        self.0[at..at + bytes.len()].copy_from_slice(bytes);
    }

    fn u32(&mut self, at: u64, v: u32) {
        self.put(at, &v.to_le_bytes());
    }

    fn u64(&mut self, at: u64, v: u64) {
        self.put(at, &v.to_le_bytes());
    }

    fn floats(&mut self, at: u64, v: [f32; 4]) {
        for (i, v) in (0..).zip(v) {
            self.put(at + i * 4, &v.to_le_bytes());
        }
    }
}

/// How often the numbers are in the file.
fn number_copies(layout: Layout) -> u64 {
    match layout {
        Layout::Gta4 | Layout::Legacy => 1,
        Layout::Enhanced => 12,
        Layout::Rdr2 => 8,
        Layout::Gta6 => 1,
    }
}

/// A model whose one shader has a texture of another file (`old_texture`) and the numbers 1, 2, 3 and none. It
/// carries the texture `inside`.
fn memory(layout: Layout) -> Memory {
    let mut m = Memory(vec![0; 0x2000]);
    let root = Resource::ROOT;
    let (group, list, dict, textures) = (root + 0x100, root + 0x140, root + 0x160, root + 0x1C0);
    m.put(NAME, if layout == Layout::Gta4 { b"pack:/old_texture.dds\0" } else { b"old_texture\0" });
    m.put(NAME + 0x20, b"inside\0");
    m.put(NAME + 0x30, b"gta_normal\0");
    m.put(NAME + 0x40, b"gta_normal.sps\0");
    if layout == Layout::Gta4 {
        m.u32(root + 0x08, group as u32);
        m.u32(group + 0x04, dict as u32);
        m.u32(group + 0x08, list as u32);
        m.u32(group + 0x0C, 0x0001_0001);
        m.u32(list, SHADER as u32);
        m.u32(dict + 0x18, textures as u32);
        m.u32(dict + 0x1C, 0x0001_0001);
        m.u32(textures, OWN as u32);
        m.u32(REFERENCE + 0x14, NAME as u32);
        m.u32(OWN + 0x14, NAME as u32 + 0x20);
        m.put(SHADER + 0x08, &[2, 0, 1, 1]);
        m.u32(SHADER + 0x14, BLOCK as u32);
        m.u32(SHADER + 0x1C, 2);
        m.u32(SHADER + 0x24, BLOCK as u32 + 0x10);
        m.u32(SHADER + 0x34, BLOCK as u32 + 0x20);
        m.u32(SHADER + 0x44, NAME as u32 + 0x30);
        m.u32(SHADER + 0x48, NAME as u32 + 0x40);
        m.u32(BLOCK, REFERENCE as u32);
        m.u32(BLOCK + 4, BLOCK as u32 + 0x30);
        m.put(BLOCK + 0x10, &[0, 1]);
        m.u32(BLOCK + 0x20, joaat("texturesampler"));
        m.u32(BLOCK + 0x24, joaat("specmapintmask"));
        m.floats(BLOCK + 0x30, [1.0, 2.0, 3.0, f32::NAN]);
        return m;
    }
    m.u64(root + 0x10, group);
    m.u64(group + 0x08, dict);
    m.u64(group + 0x10, list);
    m.u32(group + 0x18, 0x0001_0001);
    m.u64(list, SHADER);
    m.u64(dict + 0x30, textures);
    m.u32(dict + 0x38, 0x0001_0001);
    m.u64(textures, OWN);
    m.u64(REFERENCE + 0x28, NAME);
    m.u64(OWN + 0x28, NAME + 0x20);
    let (sampler, number) = (joaat("DiffuseSampler"), joaat("specMapIntMask"));
    if layout == Layout::Legacy {
        m.u64(SHADER, BLOCK);
        m.u32(SHADER + 0x08, joaat("normal_spec"));
        m.put(SHADER + 0x10, &[2, 0]);
        m.u32(SHADER + 0x18, preset_hash("normal_spec"));
        m.u32(SHADER + 0x20, 0xFF01);
        m.u64(BLOCK + 0x08, REFERENCE);
        m.put(BLOCK + 0x10, &[1]);
        m.u64(BLOCK + 0x18, BLOCK + 0x20);
        m.floats(BLOCK + 0x20, [1.0, 2.0, 3.0, f32::NAN]);
        m.u32(BLOCK + 0x30, sampler);
        m.u32(BLOCK + 0x34, number);
        return m;
    }
    // One buffer and one texture slot, each as often as the game has them.
    let copies = if layout == Layout::Rdr2 { 4 } else { 12 };
    let slots = BLOCK + copies * (8 + 16);
    let size = copies * (8 + 16 + 8);
    let list = root + 0x500;
    m.u32(SHADER, joaat("normal_spec"));
    m.u64(SHADER + 0x08, BLOCK);
    m.u64(SHADER + 0x10, slots);
    m.u64(SHADER + 0x20, list);
    m.put(SHADER + 0x39, &[0x80]);
    m.u32(SHADER + 0x3C, 0xFF01);
    m.put(SHADER + 0x3A, &(size as u16).to_le_bytes());
    m.put(list, &[1, 1, 0, 0, 2]);
    m.u32(list + 0x08, sampler);
    m.u32(list + 0x10, number);
    m.u32(list + 0x14, 3 | 16 << 20);
    for set in 0..number_copies(layout) / copies {
        for copy in 0..copies {
            let buffer = BLOCK + set * size + copies * 8 + copy * 16;
            m.u64(BLOCK + set * size + copy * 8, buffer);
            m.floats(buffer, [1.0, 2.0, 3.0, f32::NAN]);
        }
    }
    m.u64(slots, REFERENCE);
    m
}

fn resource(layout: Layout, m: Memory) -> (Resource, (u32, u32)) {
    match layout {
        Layout::Gta4 => {
            let pages = rsc5::place(rsc5::Pages::default(), &[m.0.len()], 16, 16).unwrap().0;
            let mut system = m.0;
            system.resize(pages.size(), 0);
            (
                Resource { version: 110, system, graphics: Vec::new() },
                (rsc5::flags(pages, rsc5::Pages::default(), 0), 0),
            )
        }
        Layout::Rdr2 | Layout::Gta6 => (Resource { version: 159, system: m.0, graphics: Vec::new() }, (0, 0)),
        _ => {
            let mut b = Builder::new();
            b.add(Segment::System, m.0);
            let file = b.build(if layout == Layout::Legacy { 165 } else { 159 }).unwrap();
            let word = |i: usize| u32::from_le_bytes(file[i..i + 4].try_into().unwrap());
            (Resource::from_rsc7(&file).unwrap(), (word(8), word(12)))
        }
    }
}

fn model(layout: Layout) -> (Resource, (u32, u32)) {
    resource(layout, memory(layout))
}

fn ext(layout: Layout) -> &'static str {
    if layout == Layout::Gta4 { "wdr" } else { "ydr" }
}

fn change(
    layout: Layout,
    (res, flags): &(Resource, (u32, u32)),
    changes: &[Change],
) -> Result<Resource, ResourceError> {
    let edits: Vec<Edit> = changes.iter().map(|c| Edit { group: 0, material: 0, change: c.clone() }).collect();
    Ok(match apply(res, layout, ext(layout), *flags, &edits)? {
        Output::File(f) if layout == Layout::Gta4 => Resource::from_rsc5(&f).unwrap(),
        Output::File(f) => Resource::from_rsc7(&f).unwrap(),
        Output::Resource(r) => r,
    })
}

fn material(layout: Layout, res: &Resource) -> Material {
    let mut groups = read(res, layout, ext(layout)).unwrap();
    assert_eq!((groups.len(), groups[0].materials.len()), (1, 1));
    groups[0].materials.remove(0)
}

fn numbers(m: &Material) -> &[f32] {
    let Value::Numbers(n) = &m.params[1].value else { panic!("{:?}", m.params[1]) };
    n
}

fn texture(m: &Material) -> (Option<&str>, bool) {
    let Value::Texture { name, inside } = &m.params[0].value else { panic!("{:?}", m.params[0]) };
    (name.as_deref(), *inside)
}

fn to(name: &str) -> Change {
    Change::Texture(0, Some(name.into()))
}

/// How often the four numbers are in the memory.
fn count(res: &Resource, numbers: [f32; 3]) -> u64 {
    let bytes = numbers.map(f32::to_le_bytes).concat();
    res.system.as_chunks::<16>().0.iter().filter(|b| b[..12] == bytes).count() as u64
}

#[test]
fn shaders_are_read_in_every_layout() {
    for layout in ALL {
        let m = material(layout, &model(layout).0);
        assert_eq!(texture(&m), (Some("old_texture"), false), "{layout:?}");
        assert_eq!(numbers(&m)[..3], [1.0, 2.0, 3.0], "{layout:?}");
        assert!(numbers(&m)[3].is_nan());
        assert_eq!(m.bucket, 0);
        let (shader, preset, names) = match layout {
            Layout::Gta4 => ("gta_normal", Some("gta_normal"), ["texturesampler", "specmapintmask"]),
            Layout::Legacy => ("normal_spec", Some("normal_spec"), ["DiffuseSampler", "specMapIntMask"]),
            _ => ("normal_spec", None, ["DiffuseSampler", "specMapIntMask"]),
        };
        assert_eq!((m.shader.as_str(), m.preset.as_deref()), (shader, preset), "{layout:?}");
        let read: Vec<String> = m.params.iter().map(|p| p.name.to_lowercase()).collect();
        assert_eq!(read, names.map(str::to_lowercase), "{layout:?}");
    }
}

#[test]
fn nothing_to_change_leaves_every_byte() {
    for layout in ALL {
        let old = model(layout);
        let numbers = numbers(&material(layout, &old.0)).to_vec();
        for changes in [vec![], vec![Change::Numbers(1, numbers), to("old_texture"), Change::Bucket(0)]] {
            assert!(change(layout, &old, &changes).unwrap().system == old.0.system, "{layout:?}");
        }
    }
}

#[test]
fn numbers_change_in_every_copy() {
    for layout in ALL {
        let old = model(layout);
        assert_eq!(count(&old.0, [1.0, 2.0, 3.0]), number_copies(layout), "{layout:?}");
        let new = change(layout, &old, &[Change::Numbers(1, vec![5.0, 2.0, 7.0, f32::NAN])]).unwrap();
        assert_eq!(count(&new, [1.0, 2.0, 3.0]), 0, "{layout:?}");
        assert_eq!(count(&new, [5.0, 2.0, 7.0]), number_copies(layout), "{layout:?}");
        assert_eq!(new.system.len(), old.0.system.len());
        // Changing them back leaves the old file.
        let back = [Change::Numbers(1, vec![5.0; 4]), Change::Numbers(1, vec![1.0, 2.0, 3.0, 5.0])];
        assert_eq!(count(&change(layout, &old, &back).unwrap(), [1.0, 2.0, 3.0]), number_copies(layout), "{layout:?}");
    }
}

#[test]
fn wrong_numbers_are_refused() {
    for layout in ALL {
        let old = model(layout);
        let text = |c: Change| change(layout, &old, &[c]).err().unwrap().to_string();
        assert!(text(Change::Numbers(1, vec![1.0])).contains("takes 4 numbers, not 1"));
        assert!(text(Change::Numbers(1, vec![f32::NAN; 4])).contains("not a number"));
        assert!(text(Change::Numbers(0, vec![1.0; 4])).contains("is a texture"));
        assert!(text(Change::Texture(1, None)).contains("takes numbers"));
        assert!(text(to("umläut")).contains("not a name"));
        assert!(text(Change::Bucket(8)).contains("no draw bucket"));
    }
}

#[test]
fn a_texture_name_that_fits_is_written_in_place() {
    for layout in ALL {
        let old = model(layout);
        let new = change(layout, &old, &[to("new_name")]).unwrap();
        assert_eq!(texture(&material(layout, &new)), (Some("new_name"), false), "{layout:?}");
        assert_eq!(new.system.len(), old.0.system.len(), "{layout:?}");
        let name = new.string(NAME).unwrap();
        assert_eq!(name, if layout == Layout::Gta4 { "pack:/new_name.dds" } else { "new_name" });
    }
}

#[test]
fn a_longer_or_shared_name_gets_a_reference_of_its_own() {
    for layout in ALL {
        let long = "a_name_that_has_no_room_there";
        let new = change(layout, &model(layout), &[to(long)]).unwrap();
        assert_eq!(texture(&material(layout, &new)), (Some(long), false), "{layout:?}");
        assert!(new.string(NAME).unwrap().contains("old_texture"));

        let mut shared = memory(layout);
        // Something else that leads to the reference.
        shared.u64(Resource::ROOT + 0x1000, REFERENCE);
        let new = change(layout, &resource(layout, shared), &[to("short")]).unwrap();
        assert_eq!(texture(&material(layout, &new)), (Some("short"), false), "{layout:?}");
        assert!(new.string(NAME).unwrap().contains("old_texture"), "{layout:?}");
    }
}

#[test]
fn a_texture_of_the_model_is_pointed_at() {
    for layout in ALL {
        let new = change(layout, &model(layout), &[to("Inside")]).unwrap();
        assert_eq!(texture(&material(layout, &new)), (Some("inside"), true), "{layout:?}");
        // Its name is not the slot's to change.
        let again = change(layout, &(new, model(layout).1), &[to("other")]).unwrap();
        assert_eq!(texture(&material(layout, &again)), (Some("other"), false), "{layout:?}");
        assert_eq!(again.string(NAME + 0x20).unwrap(), "inside");
    }
}

#[test]
fn a_slot_can_be_emptied_and_filled() {
    for layout in ALL {
        let old = model(layout);
        let empty = change(layout, &old, &[Change::Texture(0, None)]).unwrap();
        assert_eq!(texture(&material(layout, &empty)), (None, false), "{layout:?}");
        let new = change(layout, &(empty, old.1), &[to("filled")]).unwrap();
        assert_eq!(texture(&material(layout, &new)), (Some("filled"), false), "{layout:?}");
    }
}

#[test]
fn the_last_of_several_changes_of_a_slot_counts() {
    for layout in ALL {
        let old = model(layout);
        for (last, want) in [(to("the_second_and_long_name"), "the_second_and_long_name"), (to("inside"), "inside")] {
            let new = change(layout, &old, &[to("the_first_name_which_is_long"), last]).unwrap();
            assert_eq!(texture(&material(layout, &new)).0, Some(want), "{layout:?}");
        }
    }
}

#[test]
fn every_used_copy_of_a_slot_changes() {
    let mut m = memory(Layout::Rdr2);
    let slots = BLOCK + 4 * (8 + 16);
    (0..4).for_each(|copy| m.u64(slots + copy * 8, REFERENCE));
    let old = resource(Layout::Rdr2, m);
    let new = change(Layout::Rdr2, &old, &[to("a_name_that_has_no_room_there")]).unwrap();
    let first = new.u64(slots).unwrap();
    assert_ne!(first, REFERENCE);
    assert!((0..4).all(|copy| new.u64(slots + copy * 8).unwrap() == first));
    let new = change(Layout::Rdr2, &old, &[to("short")]).unwrap();
    assert_eq!(new.system.len(), old.0.system.len());
}

#[test]
fn the_draw_bucket_goes_with_its_mask() {
    for layout in ALL {
        let new = change(layout, &model(layout), &[Change::Bucket(2)]).unwrap();
        assert_eq!(material(layout, &new).bucket, 2, "{layout:?}");
        match layout {
            Layout::Gta4 => {}
            Layout::Legacy => assert_eq!(new.u32(SHADER + 0x20).unwrap(), 0xFF04),
            _ => {
                assert_eq!(new.u32(SHADER + 0x3C).unwrap(), 0xFF04);
                assert_eq!(new.u8(SHADER + 0x39).unwrap(), 0x82);
            }
        }
    }
}

#[test]
fn a_preset_changes_where_the_file_keeps_one() {
    for layout in ALL {
        let new = change(layout, &model(layout), &[Change::Preset("normal_spec_alpha".into(), 1)]);
        if matches!(layout, Layout::Enhanced | Layout::Rdr2) {
            assert!(new.err().unwrap().to_string().contains("do not keep a preset"));
            continue;
        }
        let m = material(layout, &new.unwrap());
        assert_eq!((m.preset.as_deref(), m.bucket), (Some("normal_spec_alpha"), 1), "{layout:?}");
    }
}

#[test]
fn an_unknown_layout_of_the_copies_is_refused() {
    for layout in [Layout::Enhanced, Layout::Rdr2] {
        let mut m = memory(layout);
        m.put(SHADER + 0x3A, &[0x10, 0]);
        let (res, _) = resource(layout, m);
        assert!(read(&res, layout, "ydr").unwrap_err().to_string().contains("unknown way"));
    }
}

#[test]
fn materials_with_the_same_parameters_are_known() {
    let mut group = read(&model(Layout::Rdr2).0, Layout::Rdr2, "ydr").unwrap().remove(0);
    assert!(group.sharing(0).is_empty());
    group.materials.push(group.materials[0].clone());
    assert_eq!(group.sharing(0), [1]);
    group.materials[1].params.iter_mut().for_each(|p| p.places.iter_mut().for_each(|at| *at += 0x100));
    assert!(group.sharing(1).is_empty());
}

#[test]
fn presets_that_are_no_shaders_have_names() {
    assert_eq!(names::preset_name(preset_hash("normal_cutout_um")), "normal_cutout_um");
    assert_eq!(names::preset_name(1), unknown_preset(1));
}

#[test]
fn the_first_bytes_tell_the_layout() {
    let version = |version| Resource { version, system: Vec::new(), graphics: Vec::new() };
    assert_eq!(layout_of(&version(165), b"RSC7").unwrap(), Layout::Legacy);
    assert_eq!(layout_of(&version(159), b"RSC7").unwrap(), Layout::Enhanced);
    assert_eq!(layout_of(&version(159), b"RSC8").unwrap(), Layout::Rdr2);
    assert_eq!(layout_of(&version(110), b"RSC\x05").unwrap(), Layout::Gta4);
    assert!(layout_of(&version(1), b"RSC9").is_err());
}

/// A GTA VI model whose shader has two texture slots; `shared`: both show the same texture.
fn gta6(shared: bool) -> Resource {
    let mut m = Memory(vec![0; 0x2000]);
    let root = Resource::ROOT;
    let (group, list, info) = (root + 0x100, root + 0x140, root + 0x500);
    m.u64(root + 8, root + 0x1F00);
    m.u64(root + 0x50, root + 0x1E00);
    m.u64(root + 0xA8, root + 0x1E80);
    m.u64(root + 0x10, group);
    m.u64(group + 0x10, list);
    m.u32(group + 0x18, 0x0001_0001);
    m.u64(list, SHADER);
    m.u32(SHADER, joaat("normal_spec"));
    m.u64(SHADER + 0x08, BLOCK);
    m.u64(SHADER + 0x10, BLOCK + 0x18);
    m.u64(SHADER + 0x20, info);
    m.u32(SHADER + 0x3C, 0xFF01);
    m.put(info, &[1, 2, 0, 0, 3]);
    m.u32(info + 0x08, joaat("DiffuseSampler"));
    m.u32(info + 0x10, joaat("specMapIntMask"));
    m.u32(info + 0x14, 3 | 16 << 20);
    m.u32(info + 0x18, joaat("BumpSampler"));
    m.u32(info + 0x1C, 1 << 2);
    m.u64(BLOCK, BLOCK + 8);
    m.floats(BLOCK + 8, [1.0, 2.0, 3.0, 4.0]);
    for (i, key) in [(0, 0x1111_2222_3333_4444), (1, 0x5555_6666_7777_8888)] {
        let (texture, asset) = (BLOCK + 0x100 + i * 0x100, BLOCK + 0x180 + i * 0x100);
        m.u64(BLOCK + 0x18 + i * 8, if shared { BLOCK + 0x100 } else { texture });
        m.u64(texture + 0x30, asset);
        m.u32(asset - 16, 6);
        m.u64(asset + 8, key);
    }
    Resource { version: 0, system: m.0, graphics: Vec::new() }
}

fn change6(res: &Resource, changes: &[Change]) -> Result<Resource, ResourceError> {
    let edits: Vec<Edit> = changes.iter().map(|c| Edit { group: 0, material: 0, change: c.clone() }).collect();
    match apply(res, Layout::Gta6, "#dr", (0, 0), &edits)? {
        Output::Resource(r) => Ok(r),
        Output::File(_) => panic!("a file"),
    }
}

#[test]
fn a_gta6_model_keeps_its_size() {
    let old = gta6(false);
    let m = &read(&old, Layout::Gta6, "#dr").unwrap()[0].materials[0];
    assert_eq!(texture(m), (Some("1111222233334444"), false));
    assert_eq!(numbers(m), [1.0, 2.0, 3.0, 4.0]);
    let changes = [to("99990000aaaabbbb"), Change::Numbers(1, vec![1.0, 2.0, 9.0, 4.0]), Change::Bucket(1)];
    let new = change6(&old, &changes).unwrap();
    let m = &read(&new, Layout::Gta6, "#dr").unwrap()[0].materials[0];
    assert_eq!((texture(m).0, numbers(m), m.bucket), (Some("99990000aaaabbbb"), &[1.0, 2.0, 9.0, 4.0][..], 1));
    assert_eq!(new.system.len(), old.system.len());
    // The key of another slot is taken from there.
    let new = change6(&old, &[to("5555666677778888")]).unwrap();
    assert_eq!(new.u64(BLOCK + 0x18).unwrap(), new.u64(BLOCK + 0x20).unwrap());
}

#[test]
fn what_a_gta6_model_has_no_room_for_is_refused() {
    let text = |res: &Resource, c: Change| change6(res, &[c]).err().unwrap().to_string();
    assert!(text(&gta6(true), to("99990000aaaabbbb")).contains("other slots"));
    assert!(text(&gta6(false), to("a_name")).contains("16 hexadecimal digits"));
    let empty = change6(&gta6(false), &[Change::Texture(0, None)]).unwrap();
    assert!(text(&empty, to("99990000aaaabbbb")).contains("the slot is empty"));
}
