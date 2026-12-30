//! Read-only model of a Red Dead Redemption 2 particle dictionary (`.ypt`, resource version 81).
//!
//! The dictionary holds three name-hash dictionaries (effects `0x28`, emitter rules `0x30`, particle rules `0x38`
//! of the root). An effect is a list of events (array at `0x38`, u16 count at `0x40`); each event points at an
//! emitter rule (`0x50`) and a particle rule (`0x58`) that live in the dictionaries. A particle rule keeps its
//! behaviours in lists at `0x198` (all), `0x1a8`/`0x1b8` (updaters) and `0x1d8` (drawables); a behaviour has its
//! class hash at `0x18` and keyframe properties inline, one every `0x30` bytes from `0x38`. An emitter rule points
//! at its creation domain (`0x30`) and target domain (`0x38`). A keyframe property is
//! `[u32 name hash][..][u64 keys pointer at +8][u16 count at +0x10][u16 capacity]`; a key is 32 bytes:
//! `[time, 1/delta, 0, 0][x, y, z, w]`.

use std::cell::Cell;

use rage_core::hash::joaat;
use rage_resource::{Resource, ResourceError};

const EFFECTS: u64 = 0x28;
const EMITTERS: u64 = 0x30;
const PARTICLES: u64 = 0x38;
const EVENTS: u64 = 0x38;
pub(super) const EVENT_EMITTER: u64 = 0x50;
pub(super) const EVENT_PARTICLE: u64 = 0x58;
const EMITTER_NAME: u64 = 0x20;
const PARTICLE_NAME: u64 = 0x190;
/// Size of the head of an emitter rule (its inline keyframe properties live inside).
const EMITTER_SIZE: u64 = 0x260;
/// Where an emitter rule points at its creation domain and its target domain.
pub(super) const DOMAINS: [u64; 2] = [0x30, 0x38];
/// Where a domain keeps position, rotation, outer size and inner size.
const DOMAIN_FIELDS: [u64; 4] = [0x10, 0x40, 0x70, 0xa0];
/// Behaviour lists of a particle rule: all, updaters, updaters, drawable.
pub const BEHAVIOUR_LISTS: [u64; 4] = [0x198, 0x1a8, 0x1b8, 0x1d8];
const BEHAVIOUR_CLASS: u64 = 0x18;
/// The first keyframe property of a behaviour and the distance to the next one.
const BEHAVIOUR_FIRST: u64 = 0x38;
const PROPERTY_SIZE: u64 = 0x30;
/// Most rules, events, behaviours, variables, keyframe lists, keys and name bytes one dictionary may lead to. Pointers can be
/// shared, so a small damaged file could otherwise ask for gigabytes.
const MAX_ITEMS: usize = 1_000_000;

const SHADER_VARS: u64 = 0x220;
const SHADER_TECHNIQUE: u64 = 0x278;
const SHADER_NAME: u64 = 0x298;

/// Keyframe properties of the behaviours, by class (`ptxu_<class>:m_<prop>`), in the order they are laid out.
pub const BEHAVIOUR_PROPS: &[(&str, &[&str])] = &[
    ("Colour", &["rgbaMinKFP", "rgbaMaxKFP", "emissiveIntensityKFP"]),
    ("Size", &["whdMinKFP", "whdMaxKFP", "tblrScalarKFP", "tblrVelScalarKFP"]),
    ("Acceleration", &["xyzMinKFP", "xyzMaxKFP"]),
    ("Velocity", &["radiusKFP"]),
    ("Dampening", &["xyzMinKFP", "xyzMaxKFP"]),
    (
        "Rotation",
        &[
            "initialAngleMinKFP",
            "initialAngleMaxKFP",
            "angleMinKFP",
            "angleMaxKFP",
            "initialSpeedMinKFP",
            "initialSpeedMaxKFP",
            "speedMinKFP",
            "speedMaxKFP",
        ],
    ),
];

/// Keyframe properties of an emitter rule (`ptxEmitterRule:m_<name>KFP`).
pub const EMITTER_PROPS: &[&str] = &[
    "spawnRateOverTime",
    "spawnRateOverDist",
    "particleLife",
    "playbackRateScalar",
    "speedScalar",
    "sizeScalar",
    "accnScalar",
    "dampeningScalar",
    "matrixWeightScalar",
    "inheritVelocity",
];

