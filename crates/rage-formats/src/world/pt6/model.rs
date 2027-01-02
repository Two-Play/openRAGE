//! The effects of a `.#pt` with their curves, in the same form as those of GTA V and Red Dead Redemption 2
//! ([`crate::ypt_model`]).
//!
//! A curve is a structure of `0x40` bytes: the pointer to its points, their number at `0x08` and a hash of its name
//! at `0x20`. A point is the one of the older games: `[time, 1 / time since the one before, 0, 0][x, y, z, w]`.
//!
//! * An effect has its events at `0x38` and lasts `0x78` to `0x7C` seconds. An event runs from `0x10` to `0x14` of
//!   it (0 to 1) and points at its emitter (`0x50`) and its particle rule (`0x58`).
//! * An emitter has ten curves from `0x50`, and points at where particles start (`0x30`) and where they head
//!   (`0x38`), each with four curves from `0x10`. The byte at `0x2F0` says that it makes all its particles at once.
//! * A particle rule has its behaviours at `0x188`. A behaviour has its curves from `0x10`; what it is, is only
//!   said by their hashes. `0x168` is 1 if the particles add light, `0x170` and `0x174` are the frames they start on.
//!
//! Found by looking at the files: all 147 lists of the game's `fxlists.rpf` read this way (8,900 emitters, 8,229
//! particle rules). The byte of emitters fits GTA V's for those of the same name, and the flag for light is set for
//! sparks, flames and glows and not for dust and blood. Not found: the shape of the places particles start in, and
//! which texture or model a rule shows.

use std::cell::Cell;
use std::collections::HashMap;

use rage_core::hash::joaat;
use rage_resource::{Resource, ResourceError};

use crate::world::ypt_model::{
    Behaviour, DOMAIN_PROPS, EMITTER_PROPS, Effect, EmitterRule, Event, Key, KeyframeList, ParticleModel, ParticleRule,
};

/// Size of a curve, and where it has the hash of its name.
const CURVE: u64 = 0x40;
const CURVE_NAME: u64 = 0x20;
/// Most rules, curves and points a file may lead to (the largest of the game has 60,000).
const MAX_ITEMS: usize = 1_000_000;

