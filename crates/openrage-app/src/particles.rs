//! Particle effects of every game ([`rage_formats::particles`]) as camera-facing sprites: a small particle system
//! for cutscenes and for the preview of the effect editor ([`file`]).
//!
//! The simulation is a pure function of time, so the scene can be scrubbed:
//! every particle is spawned at a fixed time with random values from a hash
//! of its effect, emitter and number, and moved from there to now.

use std::sync::Arc;

use rage_formats::math::{self, Mat4};
use rage_formats::particles::{
    self, Domain, EffectEvent, EffectList, EmitterRule, Frames, Keyframes, ParticleKind, ParticleRule, Shape, prop,
};

pub mod file;
pub mod soft;
mod spawns;

use spawns::{Rate, Spawn};

/// A decoded texture: width, height and RGBA pixels.
#[derive(Debug)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Image {
    /// A soft white spot, for particles without a texture.
    pub fn spot() -> Self {
        const SIDE: u32 = 64;
        let half = SIDE as f32 / 2.0;
        let opacity = |x: u32, y: u32| {
            let (x, y) = ((x as f32 + 0.5) / half - 1.0, (y as f32 + 0.5) / half - 1.0);
            let inside = (1.0 - (x * x + y * y).sqrt()).max(0.0);
            (inside * inside * (3.0 - 2.0 * inside) * 255.0) as u8
        };
        let rgba = (0..SIDE * SIDE).flat_map(|i| [255, 255, 255, opacity(i % SIDE, i / SIDE)]).collect();
        Self { width: SIDE, height: SIDE, rgba }
    }
}

/// Effect lists with their textures, decoded.
#[derive(Default)]
pub struct Library {
    pub lists: Vec<EffectList>,
    /// Textures by lower-case name (the first list that has one wins).
    textures: std::collections::HashMap<String, Arc<Image>>,
    /// Drawn for particles whose texture is not known, and for those that are no sprites (models, trails). Without
    /// it they are left out.
    pub stand_in: Option<Arc<Image>>,
}

impl Library {
    /// Adds a list (searched after those added before).
    pub fn add(&mut self, list: EffectList) {
        if let Some(dict) = &list.textures {
            for t in &dict.textures {
                let key = t.name.to_ascii_lowercase();
                if self.textures.contains_key(&key) {
                    continue;
                }
                if let Some(rgba) = t.to_rgba() {
                    self.textures.insert(key, Arc::new(Image { width: t.width.max(1), height: t.height.max(1), rgba }));
                }
            }
        }
        self.lists.push(list);
    }

    /// The list and effect with this name (`FX_muz_machine` or `muz_machine`).
    pub fn find(&self, name: &str) -> Option<(usize, usize)> {
        let name = particles::strip_fx(name);
        self.lists
            .iter()
            .enumerate()
            .find_map(|(l, list)| list.effects.iter().position(|e| e.name.eq_ignore_ascii_case(name)).map(|e| (l, e)))
    }

    /// Adds a texture by its name.
    pub fn add_texture(&mut self, name: &str, image: Arc<Image>) {
        self.textures.insert(name.to_ascii_lowercase(), image);
    }

    /// What a particle is drawn with, and whether that is its own texture.
    fn picture(&self, rule: &ParticleRule) -> Option<(&Arc<Image>, bool)> {
        let own = rule.texture.as_deref().filter(|_| rule.kind == ParticleKind::Sprite).and_then(|t| self.texture(t));
        own.map(|t| (t, true)).or_else(|| self.stand_in.as_ref().map(|t| (t, false)))
    }

    pub fn texture(&self, name: &str) -> Option<&Arc<Image>> {
        self.textures.get(&name.to_ascii_lowercase())
    }
}

/// One effect of a cutscene placed in the scene.
#[derive(Debug, Clone)]
pub struct Instance {
    /// Which effect ([`Library::find`]).
    pub list: usize,
    pub effect: usize,
    /// Seconds into the cutscene: when it starts, and until when it keeps
    /// running (the same for a single burst).
    pub start: f32,
    pub end: f32,
    /// Where the effect is (its space: X forward for muzzle flashes), sampled
    /// every [`TRACK_STEP`] seconds from `start`; the last one holds.
    pub track: Vec<Mat4>,
    /// Varies the random values between instances.
    pub seed: u32,
}