/// Emission domains (`ptx<Creation|Target>Domain:m_<name>KFP`): the creation domain's, then the target's, each in
/// the order of [`DOMAIN_FIELDS`].
pub const DOMAIN_PROPS: &[&str] = &[
    "ptxCreationDomain:m_positionKFP",
    "ptxCreationDomain:m_rotationKFP",
    "ptxCreationDomain:m_sizeOuterKFP",
    "ptxCreationDomain:m_sizeInnerKFP",
    "ptxTargetDomain:m_positionKFP",
    "ptxTargetDomain:m_rotationKFP",
    "ptxTargetDomain:m_sizeOuterKFP",
    "ptxTargetDomain:m_sizeInnerKFP",
];

/// Behaviour classes seen in the game files (`ptxu_*` updaters, `ptxd_*` drawables).
pub const BEHAVIOUR_CLASSES: &[&str] = &[
    "ptxu_Age",
    "ptxu_Velocity",
    "ptxu_Size",
    "ptxu_Colour",
    "ptxu_Acceleration",
    "ptxu_MatrixWeight",
    "ptxu_Rotation",
    "ptxu_Dampening",
    "ptxu_AnimateTexture",
    "ptxu_Wind",
    "ptxu_Collision",
    "ptxu_Noise",
    "ptxu_ZCull",
    "ptxu_Light",
    "ptxu_Decal",
    "ptxu_Attractor",
    "ptxu_River",
    "ptxu_FogVolume",
    "ptxu_Liquid",
    "ptxu_Pause",
    "ptxd_Sprite",
    "ptxd_Model",
    "ptxd_Trail",
];

/// One key of a keyframe property.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Key {
    /// Position on the 0..1 axis (life of the particle or of the effect).
    pub time: f32,
    pub value: [f32; 4],
}

