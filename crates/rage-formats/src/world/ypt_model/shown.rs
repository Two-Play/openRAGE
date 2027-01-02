//! An effect of a particle dictionary as every game's effects are shown ([`crate::particles`]).

use rage_core::hash::joaat;

use super::{Effect, EmitterRule, Event, KeyframeList, ParticleModel, ParticleRule, ShaderValue, ShaderVar};
use crate::particles::{
    self, Domain, EffectEvent, EffectList, EffectRule, Frames, Key, Keyframes, ParticleKind, Shape, prop,
};

/// Properties both have, by their name here and their number there.
const SAME: [(&str, u32); 7] = [
    ("ptxu_Colour:m_rgbaMinKFP", prop::COLOUR_MIN),
    ("ptxu_Colour:m_rgbaMaxKFP", prop::COLOUR_MAX),
    ("ptxu_Acceleration:m_xyzMinKFP", prop::ACCELERATION_MIN),
    ("ptxu_Acceleration:m_xyzMaxKFP", prop::ACCELERATION_MAX),
    ("ptxu_Dampening:m_xyzMinKFP", prop::DAMPING_MIN),
    ("ptxu_Dampening:m_xyzMaxKFP", prop::DAMPING_MAX),
    ("ptxu_AnimateTexture:m_animRateKFP", prop::FRAME_RATE),
];

impl ParticleModel {
    /// The one effect at `index`, with an emitter of its own for each of its events.
    pub fn effect_list(&self, index: usize) -> EffectList {
        let mut out = EffectList::default();
        let Some(effect) = self.effects.get(index) else { return out };
        let mut events = Vec::new();
        for event in &effect.events {
            let emitter = event.emitter.and_then(|e| self.emitters.get(e));
            let particle = event.particle.and_then(|p| self.particles.get(p));
            let (Some(emitter), Some(particle)) = (emitter, particle) else {
                out.other_events += 1;
                continue;
            };
            out.emitters.push(shown_emitter(emitter, event, effect));
            out.particles.push(shown_particle(particle));
            events.push(EffectEvent {
                emitter: out.emitters.len() - 1,
                particle: out.particles.len() - 1,
                playback_rate: [1.0; 2],
                zoom: [1.0; 2],
                start: event.runs[0].clamp(0.0, 1.0) * effect.duration[1],
                period: effect.duration[1],
            });
        }
        out.effects.push(EffectRule { name: effect.name.clone(), events });
        out
    }
}

fn curve(lists: &[&KeyframeList], name: &str) -> Keyframes {
    Keyframes(lists.iter().find(|l| l.name == name).map(|l| l.keys.clone()).unwrap_or_default())
}

/// One curve from the X (and Y, for `both`) of two.
fn pair(a: &Keyframes, b: &Keyframes, both: bool) -> Keyframes {
    let mut times: Vec<f32> = a.0.iter().chain(&b.0).map(|k| k.time).collect();
    times.sort_by(f32::total_cmp);
    times.dedup();
    let value = |t: f32| {
        let (a, b) = (a.at(t), b.at(t));
        if both { [a[0], a[1], b[0], b[1]] } else { [a[0], b[0], 0.0, 0.0] }
    };
    Keyframes(times.into_iter().map(|t| Key { time: t, value: value(t) }).collect())
}

fn shown_emitter(rule: &EmitterRule, event: &Event, effect: &Effect) -> particles::EmitterRule {
    let lists: Vec<&KeyframeList> = rule.keyframes.iter().collect();
    let get = |name: &str| curve(&lists, &format!("ptxEmitterRule:m_{name}KFP"));
    let domain = |kind: &str, shape: Option<u32>| {
        let get = |name: &str| curve(&lists, &format!("ptx{kind}Domain:m_{name}KFP"));
        shape.map(|shape| Domain {
            shape,
            known: match shape {
                1 => Some(Shape::Sphere),
                2 => Some(Shape::Cylinder),
                _ => Some(Shape::Box),
            },
            position: get("position"),
            rotation: get("rotation"),
            size: get("sizeOuter"),
            inner_size: get("sizeInner"),
        })
    };
    let runs = (event.runs[1] - event.runs[0]).clamp(0.0, 1.0);
    let mut life = get("particleLife");
    if life.0.is_empty() {
        life.0.push(Key { time: 0.0, value: [1.0, 1.0, 0.0, 0.0] });
    }
    particles::EmitterRule {
        name: rule.name.clone(),
        duration: effect.duration[1] * runs,
        one_shot: rule.one_shot,
        creation: domain("Creation", rule.shapes[0]),
        target: domain("Target", rule.shapes[1]),
        spawn_rate: get("spawnRateOverTime"),
        spawn_per_metre: get("spawnRateOverDist"),
        playback_rate: get("playbackRateScalar"),
        life,
        speed: get("speedScalar"),
        speed_of_way: true,
        size_scale: get("sizeScalar"),
        others: ["accnScalar", "dampeningScalar", "matrixWeightScalar", "inheritVelocity"].map(get).into(),
    }
}

