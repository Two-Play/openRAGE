use rage_core::hash::joaat;
use rage_resource::builder::{Builder, Segment};

use super::*;
use crate::particles::{Instance, sprites_at};

const BASE: u64 = 0x5000_0000;

struct Mem(Vec<u8>);

impl Mem {
    fn put(&mut self, at: usize, bytes: &[u8]) {
        self.0[at..at + bytes.len()].copy_from_slice(bytes);
    }
    fn ptr(&mut self, at: usize, to: usize) {
        self.put(at, &(BASE + to as u64).to_le_bytes());
    }
    fn list(&mut self, at: usize, to: usize, items: &[usize]) {
        self.ptr(at, to);
        self.put(at + 8, &(items.len() as u16).to_le_bytes());
        items.iter().enumerate().for_each(|(i, item)| self.ptr(to + i * 8, *item));
    }
    fn u32(&mut self, at: usize, v: u32) {
        self.put(at, &v.to_le_bytes());
    }
    fn f32s(&mut self, at: usize, v: &[f32]) {
        v.iter().enumerate().for_each(|(i, f)| self.put(at + i * 4, &f.to_le_bytes()));
    }
    fn text(&mut self, at: usize, pointer: usize, text: &str) {
        self.put(at, text.as_bytes());
        self.ptr(pointer, at);
    }
    /// A dictionary at `at` with one value.
    fn dict(&mut self, at: usize, name: &str, value: usize) {
        self.ptr(at + 0x20, at + 0x60);
        self.put(at + 0x28, &[1]);
        self.u32(at + 0x60, joaat(name));
        self.list(at + 0x30, at + 0x80, &[value]);
    }
    /// A keyframe property at `at` with these keys behind it.
    fn property(&mut self, at: usize, name: &str, keys: &[(f32, [f32; 4])]) {
        self.u32(at + 0x68, joaat(name));
        self.ptr(at + 0x70, at + 0x90);
        self.put(at + 0x78, &[keys.len() as u8, 0, keys.len() as u8, 0]);
        let mut before = None;
        for (i, (time, value)) in keys.iter().enumerate() {
            let step = before.replace(*time).map_or(0.0, |b: f32| 1.0 / (time - b));
            self.f32s(at + 0x90 + i * 0x20, &[*time, step, 0.0, 0.0, value[0], value[1], value[2], value[3]]);
        }
    }
}

/// GTA V's file with the effect `fx`: `emit` makes ten of `part` a second, in the second half of its two seconds.
fn gta5() -> Vec<u8> {
    let mut m = Mem(vec![0; 0x2000]);
    m.text(0x1E00, 0x10, "core");
    m.dict(0x100, "part", 0x400);
    m.dict(0x200, "fx", 0x800);
    m.dict(0x300, "emit", 0xA00);
    m.ptr(0x38, 0x100);
    m.ptr(0x48, 0x200);
    m.ptr(0x50, 0x300);
    // The particle: added light, frames 4 to 18 of a sheet with 7 x 7, two behaviours.
    m.text(0x1E10, 0x400 + 0x120, "part");
    m.u32(0x400 + 0x104, 1);
    m.u32(0x400 + 0x118, 4);
    m.u32(0x400 + 0x11C, 18);
    m.list(0x400 + 0x128, 0x600, &[0x620, 0x640]);
    m.u32(0x620 + 8, joaat("ptxu_Size"));
    m.list(0x620 + 0x10, 0x610, &[0x1000]);
    m.property(0x1000, "ptxu_Size:m_whdMaxKFP", &[(0.0, [1.0; 4]), (0.25, [3.0; 4])]);
    m.u32(0x640 + 8, joaat("ptxu_AnimateTexture"));
    m.u32(0x640 + 0xC4, 48);
    // The effect and its event.
    m.text(0x1E20, 0x800 + 0x20, "fx");
    m.list(0x800 + 0x38, 0x900, &[0x920]);
    m.f32s(0x800 + 0x78, &[2.0, 2.0]);
    m.f32s(0x920 + 0x10, &[0.5, 1.0]);
    m.ptr(0x920 + 0x40, 0xA00);
    m.ptr(0x920 + 0x48, 0x400);
    // The emitter with a ball as its creation domain.
    m.text(0x1E30, 0xA00 + 0x20, "emit");
    m.ptr(0xA00 + 0x38, 0x1400);
    m.u32(0x1400 + 0x0C, 1);
    m.list(0x1400 + 0x260, 0x1680, &[0x1200]);
    m.property(0x1200, "ptxCreationDomain:m_positionKFP", &[(0.0, [0.0, 0.0, 5.0, 0.0])]);
    m.list(0xA00 + 0x618, 0x1690, &[0x1100]);
    m.property(0x1100, "ptxEmitterRule:m_spawnRateOverTimeKFP", &[(0.0, [10.0; 4])]);
    let mut builder = Builder::new();
    builder.add(Segment::System, m.0);
    builder.build(68).unwrap()
}