/// Seconds between the samples of [`Instance::track`].
pub const TRACK_STEP: f32 = 0.05;

impl Instance {
    /// How long after `start` the effect may still show particles.
    pub fn length(&self, lib: &Library) -> f32 {
        let fx = &lib.lists[self.list].effects[self.effect];
        (self.end - self.start).max(0.0) + fx.duration(&lib.lists[self.list])
    }

    fn at(&self, time: f32) -> Mat4 {
        let i = ((time - self.start).max(0.0) / TRACK_STEP) as usize;
        self.track.get(i.min(self.track.len().saturating_sub(1))).copied().unwrap_or(math::IDENTITY)
    }
}

/// A rotation from Euler angles (radians, about X then Y then Z).
pub fn euler(r: [f32; 3]) -> Mat4 {
    let axis = |a: [f32; 3], angle: f32| {
        let (s, c) = (angle / 2.0).sin_cos();
        math::from_trs([0.0; 3], [a[0] * s, a[1] * s, a[2] * s, c], [1.0; 3])
    };
    let (x, y, z) = (axis([1.0, 0.0, 0.0], r[0]), axis([0.0, 1.0, 0.0], r[1]), axis([0.0, 0.0, 1.0], r[2]));
    math::mul(&z, &math::mul(&y, &x))
}

/// A particle to draw: a square facing the camera.
#[derive(Debug, Clone)]
pub struct Sprite {
    pub position: [f32; 3],
    /// Width and height, metres.
    pub size: [f32; 2],
    /// Turn in the view plane, radians.
    pub rotation: f32,
    /// RGBA, 0 to 1 (alpha not multiplied in).
    pub colour: [f32; 4],
    /// The texture's part to show: u0, v0, u1, v1.
    pub uv: [f32; 4],
    pub texture: Arc<Image>,
    /// Adds light instead of covering.
    pub additive: bool,
}

/// A random number from 0 to 1 for (seed, a, b, c).
fn random(seed: u32, a: u32, b: u32, c: u32) -> f32 {
    let mut h = seed ^ a.wrapping_mul(0x9E37_79B9) ^ b.wrapping_mul(0x85EB_CA6B) ^ c.wrapping_mul(0xC2B2_AE35);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7FEB_352D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846C_A68B);
    h ^= h >> 16;
    (h >> 8) as f32 / (1u32 << 24) as f32
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Bounds (min, max) of a curve's first two values at `t`.
fn range(k: &Keyframes, t: f32, r: f32) -> f32 {
    let v = k.at(t);
    lerp(v[0], v[1], r)
}

/// Scales of a curve in percent at `t`; a curve that is missing or always zero scales nothing.
fn percent(k: &Keyframes, t: f32) -> [f32; 4] {
    if k.0.iter().all(|key| key.value[..3].iter().all(|v| *v == 0.0)) {
        return [1.0; 4];
    }
    k.at(t).map(|v| v / 100.0)
}

/// A random point in a domain at emitter time `t` (in the effect's space).
fn domain_point(d: Option<&Domain>, t: f32, r: [f32; 3]) -> [f32; 3] {
    let Some(d) = d else { return [0.0; 3] };
    let p = d.position.at(t);
    let a = d.rotation.at(t);
    let local = shape_point(d.known.unwrap_or_default(), d.size.at(t), d.inner_size.at(t), r);
    let turned = math::transform_dir(&euler([a[0].to_radians(), a[1].to_radians(), a[2].to_radians()]), local);
    [p[0] + turned[0], p[1] + turned[1], p[2] + turned[2]]
}

/// A point of a shape around the origin, between its inner and its outer size.
fn shape_point(shape: Shape, outer: [f32; 4], inner: [f32; 4], r: [f32; 3]) -> [f32; 3] {
    let (sin, cos) = (r[0] * std::f32::consts::TAU).sin_cos();
    match shape {
        Shape::Box => [(r[0] - 0.5) * outer[0], (r[1] - 0.5) * outer[1], (r[2] - 0.5) * outer[2]],
        Shape::Sphere => {
            let up = r[1] * 2.0 - 1.0;
            let flat = (1.0 - up * up).max(0.0).sqrt();
            let radius = lerp(inner[0], outer[0], r[2].cbrt());
            [flat * cos * radius, flat * sin * radius, up * radius]
        }
        Shape::Cylinder => {
            let radius = lerp(inner[0], outer[0], r[2].sqrt());
            [cos * radius, (r[1] - 0.5) * outer[1], sin * radius]
        }
    }
}

