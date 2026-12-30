use rage_resource::rsc5;

use super::*;

const ROOT: u32 = 0x5000_0000;

/// A GTA IV model with one shader of the preset `gta_normal_spec`: a texture and four numbers, the last not set.
fn wdr() -> Vec<u8> {
    let mut m = vec![0u8; 0x1000];
    let mut put = |at: usize, bytes: &[u8]| m[at..at + bytes.len()].copy_from_slice(bytes);
    let pointers = [
        (0x08, 0x100),
        (0x108, 0x140),
        (0x140, 0x200),
        (0x214, 0x300),
        (0x224, 0x310),
        (0x234, 0x320),
        (0x244, 0x400),
        (0x248, 0x420),
        (0x300, 0x340),
        (0x304, 0x360),
        (0x354, 0x440),
    ];
    for (at, to) in pointers {
        put(at, &(ROOT + to).to_le_bytes());
    }
    let hash = |name: &str| rage_core::hash::joaat(name).to_le_bytes();
    put(0x10C, &[1, 0, 1, 0]);
    put(0x21C, &[2]);
    put(0x310, &[0, 1]);
    put(0x320, &hash("texturesampler"));
    put(0x324, &hash("specularfactor"));
    put(0x360, &[8.0, 0.5, 0.0, f32::NAN].map(f32::to_le_bytes).concat());
    put(0x400, b"gta_normal_spec\0");
    put(0x420, b"gta_normal_spec.sps\0");
    put(0x440, b"brick\0");
    let (pages, _) = rsc5::place(rsc5::Pages::default(), &[m.len()], 16, 16).unwrap();
    m.resize(pages.size(), 0);
    let flags = rsc5::flags(pages, rsc5::Pages::default(), 0);
    rage_resource::write_rsc5(110, flags, &m, &[]).unwrap()
}

fn preset(name: &str, shader: &str, bucket: u8) -> Preset {
    Preset { name: name.into(), shader: shader.into(), bucket }
}

fn presets() -> Presets {
    let mut presets = Presets::default();
    presets.add(preset("gta_normal_spec", "gta_normal_spec", 0));
    presets.add(preset("gta_normal_spec_alpha", "gta_normal_spec", 1));
    presets.add(preset("gta_glass", "gta_glass", 1));
    presets
}

fn edit(change: Change) -> Edit {
    Edit { group: 0, material: 0, change }
}

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("openrage-materials-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_file_on_disk_is_changed_and_its_first_version_kept() {
    let folder = Folder::new("disk");
    let path = folder.0.join("wall.wdr");
    std::fs::write(&path, wdr()).unwrap();
    let read = |path: &Path| read_on_disk(path).unwrap().groups.remove(0).materials.remove(0);
    let old = read(&path);
    assert_eq!((old.shader.as_str(), show(&old.params[0].value)), ("gta_normal_spec", "brick".to_owned()));
    assert_eq!(show(&old.params[1].value), "8 0.5 0 -");
    let edits = [
        edit(change(0, &old.params[0], "a_wall_with_a_long_name").unwrap()),
        edit(change(1, &old.params[1], "2, 3").unwrap()),
        edit(Change::Preset("gta_normal_spec_alpha".into(), 1)),
    ];
    apply_on_disk(&path, &presets(), &edits).unwrap();
    let new = read(&path);
    let shown: Vec<String> = new.params.iter().map(|p| show(&p.value)).collect();
    assert_eq!(shown, ["a_wall_with_a_long_name", "2 3 0 -"]);
    assert_eq!((new.preset.as_deref(), new.bucket), (Some("gta_normal_spec_alpha"), 1));
    // A second change leaves the first version alone.
    apply_on_disk(&path, &presets(), &[edit(Change::Bucket(3))]).unwrap();
    assert!(std::fs::read(loose::backup_of(&path)).unwrap() == wdr());
}