#[test]
fn gta5_files_show_their_effects_parts_and_curves() {
    let file = ParticleFile::open(gta5()).unwrap();
    assert_eq!(file.effects(), [("fx", 1)]);
    let part = Part { particle: Some("part".into()), emitter: Some("emit".into()) };
    assert_eq!(file.parts(0), [part]);
    assert!(file.parts(1).is_empty() && !file.copies());
    let names = |side| file.curves(0, 0, side).into_iter().map(|c| c.name).collect::<Vec<_>>();
    assert_eq!(names(Side::Particle), ["ptxu_Size:m_whdMaxKFP"]);
    assert_eq!(names(Side::Emitter), ["ptxEmitterRule:m_spawnRateOverTimeKFP", "ptxCreationDomain:m_positionKFP"]);
}

#[test]
fn a_changed_curve_of_gta5_changes_only_its_points() {
    let original = gta5();
    let mut file = ParticleFile::open(original.clone()).unwrap();
    let mut curve = file.curves(0, 0, Side::Particle).remove(0);
    (curve.keys[1].time, curve.keys[1].value) = (0.5, [7.0, 8.0, 3.0, 3.0]);
    file.set(0, 0, Side::Particle, &curve).unwrap();
    assert_eq!(file.curves(0, 0, Side::Particle)[0], curve);

    let (old, new) = (Resource::from_rsc7(&original).unwrap(), Resource::from_rsc7(&file.bytes().unwrap()).unwrap());
    let changed: Vec<usize> = (0..old.system.len()).filter(|&i| old.system[i] != new.system[i]).collect();
    assert_eq!(old.system.len(), new.system.len());
    assert!(changed.iter().all(|at| (0x10B0..0x10C8).contains(at)), "{changed:x?}");
    assert_eq!(new.bytes(BASE + 0x10B4, 4).unwrap(), 2.0f32.to_le_bytes(), "one by the time since the point before");

    curve.keys.pop();
    assert!(file.set(0, 0, Side::Particle, &curve).is_err(), "no point can go");
    assert_eq!(file.curves(0, 0, Side::Particle)[0].keys.len(), 2);
    assert!(file.copy(0, "other").is_err());
}

#[test]
fn the_text_of_a_gta5_file_changes_its_values() {
    use crate::textfile::TextFile;
    let original = gta5();
    let text = TextFile::Particles.to_text(None, "core.ypt", &original).unwrap();
    assert_eq!(TextFile::Particles.from_text(&text, &original).unwrap(), None);
    let line = "set emitter emit ptxEmitterRule:m_spawnRateOverTimeKFP#0=0:10,10,10,10";
    assert!(text.contains(line), "{text}");
    let changed = TextFile::Particles
        .from_text(&text.replace(line, "set emitter emit ptxEmitterRule:m_spawnRateOverTimeKFP#0=0:4,5"), &original);
    let file = ParticleFile::open(changed.unwrap().unwrap()).unwrap();
    assert_eq!(file.curves(0, 0, Side::Emitter)[0].keys[0].value, [4.0, 5.0, 10.0, 10.0]);
    for refused in ["rename fx fy", "set emitter nobody a:b=1", "set particle part ptxu_Size:m_whdMaxKFP=0:1;0.5:1;1:1"]
    {
        assert!(TextFile::Particles.from_text(refused, &original).is_err(), "{refused}");
    }
}