/// Upper bound of particles one emitter run keeps alive, to stay responsive.
const MAX_PER_EMITTER: u32 = 400;
/// Integration step, seconds.
const STEP: f32 = 1.0 / 30.0;

/// The sprites of all effects at `time` (seconds into the cutscene).
pub fn sprites_at(lib: &Library, instances: &[Instance], time: f32) -> Vec<Sprite> {
    let mut out = Vec::new();
    for inst in instances {
        if time < inst.start || time > inst.start + inst.length(lib) {
            continue;
        }
        instance_sprites(lib, inst, time, &mut out);
    }
    out
}

/// Adds the sprites of every sprite event of one effect instance.
fn instance_sprites(lib: &Library, inst: &Instance, time: f32, out: &mut Vec<Sprite>) {
    let list = &lib.lists[inst.list];
    let fx = &list.effects[inst.effect];
    for (e, ev) in fx.events.iter().enumerate() {
        let em = &list.emitters[ev.emitter];
        let pr = &list.particles[ev.particle];
        let Some((texture, own)) = lib.picture(pr) else { continue };
        let seed = inst.seed ^ (e as u32).wrapping_mul(0x2545_F491);
        Emission { inst, ev, em, pr, texture, own, seed, time }.push_sprites(out);
    }
}

/// One sprite event of an effect instance at one point in time.
struct Emission<'a> {
    inst: &'a Instance,
    ev: &'a EffectEvent,
    em: &'a EmitterRule,
    pr: &'a ParticleRule,
    texture: &'a Arc<Image>,
    /// The texture is the particle's, not one that stands in for it.
    own: bool,
    seed: u32,
    time: f32,
}

/// A particle's start and the random picks of its acceleration and damping.
struct Flight {
    pos: [f32; 3],
    vel: [f32; 3],
    life: f32,
    age: f32,
    /// When in the emitter's run it was born, 0 to 1.
    run_t: f32,
    acceleration_pick: f32,
    damping_pick: f32,
}