/// A keyframe property as it sits in the file.
#[derive(Debug, Clone, PartialEq)]
pub struct KeyframeList {
    /// Full property name, e.g. `ptxu_Colour:m_rgbaMinKFP`.
    pub name: String,
    /// Address of the property structure (the hash field).
    pub field: u64,
    /// Address of the first key (0 when the list is empty).
    pub keys_ptr: u64,
    /// Capacity of the key array.
    pub capacity: u16,
    pub keys: Vec<Key>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Behaviour {
    pub ptr: u64,
    pub class_hash: u32,
    /// Class name when the hash is a known one.
    pub class: Option<&'static str>,
    pub keyframes: Vec<KeyframeList>,
}

/// A value of a particle rule's shader (colour factors, softness, textures, …).
#[derive(Debug, Clone, PartialEq)]
pub struct ShaderVar {
    pub ptr: u64,
    pub name_hash: u32,
    pub kind: u32,
    pub value: ShaderValue,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ShaderValue {
    /// Kinds 2..=5: a float or vector (`+0x20`).
    Vector([f32; 4]),
    /// Kind 6: the name of a texture.
    Texture(String),
    /// Kind 7: a curve over the life of the particle.
    Curve(Vec<Key>),
    Other,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EmitterRule {
    pub name: String,
    pub hash: u32,
    pub ptr: u64,
    pub keyframes: Vec<KeyframeList>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParticleRule {
    pub name: String,
    pub hash: u32,
    pub ptr: u64,
    /// The behaviours of the "all" list (`0x198`).
    pub behaviours: Vec<Behaviour>,
    /// Joaat of the shader technique (`ptxsprite_litdiff_soft`, …).
    pub technique: u32,
    /// Joaat of the shader (`PTFX_Custom`).
    pub shader: u32,
    pub variables: Vec<ShaderVar>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub ptr: u64,
    /// Index into [`ParticleModel::emitters`].
    pub emitter: Option<usize>,
    /// Index into [`ParticleModel::particles`].
    pub particle: Option<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Effect {
    pub name: String,
    pub hash: u32,
    pub ptr: u64,
    pub events: Vec<Event>,
}

/// The effects, emitter rules and particle rules of a dictionary, with the links between them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParticleModel {
    pub name: String,
    pub effects: Vec<Effect>,
    pub emitters: Vec<EmitterRule>,
    pub particles: Vec<ParticleRule>,
}

/// The resource being read and how many more items it may give.
struct Reader<'a> {
    res: &'a Resource,
    left: Cell<usize>,
}

impl std::ops::Deref for Reader<'_> {
    type Target = Resource;
    fn deref(&self) -> &Resource {
        self.res
    }
}

impl Reader<'_> {
    fn charge(&self, items: usize) -> Result<(), ResourceError> {
        let left = self.left.get().checked_sub(items);
        self.left
            .set(left.ok_or_else(|| ResourceError::Format("the particle dictionary leads to too much data".into()))?);
        Ok(())
    }
}

/// The hash dictionary at `dict`: `(hash, value pointer)` pairs.
fn dictionary(res: &Reader, dict: u64) -> Result<Vec<(u32, u64)>, ResourceError> {
    if dict == 0 {
        return Ok(Vec::new());
    }
    let hashes = res.u64(dict + 0x20)?;
    let hash_count = res.u16(dict + 0x28)? as u64;
    let values = res.u64(dict + 0x30)?;
    let count = res.u16(dict + 0x38)? as u64;
    res.charge(count as usize)?;
    let hash_at = |i: u64| dictionary_hash(res, hashes, hash_count, i);
    (0..count).map(|i| Ok((hash_at(i)?, res.u64(values + i * 8)?))).collect()
}

/// The hash of entry `i`; 0 when the dictionary has no such hash.
fn dictionary_hash(res: &Resource, hashes: u64, hash_count: u64, i: u64) -> Result<u32, ResourceError> {
    if hashes != 0 && i < hash_count { res.u32(hashes + i * 4) } else { Ok(0) }
}

fn name(res: &Reader, rule: u64, at: u64) -> Result<String, ResourceError> {
    let ptr = res.u64(rule + at)?;
    if ptr == 0 {
        return Ok(String::new());
    }
    let name = res.string(ptr)?;
    res.charge(name.len())?;
    Ok(name)
}

fn f32_at(res: &Reader, at: u64) -> Result<f32, ResourceError> {
    Ok(f32::from_bits(res.u32(at)?))
}

fn vec4(res: &Reader, at: u64) -> Result<[f32; 4], ResourceError> {
    Ok([f32_at(res, at)?, f32_at(res, at + 4)?, f32_at(res, at + 8)?, f32_at(res, at + 12)?])
}

fn read_keys(res: &Reader, ptr: u64, count: u16) -> Result<Vec<Key>, ResourceError> {
    (0..count as u64)
        .map(|k| {
            let at = ptr + k * 32;
            Ok(Key { time: f32_at(res, at)?, value: vec4(res, at + 16)? })
        })
        .collect()
}

/// Reads the property structure at `field` when its hash is `hash`'s name and its keys make sense.
fn read_property(res: &Reader, field: u64, name: &str) -> Result<Option<KeyframeList>, ResourceError> {
    let keys_ptr = res.u64(field + 8)?;
    let count = res.u16(field + 0x10)?;
    let capacity = res.u16(field + 0x12)?;
    if count > capacity || capacity > 4096 {
        return Ok(None);
    }
    res.charge(1 + usize::from(count))?;
    let keys = if count == 0 {
        Vec::new()
    } else {
        match read_keys(res, keys_ptr, count) {
            // A hash seen by chance is not a list: key times are always within 0..=1.
            Ok(k) if k.iter().all(|k| (0.0..=1.0).contains(&k.time)) => k,
            _ => return Ok(None),
        }
    };
    Ok(Some(KeyframeList { name: name.to_owned(), field, keys_ptr, capacity, keys }))
}

fn behaviour_class(hash: u32) -> Option<&'static str> {
    BEHAVIOUR_CLASSES.iter().copied().find(|c| joaat(c) == hash)
}

/// Adds to `out` the properties of `wanted` (hash and full name) found between `from` and `stop`, once each.
fn scan_properties(
    res: &Reader,
    from: u64,
    stop: u64,
    wanted: &[(u32, String)],
    out: &mut Vec<KeyframeList>,
) -> Result<(), ResourceError> {
    let mut at = from;
    while at + 0x18 <= stop {
        if let Ok(hash) = res.u32(at)
            && let Some((_, full)) = wanted.iter().find(|(h, _)| *h == hash)
            && !out.iter().any(|k| k.name == *full)
        {
            out.extend(read_property(res, at, full)?);
        }
        at += 8;
    }
    Ok(())
}