#[test]
fn the_preview_plays_the_effect() {
    let mut file = ParticleFile::open(gta5()).unwrap();
    let Preview { library, guessed } = file.preview(0);
    assert!(!guessed);
    let run = Instance { list: 0, effect: 0, start: 0.0, end: 60.0, track: Vec::new(), seed: 1 };
    let at = |time: f32| sprites_at(&library, std::slice::from_ref(&run), time);
    assert!(at(0.9).is_empty(), "its emitter starts after a second");
    let sprites = at(1.95);
    assert!((9..=10).contains(&sprites.len()), "{}", sprites.len());
    assert!(sprites.iter().all(|s| s.position == [0.0, 0.0, 5.0] && s.additive));
    let rule = &library.lists[0].particles[0];
    assert_eq!((rule.frames.start_min, rule.frames.start_max, rule.frames.columns, rule.frames.rows), (4, 18, 7, 7));
    assert!(ParticleFile::open(b"RSC7 but nothing more".to_vec()).is_err());
}

#[test]
fn emitters_without_a_rate_of_their_own_still_show_something() {
    let rate = |v: f32| Keyframes(vec![Key { time: 0.0, value: [v; 4] }]);
    let shown = |time: f32, metre: f32| {
        let emitter = rage_formats::particles::EmitterRule {
            spawn_rate: rate(time),
            spawn_per_metre: rate(metre),
            ..Default::default()
        };
        let event = wpfl::EffectEvent::default();
        let effect = wpfl::EffectRule { name: "fx".into(), events: vec![event] };
        let mut list = EffectList { effects: vec![effect], emitters: vec![emitter], ..Default::default() };
        let guessed = with_rates(&mut list);
        (list.emitters[0].spawn_rate.at(0.0)[0], guessed)
    };
    assert_eq!(shown(7.0, 0.0), (7.0, false));
    assert_eq!(shown(0.0, 2.0), (10.0, false), "two a metre at five metres a second");
    assert_eq!(shown(0.0, 0.0), (10.0, true));
}

#[test]
fn small_files_of_gta5_borrow_textures_from_the_large_one_beside_them() {
    let file = ParticleFile::open(gta5()).unwrap();
    assert_eq!(file.borrows_from("a.rpf/ptfx.rpf/cut_x.ypt").as_deref(), Some("a.rpf/ptfx.rpf/core.ypt"));
    assert_eq!(file.borrows_from("cut_x.ypt").as_deref(), Some("core.ypt"));
    assert_eq!(file.borrows_from("a.rpf/Core.ypt"), None);
}

#[test]
fn what_has_no_size_can_be_seen() {
    let rule = |kind| rage_formats::particles::ParticleRule { kind, ..Default::default() };
    let mut list =
        EffectList { particles: vec![rule(ParticleKind::Model), rule(ParticleKind::Trail)], ..Default::default() };
    with_sizes(&mut list);
    assert_eq!(list.particles[0].property(prop::SIZE).at(0.5), [0.1; 4]);
    assert!(list.particles[1].property(prop::SIZE).0.is_empty());
}

/// GTA VI's file with the effect `fx`: `emit` makes eight of `part` at once.
fn gta6() -> Vec<u8> {
    use rage_rpf::rpf9::loose::Trailer;
    let mut m = Mem(vec![0; 0x2000]);
    let dict = |m: &mut Mem, root: usize, at: usize, rule: usize| {
        m.ptr(root, at);
        m.list(at + 0x30, at + 0x40, &[rule]);
    };
    // A curve of GTA VI at `at`, with its one point at `keys`.
    let curve = |m: &mut Mem, at: usize, hash: u32, keys: usize, value: [f32; 4]| {
        m.ptr(at, keys);
        m.put(at + 8, &[1, 0, 1, 0]);
        m.u32(at + 0x20, hash);
        m.f32s(keys + 0x10, &value);
    };
    m.text(0x1E00, 0x10, "core");
    dict(&mut m, 0x28, 0x100, 0x400);
    dict(&mut m, 0x30, 0x180, 0x600);
    dict(&mut m, 0x38, 0x200, 0xA00);
    // The effect and its event.
    m.text(0x1E10, 0x400 + 0x20, "fx");
    m.list(0x400 + 0x38, 0x4F0, &[0x500]);
    m.f32s(0x400 + 0x78, &[2.0, 2.0]);
    m.f32s(0x500 + 0x10, &[0.0, 1.0]);
    m.ptr(0x500 + 0x50, 0x600);
    m.ptr(0x500 + 0x58, 0xA00);
    // The emitter: ten curves, of which the first has a point.
    m.text(0x1E20, 0x600 + 0x20, "emit");
    for (i, name) in rage_formats::ypt_model::EMITTER_PROPS.iter().enumerate() {
        m.u32(0x600 + 0x50 + i * 0x40 + 0x20, joaat(&format!("ptxEmitterRule:m_{name}KFP")));
    }
    curve(&mut m, 0x650, joaat("ptxEmitterRule:m_spawnRateOverTimeKFP"), 0x1000, [8.0; 4]);
    m.put(0x600 + 0x2F0, &[1]);
    // The particle: added light, a size and the two colours.
    m.text(0x1E30, 0xA00 + 0x178, "part");
    m.u32(0xA00 + 0x168, 1);
    m.list(0xA00 + 0x188, 0xCC0, &[0xD00, 0x1200]);
    for (i, name) in ["whdMin", "whdMax", "tblrScalar", "tblrVelScalar"].iter().enumerate() {
        m.u32(0xD10 + i * 0x40 + 0x20, joaat(&format!("ptxu_Size:m_{name}KFP")));
    }
    curve(&mut m, 0xD50, joaat("ptxu_Size:m_whdMaxKFP"), 0x1040, [3.0; 4]);
    m.u32(0x1210 + 0x20, joaat("ptxu_Colour:m_emissiveIntensityKFP"));
    curve(&mut m, 0x1250, 0xE785_1995, 0x1080, [0.5, 0.25, 0.0, 1.0]);
    let trailer = Trailer {
        prefix: [7; 16],
        system_flags: 0x2000,
        graphics_flags: 0,
        type_id: 1,
        name_hash64: Some(5),
        name_hash32: None,
    };
    [&m.0, &trailer.encode()[..]].concat()
}

