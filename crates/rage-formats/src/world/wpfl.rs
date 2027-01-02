//! GTA IV particle effect lists (`.wpfl`, `rage::ptxFxList` of the old
//! `rmptfx` particle system), RSC5 resources with 32-bit pointers.
//!
//! No public description of the format exists; this layout was worked out
//! from the game's own files (`gta_core.wpfl`, `gta_ep1.wpfl`,
//! `gta_ep2.wpfl`, resource type 36). The class pointers (vtables) differ
//! between the base game and the episodes, so nothing here relies on them.
//!
//! * root: `0x00` texture dictionary (the usual GTA IV one), `0x08` model
//!   dictionary, `0x0C` particle rules, `0x14` emitter rules, `0x18` effect
//!   rules. Each rule dictionary keeps the joaat hashes of the names at
//!   `0x10` (u16 count at `0x14`) and pointers at `0x18` (count at `0x1C`).
//! * keyframe property (`0x28` bytes in rules, `0x34` in particle rules):
//!   keys at `0x18` (u16 count at `0x1C`); a key is `0x30` bytes: time
//!   (0 to 1 of the owner's life) at `0x00`, value (vec4) at `0x10`, slope at
//!   `0x20`. Particle-rule properties carry their id at `0x28`.
//! * effect rule: name at `0xF8`, its events at `0x130` (u16 count at
//!   `0x134`). An emitter event names its emitter and particle rule at
//!   `0x40`/`0x44` and points to them at `0x48`/`0x4C`; `0x20..0x38` hold
//!   three (min, max) pairs: playback rate, zoom and a third scale.
//! * emitter rule: `0x08` duration (seconds), `0x14` creation domain (where
//!   particles start), `0x1C` target domain (where they head: their
//!   direction, scaled by the speed property), ten
//!   properties from `0x24` (see [`EmitterRule`]), name at `0x1E0`, one-shot
//!   flag (byte) at `0x1EC`.
//! * domain: `0x08` shape, four properties from `0x10`: position, rotation
//!   (degrees), size, inner size.
//! * particle rule: name at `0x124`, its kind inline at `0x128`
//!   (`ptxsprite` or `ptxmodel`). Sprites: blend mode at `0x104` (7 adds
//!   light), texture frames at `0x174..0x184` (highest start frame, last
//!   frame, columns, rows), 24 properties from `0x198` (see
//!   [`ParticleRule`]), the shader at `0x678` (name `0x04`, technique `0x08`,
//!   variables at `0x14` with a u16 count at `0x18`; the texture variable has
//!   `6` in the top byte of `0x10` and the texture's name at `0x24`).
//!
//! `gta_entity.wpfl` and `gta_script.wpfl` have resource type 27. Only their
//! effect and particle rules differ (see `Layout`): the properties and
//! events are the same, without the properties `0x1F` and `0x21`.

use rage_resource::{Resource, ResourceError};

pub use super::particles::*;
use crate::ytd;

mod read;
pub mod text;
use read::{RuleIndex, read_effects, read_models, read_rules, read_textures};

/// Resource type of the effect lists cutscenes use (`gta_core`, the episodes').
pub const TYPE: u32 = 36;
/// Resource type of the other two (`gta_entity`, `gta_script`), whose particle and effect rules are laid out
/// differently.
pub const TYPE_OLD: u32 = 27;

/// Where the fields of particle and effect rules are.
struct Layout {
    particle_name: u64,
    /// The name of the particle's kind.
    kind: u64,
    /// Highest start frame and last frame.
    frames: u64,
    /// Columns and rows of the texture.
    sheet: u64,
    /// The first keyframe property of a sprite, and their number.
    properties: (u64, u64),
    shader: u64,
    effect_name: u64,
    /// Pointer to the events, with their number.
    events: u64,
}

const LAYOUT: Layout = Layout {
    particle_name: 0x124,
    kind: 0x128,
    frames: 0x174,
    sheet: 0x17C,
    properties: (0x198, 24),
    shader: 0x678,
    effect_name: 0xF8,
    events: 0x130,
};

