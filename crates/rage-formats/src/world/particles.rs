//! What a particle effect consists of, the same for every game: effects with their emitters and the particles they
//! make, and the curves that say how. GTA IV's lists are read into this ([`crate::wpfl`]), the particle dictionaries
//! of the later games can be shown as it ([`crate::ypt_model::ParticleModel::effect_list`]).

use crate::ytd::TextureDictionary;

/// Particle-rule property ids (see [`ParticleRule::property`]).
pub mod prop {
    /// Colour, lower and upper bound (RGBA, 0 to 1).
    pub const COLOUR_MIN: u32 = 0x00;
    pub const COLOUR_MAX: u32 = 0x01;
    /// Size: (smallest width, smallest height, largest width, largest height), metres.
    pub const SIZE: u32 = 0x04;
    /// Starting rotation, (min, max) degrees.
    pub const ROTATION: u32 = 0x06;
    /// Spin, (min, max) radians per second.
    pub const SPIN: u32 = 0x08;
    /// Acceleration, lower and upper bound (xyz, m/s²).
    pub const ACCELERATION_MIN: u32 = 0x09;
    pub const ACCELERATION_MAX: u32 = 0x0A;
    /// Damping of the velocity, lower and upper bound (xyz, per second).
    pub const DAMPING_MIN: u32 = 0x0B;
    pub const DAMPING_MAX: u32 = 0x0C;
    /// Texture frames per second, (min, max).
    pub const FRAME_RATE: u32 = 0x10;
    /// Opacity, (min, max).
    pub const ALPHA: u32 = 0x13;
}

/// One key of a curve: a time (0 to 1 of its owner's life) and a value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Key {
    pub time: f32,
    pub value: [f32; 4],
}

/// A curve of values over its owner's life (an emitter's or a particle's).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Keyframes(pub Vec<Key>);

impl Keyframes {
    /// The value at `t` (0 to 1), linear between keys and held before the
    /// first and after the last; zero without keys.
    pub fn at(&self, t: f32) -> [f32; 4] {
        let keys = &self.0;
        let Some(first) = keys.first() else { return [0.0; 4] };
        if t <= first.time || keys.len() == 1 {
            return first.value;
        }
        for pair in keys.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if t <= b.time {
                let span = b.time - a.time;
                let f = if span > 1e-6 { (t - a.time) / span } else { 1.0 };
                return std::array::from_fn(|k| a.value[k] + (b.value[k] - a.value[k]) * f);
            }
        }
        keys[keys.len() - 1].value
    }
}

/// Where particles start (creation domain) or where they head (target
/// domain): a shape placed and turned in the effect's space.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Domain {
    pub shape: u32,
    /// Whether the shape is known ([`Shape`]), or anything is taken for a box.
    pub known: Option<Shape>,
    pub position: Keyframes,
    /// Degrees about X, Y and Z.
    pub rotation: Keyframes,
    pub size: Keyframes,
    pub inner_size: Keyframes,
}

/// The shape of a domain.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Shape {
    #[default]
    Box,
    /// The size's X is the radius.
    Sphere,
    /// Along Y; X and Z are the radii.
    Cylinder,
}

/// How particles are spawned. The curves run over the emitter's duration.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EmitterRule {
    pub name: String,
    /// Seconds one run of the emitter lasts.
    pub duration: f32,
    /// All particles at once (`spawn_rate` is then their number).
    pub one_shot: bool,
    pub creation: Option<Domain>,
    pub target: Option<Domain>,
    /// Particles per second (or in all, see `one_shot`), (min, max).
    pub spawn_rate: Keyframes,
    /// Particles per metre the emitter moves, (min, max).
    pub spawn_per_metre: Keyframes,
    pub playback_rate: Keyframes,
    /// Seconds a particle lives, (min, max).
    pub life: Keyframes,
    /// Starting speed, m/s (min, max), towards the target domain.
    pub speed: Keyframes,
    /// The speed is no speed but how much of the way to the target domain a particle makes a second.
    pub speed_of_way: bool,
    /// Scales the particles' size, percent (x, y, z).
    pub size_scale: Keyframes,
    /// The other four properties (percent scales and one unused).
    pub others: Vec<Keyframes>,
}