fn shown_particle(rule: &ParticleRule) -> particles::ParticleRule {
    let lists: Vec<&KeyframeList> = rule.behaviours.iter().flat_map(|b| &b.keyframes).collect();
    let mut properties: Vec<(u32, Keyframes)> = SAME.iter().map(|(name, id)| (*id, curve(&lists, name))).collect();
    let two = |min: &str, max: &str, both: bool| pair(&curve(&lists, min), &curve(&lists, max), both);
    properties.push((prop::SIZE, two("ptxu_Size:m_whdMinKFP", "ptxu_Size:m_whdMaxKFP", true)));
    let start = two("ptxu_Rotation:m_initialAngleMinKFP", "ptxu_Rotation:m_initialAngleMaxKFP", false);
    properties.push((prop::ROTATION, start));
    let mut spin = two("ptxu_Rotation:m_angleMinKFP", "ptxu_Rotation:m_angleMaxKFP", false);
    spin.0.iter_mut().for_each(|k| k.value = k.value.map(f32::to_radians));
    properties.push((prop::SPIN, spin));
    let draws = |class: &str| rule.behaviours.iter().any(|b| b.class == Some(class));
    particles::ParticleRule {
        name: rule.name.clone(),
        kind: match () {
            () if draws("ptxd_Model") => ParticleKind::Model,
            () if draws("ptxd_Trail") => ParticleKind::Trail,
            () => ParticleKind::Sprite,
        },
        texture: rule.texture().map(str::to_owned),
        additive: rule.additive,
        frames: frames(rule),
        properties,
        ..Default::default()
    }
}

/// The frames of a rule's texture. How the texture is divided is only said by the last frame of its animation: as
/// many rows as columns, as all sheets seen have.
fn frames(rule: &ParticleRule) -> Frames {
    let last = rule.behaviours.iter().find_map(|b| b.last_frame).unwrap_or(0);
    let highest = last.max(rule.frames[0]).max(rule.frames[1]).min(255);
    let side = (1..=16).find(|n| n * n > highest).unwrap_or(16);
    Frames { start_min: rule.frames[0], start_max: rule.frames[1], last, columns: side, rows: side }
}

impl ParticleRule {
    /// The name of its colour texture, if it has one.
    pub fn texture(&self) -> Option<&str> {
        let diffuse = joaat("DiffuseTex2");
        let named = |v: &ShaderVar| matches!(&v.value, ShaderValue::Texture(name) if !name.is_empty());
        let has = self.variables.iter().any(|v| v.name_hash == diffuse && named(v));
        self.variables.iter().find_map(|v| match &v.value {
            ShaderValue::Texture(name) if !name.is_empty() && (v.name_hash == diffuse || !has) => Some(name.as_str()),
            _ => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::ypt_model::Behaviour;

    fn list(name: &str, keys: &[(f32, [f32; 4])]) -> KeyframeList {
        let keys = keys.iter().map(|&(time, value)| Key { time, value }).collect();
        KeyframeList { name: name.into(), field: 0, keys_ptr: 0, capacity: 0, keys }
    }

    fn rule(keyframes: Vec<KeyframeList>, last_frame: Option<u32>, frames: [u32; 2]) -> ParticleRule {
        ParticleRule {
            name: "puff".into(),
            hash: 0,
            ptr: 0,
            behaviours: vec![Behaviour { ptr: 0, class_hash: 0, class: None, keyframes, last_frame }],
            technique: 0,
            shader: 0,
            variables: Vec::new(),
            additive: true,
            frames,
        }
    }

    #[test]
    fn sizes_of_two_curves_become_one() {
        let min = list("ptxu_Size:m_whdMinKFP", &[(0.0, [1.0, 2.0, 9.0, 9.0]), (1.0, [3.0, 4.0, 9.0, 9.0])]);
        let max = list("ptxu_Size:m_whdMaxKFP", &[(0.5, [5.0, 6.0, 9.0, 9.0])]);
        let shown = shown_particle(&rule(vec![min, max], None, [0, 0]));
        let size = shown.property(prop::SIZE);
        assert_eq!(size.0.iter().map(|k| k.time).collect::<Vec<_>>(), [0.0, 0.5, 1.0]);
        assert_eq!(size.at(0.5), [2.0, 3.0, 5.0, 6.0]);
        assert!(shown.additive);
    }

    #[test]
    fn a_sheet_is_as_large_as_its_last_frame_says() {
        let of = |last, start| {
            let f = frames(&rule(Vec::new(), last, start));
            (f.columns, f.rows, f.last)
        };
        assert_eq!(of(Some(48), [4, 18]), (7, 7, 48));
        assert_eq!(of(Some(24), [0, 24]), (5, 5, 24));
        assert_eq!(of(None, [0, 3]), (2, 2, 0));
        assert_eq!(of(None, [0, 0]), (1, 1, 0));
    }

    #[test]
    fn an_event_runs_for_its_part_of_the_effect() {
        let emitter = EmitterRule {
            name: "e".into(),
            hash: 0,
            ptr: 0,
            keyframes: vec![list("ptxEmitterRule:m_spawnRateOverTimeKFP", &[(0.0, [5.0; 4])])],
            shapes: [Some(1), None],
            one_shot: true,
        };
        let event = |emitter| Event { ptr: 0, emitter, particle: Some(0), runs: [0.25, 0.75] };
        let effect = Effect {
            name: "fx".into(),
            hash: 0,
            ptr: 0,
            duration: [1.0, 4.0],
            events: vec![event(Some(0)), event(None)],
        };
        let model = ParticleModel {
            name: "d".into(),
            effects: vec![effect],
            emitters: vec![emitter],
            particles: vec![rule(Vec::new(), None, [0, 0])],
        };
        let shown = model.effect_list(0);
        assert_eq!((shown.effects[0].events.len(), shown.other_events), (1, 1));
        let e = &shown.emitters[0];
        assert_eq!((shown.effects[0].events[0].start, shown.effects[0].events[0].period), (1.0, 4.0));
        assert_eq!((e.duration, e.one_shot, e.life.at(0.0)[0]), (2.0, true, 1.0));
        assert_eq!(e.creation.as_ref().unwrap().known, Some(Shape::Sphere));
        assert!(e.target.is_none() && model.effect_list(1).effects.is_empty());
    }
}