const LAYOUT_OLD: Layout = Layout {
    particle_name: 0x120,
    kind: 0x124,
    frames: 0x154,
    sheet: 0x5E8,
    properties: (0x170, 22),
    shader: 0x5F0,
    effect_name: 0x08,
    events: 0x104,
};

fn layout(res: &Resource) -> &'static Layout {
    if res.version == TYPE_OLD { &LAYOUT_OLD } else { &LAYOUT }
}

const ROOT: u64 = Resource::ROOT;
const MAX_ENTRIES: u64 = 8192;
const MAX_KEYS: u64 = 256;
const MAX_EVENTS: u64 = 256;

fn bad(msg: impl Into<String>) -> ResourceError {
    ResourceError::Format(msg.into())
}

fn ptr(res: &Resource, at: u64) -> Result<u64, ResourceError> {
    res.u32(at).map(u64::from)
}

fn f32_at(res: &Resource, at: u64) -> Result<f32, ResourceError> {
    res.u32(at).map(f32::from_bits)
}

fn string_at(res: &Resource, at: u64) -> Result<String, ResourceError> {
    match ptr(res, at)? {
        0 => Ok(String::new()),
        p => res.string(p),
    }
}

fn keyframes(res: &Resource, at: u64) -> Result<Keyframes, ResourceError> {
    let list = ptr(res, at + 0x18)?;
    let count = res.u16(at + 0x1C)? as u64;
    if count > MAX_KEYS {
        return Err(bad(format!("implausible curve of {count} keys")));
    }
    if list == 0 {
        return Ok(Keyframes::default());
    }
    let keys = (0..count)
        .map(|i| {
            let k = list + i * 0x30;
            Ok(Key {
                time: f32_at(res, k)?,
                value: [f32_at(res, k + 0x10)?, f32_at(res, k + 0x14)?, f32_at(res, k + 0x18)?, f32_at(res, k + 0x1C)?],
            })
        })
        .collect::<Result<_, ResourceError>>()?;
    Ok(Keyframes(keys))
}

/// A rule dictionary's entries (pointers).
fn dictionary(res: &Resource, at: u64) -> Result<Vec<u64>, ResourceError> {
    if at == 0 {
        return Ok(Vec::new());
    }
    let list = ptr(res, at + 0x18)?;
    let count = res.u16(at + 0x1C)? as u64;
    if count > MAX_ENTRIES {
        return Err(bad(format!("implausible dictionary of {count} entries")));
    }
    (0..count).map(|i| ptr(res, list + i * 4)).collect()
}

fn domain(res: &Resource, at: u64) -> Result<Option<Domain>, ResourceError> {
    if at == 0 {
        return Ok(None);
    }
    let p = |k: u64| keyframes(res, at + 0x10 + k * 0x28);
    Ok(Some(Domain {
        shape: res.u32(at + 0x08)?,
        known: None,
        position: p(0)?,
        rotation: p(1)?,
        size: p(2)?,
        inner_size: p(3)?,
    }))
}

fn emitter(res: &Resource, at: u64) -> Result<EmitterRule, ResourceError> {
    let mut props = (0..10).map(|k| keyframes(res, at + 0x24 + k * 0x28)).collect::<Result<Vec<_>, _>>()?;
    let mut take = |i: usize| std::mem::take(&mut props[i]);
    let (spawn_rate, spawn_per_metre, playback_rate, life, speed, size_scale) =
        (take(0), take(1), take(2), take(3), take(4), take(5));
    Ok(EmitterRule {
        name: string_at(res, at + 0x1E0)?,
        duration: f32_at(res, at + 0x08)?,
        one_shot: res.u8(at + 0x1EC)? & 1 != 0,
        creation: domain(res, ptr(res, at + 0x14)?)?,
        target: domain(res, ptr(res, at + 0x1C)?)?,
        spawn_rate,
        spawn_per_metre,
        playback_rate,
        life,
        speed,
        speed_of_way: false,
        size_scale,
        others: props.split_off(6),
    })
}