/// What a curve of a behaviour is called: the name whose hash the file has, or, where that is not known, what it is
/// called in the older games or its hash.
enum Name {
    Known(&'static str),
    As(u32, &'static str),
}

impl Name {
    fn hash(&self, class: &str) -> u32 {
        match self {
            Name::Known(name) => joaat(&format!("{class}:{name}")),
            Name::As(hash, _) => *hash,
        }
    }

    fn text(&self, class: &str) -> String {
        match self {
            Name::Known(name) | Name::As(_, name) => format!("{class}:{name}"),
        }
    }
}

use Name::{As, Known};

/// Every behaviour with curves: what it is, and its curves in their order.
const BEHAVIOURS: &[(&str, &[Name])] = &[
    (
        "ptxu_Colour",
        &[
            Known("m_emissiveIntensityKFP"),
            As(0xE785_1995, "m_rgbaMinKFP"),
            As(0xC144_4D14, "m_rgbaMaxKFP"),
            As(0x6DFB_A680, "6dfba680"),
            As(0xA093_0BB2, "a0930bb2"),
            As(0xD24D_EF27, "d24def27"),
        ],
    ),
    ("ptxu_Size", &[Known("m_whdMinKFP"), Known("m_whdMaxKFP"), Known("m_tblrScalarKFP"), Known("m_tblrVelScalarKFP")]),
    (
        "ptxu_Rotation",
        &[Known("m_initialAngleMinKFP"), Known("m_initialAngleMaxKFP"), Known("m_angleMinKFP"), Known("m_angleMaxKFP")],
    ),
    ("ptxu_Velocity", &[Known("m_angleKFP")]),
    ("ptxu_Acceleration", &[Known("m_xyzMinKFP"), Known("m_xyzMaxKFP")]),
    ("ptxu_Dampening", &[Known("m_xyzMinKFP"), Known("m_xyzMaxKFP")]),
    ("ptxu_MatrixWeight", &[Known("m_mtxWeightKFP")]),
    ("ptxu_AnimateTexture", &[Known("m_animRateKFP")]),
    ("ptxu_Attractor", &[Known("m_strengthKFP")]),
    ("ptxu_Decal", &[Known("m_dimensionsKFP")]),
    ("ptxu_ZCull", &[Known("m_heightKFP"), As(0xEA6A_FABA, "ea6afaba")]),
    (
        "ptxu_Light",
        &[
            Known("m_rgbMinKFP"),
            Known("m_rgbMaxKFP"),
            Known("m_intensityKFP"),
            Known("m_rangeKFP"),
            Known("m_coronaRgbMinKFP"),
            Known("m_coronaRgbMaxKFP"),
            Known("m_coronaIntensityKFP"),
            Known("m_coronaSizeKFP"),
            Known("m_coronaFlareKFP"),
        ],
    ),
    (
        "ptxu_FogVolume",
        &[
            As(0x3C59_9207, "3c599207"),
            As(0x23F5_5175, "23f55175"),
            Known("m_densityRangeKFP"),
            As(0x9EF3_CEEC, "9ef3ceec"),
            Known("m_scaleMinKFP"),
            Known("m_scaleMaxKFP"),
            As(0xCC31_AD40, "cc31ad40"),
        ],
    ),
    // Only trails have it: two widths at their start and at their end.
    (TRAIL, &[As(0x7266_8C6F, "72668c6f")]),
    ("ptxu_89dce430", &[As(0x89DC_E430, "89dce430")]),
    ("ptxu_de748af4", &[As(0xDE74_8AF4, "de748af4")]),
    ("ptxu_6d576c8d", &[As(0x6D57_6C8D, "6d576c8d")]),
    ("ptxu_fa183e19", &[As(0xFA18_3E19, "fa183e19"), As(0xB7E5_17C3, "b7e517c3")]),
];

const TRAIL: &str = "ptxd_Trail";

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
    /// The pointers of the list whose array is at `at` and whose u16 count is at `count`.
    fn list(&self, at: u64, count: u64) -> Result<Vec<u64>, ResourceError> {
        let list = self.u64(at)?;
        if list == 0 {
            return Ok(Vec::new());
        }
        let count = self.u16(count)?;
        self.charge(count)?;
        (0..u64::from(count)).map(|i| self.u64(list + i * 8)).collect()
    }

    fn charge(&self, items: u16) -> Result<(), ResourceError> {
        let left = self.left.get().checked_sub(usize::from(items));
        let too_much = || ResourceError::Format("the particle dictionary leads to too much data".into());
        self.left.set(left.ok_or_else(too_much)?);
        Ok(())
    }

    /// The rules of the dictionary whose pointer is at `at` in the root.
    fn rules(&self, at: u64) -> Result<Vec<u64>, ResourceError> {
        match self.u64(Resource::ROOT + at)? {
            0 => Ok(Vec::new()),
            dict => self.list(dict + 0x30, dict + 0x38),
        }
    }

    fn name(&self, at: u64) -> Result<String, ResourceError> {
        super::string(self.res, self.u64(at)?)
    }

    fn f32s<const N: usize>(&self, at: u64) -> Result<[f32; N], ResourceError> {
        let mut out = [0.0; N];
        for (i, v) in (0..).zip(&mut out) {
            *v = f32::from_bits(self.u32(at + i * 4)?);
        }
        Ok(out)
    }

    fn curve(&self, at: u64, name: String) -> Result<KeyframeList, ResourceError> {
        let (keys_ptr, count, capacity) = (self.u64(at)?, self.u16(at + 8)?, self.u16(at + 10)?);
        let count = if keys_ptr == 0 { 0 } else { count };
        self.charge(count)?;
        let key = |i| {
            let [time, _, _, _, x, y, z, w] = self.f32s(keys_ptr + i * 32)?;
            Ok(Key { time, value: [x, y, z, w] })
        };
        let keys = (0..u64::from(count)).map(key).collect::<Result<_, ResourceError>>()?;
        Ok(KeyframeList { name, field: at, keys_ptr, capacity, keys })
    }

    /// The curves called `names` one after the other from `at`.
    fn curves(&self, at: u64, names: impl Iterator<Item = String>) -> Result<Vec<KeyframeList>, ResourceError> {
        let mut out = Vec::new();
        for (i, name) in (0..).zip(names) {
            let at = at + i * CURVE;
            let hash = self.u32(at + CURVE_NAME)?;
            if hash != joaat(&name) {
                return Err(ResourceError::Format(format!("{hash:08x} in place of the curve {name}")));
            }
            out.push(self.curve(at, name)?);
        }
        Ok(out)
    }

    /// The hash of the curve at `at`; `None` if there is none. A behaviour without curves is shorter than one, and what
    /// lies behind it may be the file's list of the hashes of all curves: those are not curves.
    fn curve_hash(&self, at: u64) -> Option<u32> {
        let (keys, count, capacity) = (self.u64(at).ok()?, self.u16(at + 8).ok()?, self.u16(at + 10).ok()?);
        let fits = count == capacity && (keys == 0) == (count == 0);
        fits.then(|| self.u32(at + CURVE_NAME).ok()).flatten()
    }

    fn behaviour(&self, ptr: u64) -> Result<Behaviour, ResourceError> {
        let hash = |i: u64| self.curve_hash(ptr + 0x10 + i * CURVE).unwrap_or(0);
        let first = hash(0);
        let (class, names) =
            BEHAVIOURS.iter().find(|(class, names)| names[0].hash(class) == first).copied().unwrap_or(("", &[]));
        let mut keyframes = Vec::new();
        for (i, name) in (0..).zip(names).take_while(|(i, name)| hash(*i) == name.hash(class)) {
            keyframes.push(self.curve(ptr + 0x10 + i * CURVE, name.text(class))?);
        }
        let class = (!class.is_empty()).then_some(class);
        Ok(Behaviour { ptr, class_hash: 0, class, keyframes, last_frame: None })
    }

    fn emitter(&self, ptr: u64) -> Result<EmitterRule, ResourceError> {
        let mut keyframes =
            self.curves(ptr + 0x50, EMITTER_PROPS.iter().map(|p| format!("ptxEmitterRule:m_{p}KFP")))?;
        for (at, names) in [0x30, 0x38].into_iter().zip(DOMAIN_PROPS.chunks(4)) {
            let domain = self.u64(ptr + at)?;
            if domain != 0 {
                keyframes.extend(self.curves(domain + 0x10, names.iter().map(|n| (*n).to_owned()))?);
            }
        }
        let name = self.name(ptr + 0x20)?;
        Ok(EmitterRule {
            hash: joaat(&name),
            name,
            ptr,
            shapes: [shape(&keyframes, "Creation"), shape(&keyframes, "Target")],
            keyframes,
            one_shot: self.u8(ptr + 0x2F0)? & 1 != 0,
        })
    }

    fn particle(&self, ptr: u64) -> Result<ParticleRule, ResourceError> {
        let name = self.name(ptr + 0x178)?;
        let behaviours = self.list(ptr + 0x188, ptr + 0x190)?;
        Ok(ParticleRule {
            hash: joaat(&name),
            name,
            ptr,
            behaviours: behaviours.into_iter().map(|b| self.behaviour(b)).collect::<Result<_, _>>()?,
            technique: 0,
            shader: 0,
            variables: Vec::new(),
            additive: self.u32(ptr + 0x168)? == 1,
            frames: [self.u32(ptr + 0x170)?, self.u32(ptr + 0x174)?],
        })
    }

    fn effect(&self, ptr: u64, emitters: &Places, particles: &Places) -> Result<Effect, ResourceError> {
        let event = |ptr: u64| {
            Ok(Event {
                ptr,
                emitter: emitters.get(&self.u64(ptr + 0x50)?).copied(),
                particle: particles.get(&self.u64(ptr + 0x58)?).copied(),
                runs: self.f32s(ptr + 0x10)?,
            })
        };
        let events = self.list(ptr + 0x38, ptr + 0x40)?;
        let events = events.into_iter().map(event).collect::<Result<_, ResourceError>>()?;
        let name = self.name(ptr + 0x20)?;
        Ok(Effect { hash: joaat(&name), name, ptr, duration: self.f32s(ptr + 0x78)?, events })
    }
}

/// Where each rule is in its list, by its address.
type Places = HashMap<u64, usize>;

/// The shape of a place, as GTA V numbers them: a ball where only its first size is given, as most balls of GTA V
/// have it, otherwise a box. (The file does not say it in a way that is known.)
fn shape(curves: &[KeyframeList], kind: &str) -> Option<u32> {
    let size = curves.iter().find(|c| c.name == format!("ptx{kind}Domain:m_sizeOuterKFP"))?;
    let ball = |k: &Key| k.value[0] != 0.0 && k.value[1] == 0.0 && k.value[2] == 0.0;
    Some(u32::from(!size.keys.is_empty() && size.keys.iter().all(ball)))
}

/// Reads the effects of a `.#pt` with everything that is known of them.
pub fn model(res: &Resource) -> Result<ParticleModel, ResourceError> {
    let res = Reader { res, left: Cell::new(MAX_ITEMS) };
    let [effects, emitters, particles] = [0x28, 0x30, 0x38].map(|at| res.rules(at));
    let (effects, emitters, particles) = (effects?, emitters?, particles?);
    let places = |rules: &[u64]| -> Places { rules.iter().enumerate().map(|(i, rule)| (*rule, i)).collect() };
    let (emitter_at, particle_at) = (places(&emitters), places(&particles));
    Ok(ParticleModel {
        name: res.name(Resource::ROOT + 0x10)?,
        effects: effects.iter().map(|e| res.effect(*e, &emitter_at, &particle_at)).collect::<Result<_, _>>()?,
        emitters: emitters.iter().map(|e| res.emitter(*e)).collect::<Result<_, _>>()?,
        particles: particles.iter().map(|p| res.particle(*p)).collect::<Result<_, _>>()?,
    })
}

#[cfg(test)]
mod tests;