impl Emission<'_> {
    fn push_sprites(&self, out: &mut Vec<Sprite>) {
        let sprites = self.spawns().into_iter().filter(|s| s.born <= self.time).filter_map(|s| self.sprite(s));
        out.extend(sprites);
    }

    /// The particles that can be alive now. One-shot emitters make all of theirs at the start of every run; others
    /// spawn steadily over it.
    fn spawns(&self) -> Vec<Spawn> {
        let (inst, em) = (self.inst, self.em);
        let duration = em.duration.max(0.01);
        let period = if self.ev.period > 0.0 { self.ev.period } else { duration };
        let window = (inst.end - inst.start).max(0.0);
        let runs = ((window / period).floor() as u32 + 1).min(100_000);
        let rate = Rate::new(&em.spawn_rate, inst.start + self.ev.start, duration, period, runs);
        let life = em.life.0.iter().map(|k| k.value[0].max(k.value[1])).fold(0.0, f32::max);
        if em.one_shot {
            let count = |run: u32| range(&em.spawn_rate, 0.0, random(self.seed, run, 0, 1));
            rate.bursts(self.time, life, count)
        } else {
            rate.steady(self.time, life, MAX_PER_EMITTER)
        }
    }

    fn rnd(&self, k: u32, channel: u32) -> f32 {
        random(self.seed, k, channel, 7)
    }

    /// The sprite of a particle, unless it is dead or invisible.
    fn sprite(&self, spawn: Spawn) -> Option<Sprite> {
        let Spawn { number: k, born, run_t } = spawn;
        let (em, pr) = (self.em, self.pr);
        let r = |c: u32| self.rnd(k, c);
        let life = range(&em.life, run_t, r(0)).max(0.01);
        let age = self.time - born;
        if age > life {
            return None;
        }
        let f = age / life;
        let size = self.size_at(f, run_t, r(10));
        let colour = self.colour_at(f, k);
        if colour[3] <= 0.002 || size.iter().any(|s| *s <= 0.0) {
            return None;
        }
        let place = self.inst.at(born);
        let from = domain_point(em.creation.as_ref(), run_t, [r(1), r(2), r(3)]);
        let vel = math::transform_dir(&place, self.launch_velocity(k, run_t));
        let start = math::transform_point(&place, from);
        let flight = Flight { pos: start, vel, life, age, run_t, acceleration_pick: r(8), damping_pick: r(9) };
        let rotation = range(pr.property(prop::ROTATION), 0.0, r(13)).to_radians()
            + range(pr.property(prop::SPIN), f, r(14)) * age;
        let sheet = if self.own { pr.frames } else { Frames::default() };
        Some(Sprite {
            position: self.drift(flight),
            size,
            rotation,
            colour,
            uv: frame_uv(&sheet, pr.property(prop::FRAME_RATE), age, f, r(15), r(16)),
            texture: Arc::clone(self.texture),
            additive: pr.additive,
        })
    }

    /// Towards a point of the target domain, as fast as the speed says.
    fn launch_velocity(&self, k: u32, run_t: f32) -> [f32; 3] {
        let em = self.em;
        let r = |c: u32| self.rnd(k, c);
        let speed = range(&em.speed, run_t, r(4));
        let from = domain_point(em.creation.as_ref(), run_t, [0.5; 3]);
        let to = domain_point(em.target.as_ref(), run_t, [r(5), r(6), r(7)]);
        let dir = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
        if em.speed_of_way {
            return dir.map(|c| c * speed);
        }
        let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
        if len > 1e-6 { dir.map(|c| c / len * speed) } else { [0.0; 3] }
    }

    /// Moves from birth to now.
    fn drift(&self, flight: Flight) -> [f32; 3] {
        let Flight { mut pos, mut vel, life, age, run_t, acceleration_pick: ra, damping_pick: rd } = flight;
        let pr = self.pr;
        let scale = |i: usize| self.em.others.get(i).map_or([1.0; 4], |k| percent(k, run_t));
        let (acceleration_scale, damping_scale) = (scale(0), scale(1));
        let (amin, amax) = (pr.property(prop::ACCELERATION_MIN), pr.property(prop::ACCELERATION_MAX));
        let (dmin, dmax) = (pr.property(prop::DAMPING_MIN), pr.property(prop::DAMPING_MAX));
        let mut t = 0.0;
        while t < age {
            let dt = STEP.min(age - t);
            let f = t / life;
            let (a0, a1, d0, d1) = (amin.at(f), amax.at(f), dmin.at(f), dmax.at(f));
            for c in 0..3 {
                let acc = lerp(a0[c], a1[c], ra) * acceleration_scale[c];
                let damp = (lerp(d0[c], d1[c], rd) * damping_scale[c]).max(0.0);
                // By the speed after the step: with a strong damping the one before it would swing ever higher.
                vel[c] = (vel[c] + acc * dt) / (1.0 + damp * dt);
                pos[c] += vel[c] * dt;
            }
            t += dt;
        }
        pos
    }

    fn size_at(&self, f: f32, run_t: f32, rs: f32) -> [f32; 2] {
        let size = self.pr.property(prop::SIZE).at(f);
        let scale = percent(&self.em.size_scale, run_t);
        [lerp(size[0], size[2], rs) * scale[0], lerp(size[1], size[3], rs) * scale[1]]
    }

    fn colour_at(&self, f: f32, k: u32) -> [f32; 4] {
        let pr = self.pr;
        // Without a colour it is white.
        let bound = |id: u32| Some(pr.property(id)).filter(|k| !k.0.is_empty()).map_or([1.0; 4], |k| k.at(f));
        let (c0, c1) = (bound(prop::COLOUR_MIN), bound(prop::COLOUR_MAX));
        let rc = self.rnd(k, 11);
        let mut colour: [f32; 4] = std::array::from_fn(|c| lerp(c0[c], c1[c], rc).clamp(0.0, 1.0));
        let alpha = pr.property(prop::ALPHA);
        if !alpha.0.is_empty() {
            colour[3] *= range(alpha, f, self.rnd(k, 12)).clamp(0.0, 1.0);
        }
        colour
    }
}