/// Adds to `out` the property `name` if the structure at `field` carries its hash.
fn property_at(res: &Reader, field: u64, name: &str, out: &mut Vec<KeyframeList>) -> Result<(), ResourceError> {
    if res.u32(field).ok() == Some(joaat(name)) {
        out.extend(read_property(res, field, name)?);
    }
    Ok(())
}

fn behaviour(res: &Reader, ptr: u64) -> Result<Behaviour, ResourceError> {
    let class_hash = res.u32(ptr + BEHAVIOUR_CLASS)?;
    let class = behaviour_class(class_hash);
    let mut keyframes = Vec::new();
    if let Some(class) = class {
        let props = BEHAVIOUR_PROPS.iter().find(|(n, _)| class.strip_prefix("ptxu_") == Some(n));
        for (i, prop) in (0..).zip(props.into_iter().flat_map(|(_, p)| p.iter())) {
            let field = ptr + BEHAVIOUR_FIRST + i * PROPERTY_SIZE;
            property_at(res, field, &format!("{class}:m_{prop}"), &mut keyframes)?;
        }
    }
    Ok(Behaviour { ptr, class_hash, class, keyframes })
}

fn behaviours(res: &Reader, rule: u64) -> Result<Vec<Behaviour>, ResourceError> {
    list_at(res, rule + BEHAVIOUR_LISTS[0])?.into_iter().map(|p| behaviour(res, p)).collect()
}

fn texture_name(res: &Reader, var: u64) -> Result<ShaderValue, ResourceError> {
    Ok(ShaderValue::Texture(name(res, var, 0x28)?))
}

fn curve(res: &Reader, var: u64) -> Result<ShaderValue, ResourceError> {
    let keys = res.u64(var + 0x20)?;
    let count = res.u16(var + 0x28)?.min(256);
    res.charge(usize::from(count))?;
    Ok(ShaderValue::Curve(if keys == 0 { Vec::new() } else { read_keys(res, keys, count)? }))
}

fn shader_var(res: &Reader, ptr: u64) -> Result<ShaderVar, ResourceError> {
    let name_hash = res.u32(ptr + 0x10)?;
    let kind = res.u32(ptr + 0x14)?;
    let value = match kind {
        2..=5 => ShaderValue::Vector(vec4(res, ptr + 0x20)?),
        6 => texture_name(res, ptr)?,
        7 => curve(res, ptr)?,
        _ => ShaderValue::Other,
    };
    Ok(ShaderVar { ptr, name_hash, kind, value })
}

/// The `count` pointers of the array at `list`.
fn pointers(res: &Reader, list: u64, count: u16) -> Result<Vec<u64>, ResourceError> {
    (0..count as u64).map(|i| res.u64(list + i * 8)).collect()
}

/// The pointers of the list whose array pointer and u16 count are at `at`; none without an array.
fn list_at(res: &Reader, at: u64) -> Result<Vec<u64>, ResourceError> {
    let list = res.u64(at)?;
    if list == 0 {
        return Ok(Vec::new());
    }
    let count = res.u16(at + 8)?;
    res.charge(usize::from(count))?;
    pointers(res, list, count)
}

fn shader_vars(res: &Reader, rule: u64) -> Result<Vec<ShaderVar>, ResourceError> {
    list_at(res, rule + SHADER_VARS)?.into_iter().filter(|&p| p != 0).map(|p| shader_var(res, p)).collect()
}

/// The keyframes of the creation and target domains of the emitter rule at `rule`.
fn domain_keyframes(res: &Reader, rule: u64, out: &mut Vec<KeyframeList>) -> Result<(), ResourceError> {
    for (at, names) in DOMAINS.into_iter().zip(DOMAIN_PROPS.chunks(DOMAIN_FIELDS.len())) {
        let domain = res.u64(rule + at)?;
        if domain != 0 {
            for (field, name) in DOMAIN_FIELDS.into_iter().zip(names) {
                property_at(res, domain + field, name, out)?;
            }
        }
    }
    Ok(())
}

