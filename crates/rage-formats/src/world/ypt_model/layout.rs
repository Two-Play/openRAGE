//! Where the things of a particle dictionary are in each game, and the names of its values.

pub(super) const EVENTS: u64 = 0x38;
pub(in crate::world) const EVENT_EMITTER: u64 = 0x50;
pub(in crate::world) const EVENT_PARTICLE: u64 = 0x58;
pub(super) const EMITTER_NAME: u64 = 0x20;
/// Size of the head of an emitter rule (its inline keyframe properties live inside).
pub(super) const EMITTER_SIZE: u64 = 0x260;
/// Where an emitter rule points at its creation domain and its target domain.
pub(in crate::world) const DOMAINS: [u64; 2] = [0x30, 0x38];
/// Where a domain keeps position, rotation, outer size and inner size.
pub(super) const DOMAIN_FIELDS: [u64; 4] = [0x10, 0x40, 0x70, 0xa0];
/// Behaviour lists of a particle rule: all, updaters, updaters, drawable.
pub const BEHAVIOUR_LISTS: [u64; 4] = [0x198, 0x1a8, 0x1b8, 0x1d8];
pub(super) const BEHAVIOUR_CLASS: u64 = 0x18;
/// The first keyframe property of a behaviour and the distance to the next one.
pub(super) const BEHAVIOUR_FIRST: u64 = 0x38;
pub(super) const PROPERTY_SIZE: u64 = 0x30;
/// Most rules, events, behaviours, variables, keyframe lists, keys and name bytes one dictionary may lead to. Pointers can be
/// shared, so a small damaged file could otherwise ask for gigabytes.
pub(super) const MAX_ITEMS: usize = 1_000_000;

/// Where a keyframe property of its own has what those inside a rule start with.
pub(super) const PROPERTY_FIELD: u64 = 0x68;

/// Where the things are that games keep in different places.
pub(super) struct Layout {
    /// Effects, emitter rules and particle rules, in the root.
    pub(super) dictionaries: [u64; 3],
    pub(super) event_emitter: u64,
    pub(super) event_particle: u64,
    pub(super) domains: [u64; 2],
    pub(super) domain_shape: u64,
    pub(super) one_shot: Option<u64>,
    pub(super) particle_name: u64,
    pub(super) blend: u64,
    /// The first and the last frame a particle may start on.
    pub(super) frames: u64,
    pub(super) behaviours: u64,
    pub(super) behaviour_class: u64,
    /// The last frame of a texture's animation, in its behaviour.
    pub(super) last_frame: Option<u64>,
    pub(super) variables: u64,
    pub(super) vector: u64,
    pub(super) texture_name: u64,
    pub(super) curve: u64,
    /// Hashes of the technique and the shader, or pointers to their names.
    pub(super) technique: u64,
    pub(super) shader: u64,
    pub(super) named: bool,
    /// Where emitter rules, domains and behaviours have their lists of properties; `None`: they lie inside.
    pub(super) properties: Option<[u64; 3]>,
}

pub(super) const RDR2: Layout = Layout {
    dictionaries: [0x28, 0x30, 0x38],
    event_emitter: EVENT_EMITTER,
    event_particle: EVENT_PARTICLE,
    domains: DOMAINS,
    domain_shape: 0x08,
    one_shot: None,
    particle_name: 0x190,
    blend: 0x174,
    frames: 0x188,
    behaviours: BEHAVIOUR_LISTS[0],
    behaviour_class: BEHAVIOUR_CLASS,
    last_frame: None,
    variables: 0x220,
    vector: 0x20,
    texture_name: 0x28,
    curve: 0x20,
    technique: 0x278,
    shader: 0x298,
    named: false,
    properties: None,
};

pub(super) const GTA5: Layout = Layout {
    dictionaries: [0x48, 0x50, 0x38],
    event_emitter: 0x40,
    event_particle: 0x48,
    domains: [0x38, 0x48],
    domain_shape: 0x0C,
    one_shot: Some(0x628),
    particle_name: 0x120,
    blend: 0x104,
    frames: 0x118,
    behaviours: 0x128,
    behaviour_class: 0x08,
    last_frame: Some(0xC4),
    variables: 0x1F0,
    vector: 0x30,
    texture_name: 0x30,
    curve: 0x28,
    technique: 0x1C0,
    shader: 0x1B8,
    named: true,
    properties: Some([0x618, 0x260, 0x10]),
};

/// Resource versions of GTA V's particle dictionaries: Legacy and Enhanced.
pub const GTA5_VERSIONS: [u32; 2] = [68, 71];

pub(super) fn layout(version: u32) -> &'static Layout {
    if GTA5_VERSIONS.contains(&version) { &GTA5 } else { &RDR2 }
}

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

/// Those only GTA V's files were seen with, for their names.
pub(super) const GTA5_PROPS: &[(&str, &[&str])] = &[
    ("Acceleration", &["strengthKFP"]),
    ("MatrixWeight", &["mtxWeightKFP"]),
    ("AnimateTexture", &["animRateKFP"]),
    ("Wind", &["influenceKFP"]),
    ("Collision", &["bouncinessKFP"]),
    ("Noise", &["posNoiseMinKFP", "posNoiseMaxKFP", "velNoiseMinKFP", "velNoiseMaxKFP"]),
    (
        "Light",
        &[
            "rgbMinKFP",
            "rgbMaxKFP",
            "intensityKFP",
            "rangeKFP",
            "coronaRgbMinKFP",
            "coronaRgbMaxKFP",
            "coronaIntensityKFP",
            "coronaSizeKFP",
            "coronaFlareKFP",
        ],
    ),
    ("Decal", &["dimensionsKFP", "alphaKFP"]),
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
    "ptxu_DecalPool",
    "ptxu_Attractor",
    "ptxu_River",
    "ptxu_FogVolume",
    "ptxu_Liquid",
    "ptxu_Pause",
    "ptxd_Sprite",
    "ptxd_Model",
    "ptxd_Trail",
];