/// The particle kind name, lower case.
fn kind_name(res: &Resource, at: u64) -> Result<String, ResourceError> {
    let kind_bytes = res.bytes(at + layout(res).kind, 16)?;
    Ok(kind_bytes.iter().take_while(|&&b| b != 0).map(|&b| b as char).collect::<String>().to_ascii_lowercase())
}

/// The texture name a shader variable points at; `None` for other variables.
fn texture_variable(res: &Resource, v: u64) -> Result<Option<String>, ResourceError> {
    if v != 0 && res.u32(v + 0x10)? >> 24 == 6 && ptr(res, v + 0x24)? != 0 {
        let name = string_at(res, v + 0x24)?;
        return Ok(Some(ytd::gta4_texture_name(&name).to_owned()));
    }
    Ok(None)
}

/// A sprite's colour texture: the first of the shader's texture variables.
fn sprite_texture(res: &Resource, shader: u64) -> Result<Option<String>, ResourceError> {
    let vars = ptr(res, shader + 0x14)?;
    let count = res.u16(shader + 0x18)? as u64;
    let mut texture = None;
    for i in 0..count.min(64) {
        let name = texture_variable(res, ptr(res, vars + i * 4)?)?;
        // The colour texture comes first; a normal map may follow.
        if texture.is_none() {
            texture = name;
        }
    }
    Ok(texture)
}

fn sprite_frames(res: &Resource, at: u64) -> Result<Frames, ResourceError> {
    let Layout { frames, sheet, .. } = layout(res);
    Ok(Frames {
        start_min: 0,
        start_max: res.u32(at + frames)?,
        last: res.u32(at + frames + 4)?,
        columns: res.u32(at + sheet)?.clamp(1, 64),
        rows: res.u32(at + sheet + 4)?.clamp(1, 64),
    })
}

/// The fields only sprites have.
fn read_sprite(res: &Resource, at: u64, rule: &mut ParticleRule) -> Result<(), ResourceError> {
    rule.additive = res.u32(at + 0x104)? == 7;
    rule.frames = sprite_frames(res, at)?;
    let (first, count) = layout(res).properties;
    for k in 0..count {
        let p = at + first + k * 0x34;
        rule.properties.push((res.u32(p + 0x28)?, keyframes(res, p)?));
    }
    let shader = at + layout(res).shader;
    rule.shader = string_at(res, shader + 0x04)?;
    rule.technique = string_at(res, shader + 0x08)?;
    rule.texture = sprite_texture(res, shader)?;
    Ok(())
}

fn particle(res: &Resource, at: u64) -> Result<ParticleRule, ResourceError> {
    let kind_name = kind_name(res, at)?;
    let mut rule = ParticleRule { name: string_at(res, at + layout(res).particle_name)?, ..Default::default() };
    match kind_name.as_str() {
        "ptxsprite" => {}
        "ptxmodel" => {
            rule.kind = ParticleKind::Model;
            return Ok(rule);
        }
        other => return Err(bad(format!("{}: unknown particle kind {other:?}", rule.name))),
    }
    read_sprite(res, at, &mut rule)?;
    Ok(rule)
}