fn emitter_keyframes(res: &Reader, rule: u64) -> Result<Vec<KeyframeList>, ResourceError> {
    let own: Vec<(u32, String)> =
        EMITTER_PROPS.iter().map(|p| format!("ptxEmitterRule:m_{p}KFP")).map(|n| (joaat(&n), n)).collect();
    let mut out = Vec::new();
    scan_properties(res, rule, rule + EMITTER_SIZE, &own, &mut out)?;
    domain_keyframes(res, rule, &mut out)?;
    Ok(out)
}

fn emitter_rule(res: &Reader, (hash, ptr): (u32, u64)) -> Result<EmitterRule, ResourceError> {
    Ok(EmitterRule { name: name(res, ptr, EMITTER_NAME)?, hash, ptr, keyframes: emitter_keyframes(res, ptr)? })
}

fn particle_rule(res: &Reader, (hash, ptr): (u32, u64)) -> Result<ParticleRule, ResourceError> {
    Ok(ParticleRule {
        name: name(res, ptr, PARTICLE_NAME)?,
        hash,
        ptr,
        behaviours: behaviours(res, ptr)?,
        technique: res.u32(ptr + SHADER_TECHNIQUE)?,
        shader: res.u32(ptr + SHADER_NAME)?,
        variables: shader_vars(res, ptr)?,
    })
}

/// Where each rule is in its list, by the pointer events hold.
type RuleIndex = std::collections::HashMap<u64, usize>;

fn event(res: &Reader, ptr: u64, emitters: &RuleIndex, particles: &RuleIndex) -> Result<Event, ResourceError> {
    Ok(Event {
        ptr,
        emitter: emitters.get(&res.u64(ptr + EVENT_EMITTER)?).copied(),
        particle: particles.get(&res.u64(ptr + EVENT_PARTICLE)?).copied(),
    })
}

fn effect(
    res: &Reader,
    (hash, ptr): (u32, u64),
    emitters: &RuleIndex,
    particles: &RuleIndex,
) -> Result<Effect, ResourceError> {
    let events = list_at(res, ptr + EVENTS)?
        .into_iter()
        .map(|p| event(res, p, emitters, particles))
        .collect::<Result<_, _>>()?;
    Ok(Effect { name: name(res, ptr, EMITTER_NAME)?, hash, ptr, events })
}

/// The values of the dictionary whose pointer is at `at` in the root, each read by `read`.
fn entries<T>(
    res: &Reader,
    at: u64,
    read: impl Fn((u32, u64)) -> Result<T, ResourceError>,
) -> Result<Vec<T>, ResourceError> {
    dictionary(res, res.u64(Resource::ROOT + at)?)?.into_iter().map(read).collect()
}

/// The value lists of the one rule at `ptr` (a particle rule, else an emitter rule), without reading the rest.
pub(crate) fn rule_keyframes(res: &Resource, particle: bool, ptr: u64) -> Result<Vec<KeyframeList>, ResourceError> {
    let res = &Reader { res, left: Cell::new(MAX_ITEMS) };
    if particle {
        Ok(behaviours(res, ptr)?.into_iter().flat_map(|b| b.keyframes).collect())
    } else {
        emitter_keyframes(res, ptr)
    }
}

/// Reads the model of a Red Dead Redemption 2 `.ypt`.
pub fn parse(res: &Resource) -> Result<ParticleModel, ResourceError> {
    let res = &Reader { res, left: Cell::new(MAX_ITEMS) };
    let dictionary_name = name(res, Resource::ROOT, 0x10)?;
    let emitters = entries(res, EMITTERS, |e| emitter_rule(res, e))?;
    let particles = entries(res, PARTICLES, |p| particle_rule(res, p))?;
    let emitter_at: RuleIndex = emitters.iter().enumerate().map(|(i, r)| (r.ptr, i)).collect();
    let particle_at: RuleIndex = particles.iter().enumerate().map(|(i, r)| (r.ptr, i)).collect();
    let effects = entries(res, EFFECTS, |e| effect(res, e, &emitter_at, &particle_at))?;
    Ok(ParticleModel { name: dictionary_name, effects, emitters, particles })
}

#[cfg(test)]
pub(crate) mod tests;