#[test]
fn a_preset_of_another_shader_is_refused() {
    let folder = Folder::new("preset");
    let path = folder.0.join("wall.wdr");
    std::fs::write(&path, wdr()).unwrap();
    let text = |name: &str, bucket, presets: &Presets| {
        let edits = [edit(Change::Preset(name.into(), bucket))];
        apply_on_disk(&path, presets, &edits).unwrap_err().to_string()
    };
    let refused = text("gta_glass", 1, &presets());
    assert!(refused.contains("of the shader gta_glass"), "{refused}");
    assert!(refused.ends_with("It can have: gta_normal_spec, gta_normal_spec_alpha"), "{refused}");
    assert!(text("gta_nothing", 0, &presets()).contains("no preset gta_nothing"));
    assert!(text("gta_normal_spec_alpha", 2, &presets()).contains("drawn in bucket 1"));
    assert!(text("gta_normal_spec_alpha", 1, &Presets::default()).contains("were not found"));
    assert!(std::fs::read(&path).unwrap() == wdr());
}

#[test]
fn a_changed_gta6_model_keeps_what_says_how_to_read_it() {
    let trailer = rage_rpf::rpf9::loose::Trailer {
        prefix: Default::default(),
        system_flags: 0x40,
        graphics_flags: 0x10,
        type_id: 7,
        name_hash64: None,
        name_hash32: Some(9),
    };
    let mut data = vec![0u8; 0x50];
    data[0x40..].fill(5);
    data.extend(trailer.encode());
    let file = File::from_bytes(data.clone(), "a.#dr").unwrap();
    assert_eq!((file.layout, file.resource.system.len(), file.resource.graphics.len()), (Layout::Gta6, 0x40, 0x10));
}

#[test]
fn a_preset_file_names_its_shader_and_bucket() {
    let parse = |text| Preset::parse("p", text).map(|p| (p.shader, p.bucket));
    assert_eq!(parse("shader normal_spec\r\n__rage_drawbucket {\r\n\tint 1\r\n}\t"), Some(("normal_spec".into(), 1)));
    assert_eq!(parse("shader a\n__rage_drawbucket { int 2}"), Some(("a".into(), 2)));
    assert_eq!(parse("shader normal_spec\n"), Some(("normal_spec".into(), 0)));
    assert_eq!(parse("nothing"), None);
}

#[test]
fn values_are_read_as_they_are_shown() {
    let param = |value| {
        let mut m = File::from_bytes(wdr(), "a.wdr").unwrap().materials().unwrap();
        let mut p = m.groups.remove(0).materials.remove(0).params.remove(1);
        p.value = value;
        p
    };
    let numbers = param(Value::Numbers(vec![1.0, 2.0, 3.0, f32::NAN]));
    let new = |text| match change(4, &numbers, text) {
        Ok(Change::Numbers(4, v)) => v.iter().map(|v| number(*v)).collect::<Vec<_>>().join(" "),
        other => panic!("{other:?}"),
    };
    assert_eq!(new("1 2 3 -"), "1 2 3 -");
    assert_eq!(new("5;6"), "5 6 3 -");
    assert_eq!(new("0.1, 2, 3, 4"), "0.1 2 3 4");
    for wrong in ["", "x", "1 2 3 4 5", "-", "inf"] {
        assert!(change(4, &numbers, wrong).is_err(), "{wrong}");
    }
    let texture = param(Value::Texture { name: None, inside: false });
    assert_eq!(change(0, &texture, " wall ").unwrap(), Change::Texture(0, Some("wall".into())));
    assert_eq!(change(0, &texture, "none").unwrap(), Change::Texture(0, None));
    assert_eq!((bucket("decals").unwrap(), bucket("6").unwrap()), (2, 6));
    assert!(bucket("8").is_err() && bucket("glass").is_err());
}

#[test]
fn only_models_have_materials() {
    for name in ["a.ydr", "x/a.YFT", "a.wdd", "a.#dr"] {
        assert!(is_model(name), "{name}");
    }
    for name in ["a.ytd", "ydr", "a.wtd", "a.ybn"] {
        assert!(!is_model(name), "{name}");
    }
    assert!(File::from_bytes(b"nothing".to_vec(), "a.ydr").is_err());
}