/// Reads an effect list (resource type [`TYPE`] or [`TYPE_OLD`]).
pub fn parse(res: &Resource) -> Result<EffectList, ResourceError> {
    if !matches!(res.version, TYPE | TYPE_OLD) {
        return Err(bad(format!("a resource of type {} is not an effect list", res.version)));
    }
    let mut out = EffectList::default();
    read_textures(res, &mut out)?;
    read_models(res, &mut out)?;
    let particles =
        read_rules(res, ptr(res, ROOT + 0x0C)?, particle, "particle rule", (&mut out.particles, &mut out.errors))?;
    let emitters =
        read_rules(res, ptr(res, ROOT + 0x14)?, emitter, "emitter rule", (&mut out.emitters, &mut out.errors))?;
    let index = RuleIndex { emitters, particles };
    read_effects(res, &index, &mut out)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A hand-built system segment: `put` places little-endian words.
    struct Mem(Vec<u8>);

    const BASE: u64 = 0x5000_0000;

    impl Mem {
        fn new() -> Self {
            Mem(vec![0; 0x4000])
        }
        fn u32(&mut self, at: u64, v: u32) {
            self.0[at as usize..at as usize + 4].copy_from_slice(&v.to_le_bytes());
        }
        fn f32(&mut self, at: u64, v: f32) {
            self.u32(at, v.to_bits());
        }
        fn ptr(&mut self, at: u64, to: u64) {
            self.u32(at, (BASE + to) as u32);
        }
        fn bytes(&mut self, at: u64, b: &[u8]) {
            self.0[at as usize..at as usize + b.len()].copy_from_slice(b);
        }
        /// A curve at `at` (property header) with its keys at `keys`.
        fn curve(&mut self, at: u64, keys_at: u64, keys: &[(f32, [f32; 4])]) {
            self.ptr(at + 0x18, keys_at);
            self.u32(at + 0x1C, keys.len() as u32 | (keys.len() as u32) << 16);
            for (i, (t, v)) in keys.iter().enumerate() {
                let k = keys_at + i as u64 * 0x30;
                self.f32(k, *t);
                for (c, x) in v.iter().enumerate() {
                    self.f32(k + 0x10 + c as u64 * 4, *x);
                }
            }
        }
        /// A dictionary at `at` with one entry pointing at `to`.
        fn dict(&mut self, at: u64, list_at: u64, to: u64) {
            self.ptr(at + 0x18, list_at);
            self.u32(at + 0x1C, 0x0001_0001);
            self.ptr(list_at, to);
        }
    }

    pub(super) fn sample() -> Resource {
        let mut m = Mem::new();
        // Root: particle rules, emitter rules, effect rules.
        m.dict(0x100, 0x120, 0x1000); // particle rule at 0x1000
        m.dict(0x140, 0x160, 0x2000); // emitter rule at 0x2000
        m.dict(0x180, 0x1A0, 0x2400); // effect rule at 0x2400
        m.ptr(0x0C, 0x100);
        m.ptr(0x14, 0x140);
        m.ptr(0x18, 0x180);
        // Strings.
        m.bytes(0x3000, b"smoke_puff\0");
        m.bytes(0x3020, b"muz_test\0");
        m.bytes(0x3040, b"pack:/steam_anim.dds\0");
        m.bytes(0x3060, b"DiffuseTex2\0");
        // Particle rule: a sprite with a 7×7 sheet, additive, a growing size.
        m.ptr(0x1000 + 0x124, 0x3000);
        m.bytes(0x1000 + 0x128, b"ptxsprite\0");
        m.u32(0x1000 + 0x104, 7);
        for (k, v) in [3u32, 48, 7, 7].iter().enumerate() {
            m.u32(0x1000 + 0x174 + k as u64 * 4, *v);
        }
        for k in 0..24u64 {
            m.u32(0x1000 + 0x198 + k * 0x34 + 0x28, k as u32);
        }
        m.curve(0x1000 + 0x198 + 4 * 0x34, 0x3400, &[(0.0, [0.1, 0.1, 0.2, 0.2]), (1.0, [0.5, 0.5, 1.0, 1.0])]);
        // Shader with one texture variable.
        m.ptr(0x1678 + 0x14, 0x3100);
        m.u32(0x1678 + 0x18, 0x0001_0001);
        m.ptr(0x3100, 0x3200);
        m.ptr(0x3200 + 0x08, 0x3060);
        m.u32(0x3200 + 0x10, 0x0606_0000);
        m.ptr(0x3200 + 0x24, 0x3040);
        // Emitter rule: one shot of five particles living 0.8 to 1.8 s.
        m.f32(0x2000 + 0x08, 0.01);
        m.ptr(0x2000 + 0x1C, 0x2300);
        m.ptr(0x2000 + 0x1E0, 0x3000);
        m.bytes(0x2000 + 0x1EC, &[1]);
        m.curve(0x2000 + 0x24, 0x3500, &[(0.0, [5.0, 5.0, 0.0, 0.0])]);
        m.curve(0x2000 + 0x24 + 3 * 0x28, 0x3530, &[(0.0, [0.8, 1.8, 0.0, 0.0])]);
        // Target domain: velocity along +X.
        m.u32(0x2300 + 0x08, 2);
        m.curve(0x2300 + 0x10, 0x3600, &[(0.0, [0.7, 0.3, 0.0, 0.0])]);
        // Effect rule with one emitter event and one other event.
        m.ptr(0x2400 + 0xF8, 0x3020);
        m.ptr(0x2400 + 0x130, 0x2600);
        m.u32(0x2400 + 0x134, 0x0002_0002);
        m.ptr(0x2600, 0x2700);
        m.ptr(0x2604, 0x2800);
        m.ptr(0x2700 + 0x48, 0x2000);
        m.ptr(0x2700 + 0x4C, 0x1000);
        m.f32(0x2700 + 0x28, 1.5);
        m.f32(0x2700 + 0x2C, 1.6);
        Resource { version: TYPE, system: m.0, graphics: Vec::new() }
    }

    #[test]
    fn reads_effects_emitters_and_particles() {
        let list = parse(&sample()).unwrap();
        assert!(list.errors.is_empty(), "{:?}", list.errors);
        let fx = list.effect("FX_MUZ_test").expect("found by its cutscene name");
        assert_eq!(fx.events.len(), 1);
        assert_eq!(list.other_events, 1);
        let ev = &fx.events[0];
        assert_eq!(ev.zoom, [1.5, 1.6]);
        let em = &list.emitters[ev.emitter];
        assert!(em.one_shot);
        assert_eq!(em.spawn_rate.at(0.0), [5.0, 5.0, 0.0, 0.0]);
        assert_eq!(em.life.at(0.5)[..2], [0.8, 1.8]);
        assert_eq!(em.target.as_ref().unwrap().position.at(0.0)[0], 0.7);
        assert!(em.creation.is_none());
        let p = &list.particles[ev.particle];
        assert_eq!(p.kind, ParticleKind::Sprite);
        assert!(p.additive);
        assert_eq!(p.texture.as_deref(), Some("steam_anim"));
        assert_eq!(p.frames, Frames { start_min: 0, start_max: 3, last: 48, columns: 7, rows: 7 });
        assert_eq!(p.property(prop::SIZE).at(0.5), [0.3, 0.3, 0.6, 0.6]);
        assert!(p.property(prop::ALPHA).0.is_empty());
        assert!((fx.duration(&list) - 1.81).abs() < 1e-5);
    }

    #[test]
    fn curves_interpolate_and_hold() {
        let k = Keyframes(vec![
            Key { time: 0.25, value: [1.0, 0.0, 0.0, 0.0] },
            Key { time: 0.75, value: [3.0, 2.0, 0.0, 0.0] },
        ]);
        assert_eq!(k.at(0.0)[0], 1.0);
        assert_eq!(k.at(0.5)[..2], [2.0, 1.0]);
        assert_eq!(k.at(1.0)[0], 3.0);
        assert_eq!(Keyframes::default().at(0.5), [0.0; 4]);
    }

    #[test]
    fn rejects_other_resource_types() {
        let mut res = sample();
        res.version = 35;
        assert!(parse(&res).is_err());
    }

    #[test]
    fn strips_the_cutscene_prefix() {
        assert_eq!(strip_fx("FX_muz_machine"), "muz_machine");
        assert_eq!(strip_fx("fx_cs_x"), "cs_x");
        assert_eq!(strip_fx("muz"), "muz");
    }
}

#[cfg(test)]
mod more_tests;