/// The part of the texture sheet a particle shows at `age`.
fn frame_uv(frames: &Frames, rate: &Keyframes, age: f32, f: f32, r_start: f32, r_rate: f32) -> [f32; 4] {
    let (cols, rows) = (frames.columns.max(1), frames.rows.max(1));
    let total = cols * rows;
    let starts = frames.start_max.saturating_sub(frames.start_min) + 1;
    let first = (frames.start_min + (r_start * starts as f32) as u32).min(frames.start_max).min(total - 1);
    let frame = if frames.last > first {
        let fps = range(rate, f, r_rate).max(0.0);
        (first + (age * fps) as u32).min(frames.last.min(total - 1))
    } else {
        first
    };
    let (c, r) = (frame % cols, frame / cols);
    let (w, h) = (1.0 / cols as f32, 1.0 / rows as f32);
    [c as f32 * w, r as f32 * h, (c + 1) as f32 * w, (r + 1) as f32 * h]
}

#[cfg(test)]
mod tests {
    use super::*;
    use rage_formats::particles::{EffectRule, Key};

    fn curve(v: [f32; 4]) -> Keyframes {
        Keyframes(vec![Key { time: 0.0, value: v }])
    }

    /// One effect: a one-shot emitter of `count` particles moving +X at 1 m/s
    /// (towards a target 3 m ahead).
    fn library(count: f32) -> Library {
        let list = EffectList {
            effects: vec![EffectRule {
                name: "muz_test".into(),
                events: vec![EffectEvent {
                    emitter: 0,
                    particle: 0,
                    playback_rate: [1.0; 2],
                    zoom: [1.0; 2],
                    ..Default::default()
                }],
            }],
            emitters: vec![EmitterRule {
                duration: 0.01,
                one_shot: true,
                spawn_rate: curve([count, count, 0.0, 0.0]),
                life: curve([1.0, 1.0, 0.0, 0.0]),
                speed: curve([1.0, 1.0, 0.0, 0.0]),
                size_scale: curve([100.0; 4]),
                target: Some(Domain { position: curve([3.0, 0.0, 0.0, 0.0]), ..Default::default() }),
                ..Default::default()
            }],
            particles: vec![ParticleRule {
                texture: Some("smoke".into()),
                frames: Frames { last: 3, columns: 2, rows: 2, ..Default::default() },
                properties: vec![
                    (prop::COLOUR_MIN, curve([1.0; 4])),
                    (prop::COLOUR_MAX, curve([1.0; 4])),
                    (prop::SIZE, curve([0.5, 0.5, 0.5, 0.5])),
                    (prop::FRAME_RATE, curve([2.0, 2.0, 0.0, 0.0])),
                ],
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut lib = Library::default();
        lib.textures.insert("smoke".into(), Arc::new(Image { width: 1, height: 1, rgba: vec![255; 4] }));
        lib.lists.push(list);
        lib
    }

    #[test]
    fn particles_fly_and_die() {
        let lib = library(3.0);
        assert_eq!(lib.find("FX_MUZ_TEST"), Some((0, 0)));
        let inst = Instance {
            list: 0,
            effect: 0,
            start: 10.0,
            end: 10.0,
            track: vec![math::from_trs([5.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], [1.0; 3])],
            seed: 1,
        };
        assert!(sprites_at(&lib, std::slice::from_ref(&inst), 9.9).is_empty());
        let now = sprites_at(&lib, std::slice::from_ref(&inst), 10.5);
        assert_eq!(now.len(), 3);
        for s in &now {
            assert!((s.position[0] - 5.5).abs() < 1e-4, "{:?}", s.position);
            assert_eq!(s.size, [0.5, 0.5]);
            // Frame 1 of a 2×2 sheet after half a second at 2 frames a second.
            assert_eq!(s.uv, [0.5, 0.0, 1.0, 0.5]);
        }
        assert!(sprites_at(&lib, &[inst], 11.2).is_empty());
    }

    #[test]
    fn euler_turns_about_z_last() {
        let m = euler([0.0, 0.0, std::f32::consts::FRAC_PI_2]);
        let v = math::transform_dir(&m, [1.0, 0.0, 0.0]);
        assert!(v[0].abs() < 1e-6 && (v[1] - 1.0).abs() < 1e-6);
    }
}

#[cfg(test)]
mod rule_tests;