/// What a particle is drawn as.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ParticleKind {
    /// A camera-facing textured square.
    #[default]
    Sprite,
    /// A model from the list's model dictionary (debris, muzzle flash prongs).
    Model,
    /// A band drawn along the way of the particles.
    Trail,
}

/// A sprite texture used as a sheet of frames.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Frames {
    /// A particle starts on a frame from this…
    pub start_min: u32,
    /// … to this.
    pub start_max: u32,
    /// The frame an animation runs to (0: no animation).
    pub last: u32,
    pub columns: u32,
    pub rows: u32,
}

/// How single particles look and behave. The curves run over a particle's life.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParticleRule {
    pub name: String,
    pub kind: ParticleKind,
    /// The texture's name (sprites), found in this list's textures or another's.
    pub texture: Option<String>,
    pub shader: String,
    pub technique: String,
    /// Light adds up (glows, flashes) instead of covering what is behind.
    pub additive: bool,
    pub frames: Frames,
    /// Sprites: keyframe properties by id (see [`prop`]).
    pub properties: Vec<(u32, Keyframes)>,
}

impl ParticleRule {
    /// The property with this id (see [`prop`]); an empty curve when absent.
    pub fn property(&self, id: u32) -> &Keyframes {
        static EMPTY: Keyframes = Keyframes(Vec::new());
        self.properties.iter().find(|(i, _)| *i == id).map_or(&EMPTY, |(_, k)| k)
    }
}

/// One emitter of an effect, with the particles it spawns.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EffectEvent {
    /// Index into [`EffectList::emitters`].
    pub emitter: usize,
    /// Index into [`EffectList::particles`].
    pub particle: usize,
    pub playback_rate: [f32; 2],
    pub zoom: [f32; 2],
    /// Seconds after the effect it starts.
    pub start: f32,
    /// Seconds after which it starts again; 0: as soon as its emitter has run.
    pub period: f32,
}

/// An effect as the game and cutscenes name it (`muz_machine`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EffectRule {
    pub name: String,
    pub events: Vec<EffectEvent>,
}

impl EffectRule {
    /// How long one run lasts: the longest emitter plus its particles' life.
    pub fn duration(&self, list: &EffectList) -> f32 {
        self.events
            .iter()
            .map(|e| {
                let em = &list.emitters[e.emitter];
                let life = em.life.0.iter().map(|k| k.value[0].max(k.value[1])).fold(0.0, f32::max);
                e.start + em.duration + life
            })
            .fold(0.0, f32::max)
    }
}

/// A particle effect list.
#[derive(Debug, Clone, Default)]
pub struct EffectList {
    pub effects: Vec<EffectRule>,
    pub emitters: Vec<EmitterRule>,
    pub particles: Vec<ParticleRule>,
    pub textures: Option<TextureDictionary>,
    /// Models particles use, by name hash.
    pub models: usize,
    /// Events that are not emitters (they start other effects), left out.
    pub other_events: usize,
    /// Parts that could not be read.
    pub errors: Vec<String>,
}

impl EffectList {
    /// The effect with this name (case does not matter; a leading `FX_`, as
    /// cutscenes write it, is ignored).
    pub fn effect(&self, name: &str) -> Option<&EffectRule> {
        let name = strip_fx(name);
        self.effects.iter().find(|e| e.name.eq_ignore_ascii_case(name))
    }
}

/// An effect name without the `FX_` cutscenes put in front.
pub fn strip_fx(name: &str) -> &str {
    match name.get(..3) {
        Some(p) if p.eq_ignore_ascii_case("fx_") => &name[3..],
        _ => name,
    }
}