#[test]
fn gta6_files_are_shown_and_changed_like_those_of_gta5() {
    let original = gta6();
    let mut file = ParticleFile::open(original.clone()).unwrap();
    assert_eq!(file.effects(), [("fx", 1)]);
    assert!(!file.copies() && file.borrows_from("a.rpf/scr.#pt").is_none());
    let names = |side| file.curves(0, 0, side).into_iter().map(|c| c.name).collect::<Vec<_>>();
    assert_eq!(names(Side::Particle), ["ptxu_Size:m_whdMaxKFP", "ptxu_Colour:m_rgbaMinKFP"]);
    assert_eq!(names(Side::Emitter), ["ptxEmitterRule:m_spawnRateOverTimeKFP"]);
    assert_eq!(file.bytes().unwrap(), original);

    let mut curve = file.curves(0, 0, Side::Particle).remove(0);
    curve.keys[0].value[0] = 9.0;
    file.set(0, 0, Side::Particle, &curve).unwrap();
    let new = file.bytes().unwrap();
    let changed: Vec<usize> = (0..new.len()).filter(|&i| original[i] != new[i]).collect();
    assert_eq!(new.len(), original.len());
    assert!(changed.iter().all(|at| (0x1050..0x1054).contains(at)) && !changed.is_empty(), "{changed:x?}");

    let Preview { library, guessed } = file.preview(0);
    let run = Instance { list: 0, effect: 0, start: 0.0, end: 60.0, track: Vec::new(), seed: 1 };
    let sprites = sprites_at(&library, std::slice::from_ref(&run), 0.1);
    assert_eq!((sprites.len(), guessed), (8, false), "all at once");
    assert!(sprites.iter().all(|s| s.additive));
}

#[test]
fn the_text_of_a_gta6_file_changes_its_values() {
    use crate::textfile::TextFile;
    let kind = TextFile::of("core.#pt", false).unwrap();
    assert!(kind.can_import());
    let original = gta6();
    let text = kind.to_text(None, "core.#pt", &original).unwrap();
    assert_eq!(kind.from_text(&text, &original).unwrap(), None);
    let line = "set emitter emit ptxEmitterRule:m_spawnRateOverTimeKFP#0=0:8,8,8,8";
    assert!(text.contains(line), "{text}");
    let changed = kind.from_text(&text.replace("=0:8,8,8,8", "=0:2,3,8,8"), &original).unwrap().unwrap();
    let file = ParticleFile::open(changed).unwrap();
    assert_eq!(file.curves(0, 0, Side::Emitter)[0].keys[0].value, [2.0, 3.0, 8.0, 8.0]);
    assert!(kind.from_text("rename fx fy", &original).is_err());
    assert!(ParticleFile::open(original[..0x1000].to_vec()).is_err(), "cut off");
}
