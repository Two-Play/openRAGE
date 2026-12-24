//! What a Red Dead Redemption 2 collision with several bounds ("layers") needs besides triangles: the flags of each
//! bound, and materials with a name, a room and flags of their own.
//!
//! Each layer is a bound of a composite. The composite keeps for each child two 64-bit words, its type flags (what
//! the layer is: weapon target, mover, horse, camera…) and its include flags (what it collides with). A material
//! is 8 bytes: a 16-bit hash of its name, a procedural id, the room (5 bits) and ped density (3 bits), then 16 bits
//! of flags and 16 more of unknown use (measured on the game's files).

use super::CollisionMesh;

/// The hash of a material name: a 16-bit fold of its characters. The game's files store only this hash.
pub fn material_hash(name: &str) -> u16 {
    if name.is_empty() {
        return DEFAULT_MATERIAL;
    }
    let mut hash = 0u32;
    for c in name.bytes() {
        hash = u32::from(c).wrapping_add(hash.wrapping_mul(16));
        let top = hash & 0xF000_0000;
        if top != 0 {
            hash ^= top ^ (top >> 24);
        }
    }
    (hash % 0x7FED + 18) as u16
}

/// The hash of `DEFAULT`, the material of a layer that names none.
pub const DEFAULT_MATERIAL: u16 = 12667;

/// A collision material of a layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoundMaterial {
    /// The hash of its name ([`material_hash`]).
    pub hash: u16,
    pub procedural: u8,
    /// The room of an interior it belongs to (0–31): how the game knows one is inside.
    pub room: u8,
    /// How many peds walk on it (0–7).
    pub ped_density: u8,
    pub flags: u16,
    pub unknown: u16,
}

impl Default for BoundMaterial {
    fn default() -> Self {
        BoundMaterial { hash: DEFAULT_MATERIAL, procedural: 0, room: 0, ped_density: 0, flags: 0, unknown: 0 }
    }
}

impl BoundMaterial {
    /// The 8 bytes of the game's material list.
    pub fn to_bytes(self) -> [u8; 8] {
        let first = u32::from(self.hash)
            | u32::from(self.procedural) << 16
            | u32::from(self.room & 0x1F) << 24
            | u32::from(self.ped_density & 0x7) << 29;
        let second = u32::from(self.flags) | u32::from(self.unknown) << 16;
        let mut out = [0; 8];
        out[..4].copy_from_slice(&first.to_le_bytes());
        out[4..].copy_from_slice(&second.to_le_bytes());
        out
    }

    /// The material of 8 bytes of the game's list.
    pub fn from_bytes(b: [u8; 8]) -> BoundMaterial {
        let first = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        let second = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
        BoundMaterial {
            hash: first as u16,
            procedural: (first >> 16) as u8,
            room: (first >> 24) as u8 & 0x1F,
            ped_density: (first >> 29) as u8,
            flags: second as u16,
            unknown: (second >> 16) as u16,
        }
    }
}

/// One bound of a composite collision: a triangle mesh, its flags and its materials.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Layer {
    pub type_flags: u64,
    pub include_flags: u64,
    /// `materials` of the mesh say which entry of [`Layer::materials`] each triangle has (`None`: the first).
    pub mesh: CollisionMesh,
    /// At most 255; empty means one `DEFAULT` material.
    pub materials: Vec<BoundMaterial>,
}

/// Bit of each type flag of a layer by name (`CF_` omitted), as far as measured on the game's files.
const TYPE_FLAGS: &[(&str, u32)] = &[
    ("MAP_TYPE_WEAPON", 1),
    ("MAP_TYPE_MOVER", 2),
    ("MAP_TYPE_HORSE", 3),
    ("COVER_TYPE", 4),
    ("MAP_TYPE_VEHICLE", 5),
    ("RIVER_TYPE", 27),
    ("MAP_TYPE_CAMERA", 35),
];

/// Bit of each include flag by name (`CF_` omitted), as far as measured on the game's files.
const INCLUDE_FLAGS: &[(&str, u32)] = &[
    ("VEHICLE_NON_BVH_TYPE", 6),
    ("VEHICLE_BVH_TYPE", 7),
    ("PED_TYPE", 9),
    ("RAGDOLL_TYPE", 10),
    ("HORSE_TYPE", 11),
    ("HORSE_RAGDOLL_TYPE", 12),
    ("OBJECT_TYPE", 13),
    ("PLANT_TYPE", 15),
    ("PROJECTILE_TYPE", 16),
    ("EXPLOSION_TYPE", 17),
    ("FORKLIFT_FORKS_TYPE", 20),
    ("WEAPON_TEST", 21),
    ("CAMERA_TEST", 22),
    ("AI_TEST", 23),
    ("SCRIPT_TEST", 24),
    ("WHEEL_TEST", 25),
    ("GLASS_TYPE", 26),
];

/// Bit of each material flag by name (`FLAG_` omitted), as far as measured on the game's files.
const MATERIAL_FLAGS: &[(&str, u32)] = &[
    ("NOT_CLIMBABLE", 1),
    ("SEE_THROUGH", 2),
    ("NOT_COVER", 4),
    ("SHOOT_THROUGH_FX", 7),
    ("TOO_STEEP_FOR_PLAYER", 13),
    ("NO_NETWORK_SPAWN", 14),
];

/// Which set of flags a list is of: it picks the names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlagSet {
    Type,
    Include,
    Material,
}

impl FlagSet {
    fn names(self) -> (&'static [(&'static str, u32)], &'static str) {
        match self {
            FlagSet::Type => (TYPE_FLAGS, "CF_"),
            FlagSet::Include => (INCLUDE_FLAGS, "CF_"),
            FlagSet::Material => (MATERIAL_FLAGS, "FLAG_"),
        }
    }
}

/// The value of a flag list: names separated by commas or spaces (`CF_MAP_TYPE_MOVER, CF_COVER_TYPE`), or a
/// number (`0x3c`, `60`) for those without a known name; they can be mixed. Gives the first thing it does not know.
pub fn parse_flags(text: &str, set: FlagSet) -> Result<u64, String> {
    let (names, prefix) = set.names();
    let mut out = 0u64;
    for word in text.split([',', ' ', '|', '\t', '\r', '\n']).filter(|w| !w.is_empty()) {
        let number = match word.strip_prefix("0x") {
            Some(hex) => u64::from_str_radix(hex, 16).ok(),
            None => word.parse::<u64>().ok(),
        };
        if let Some(n) = number {
            out |= n;
            continue;
        }
        let name = word.strip_prefix(prefix).unwrap_or(word);
        let Some(&(_, bit)) = names.iter().find(|(n, _)| *n == name) else {
            return Err(format!("unknown flag {word} (write its number instead, as 0x… or decimal)"));
        };
        out |= 1 << bit;
    }
    Ok(out)
}

/// The names of the flags set in `value` that have one, then the rest as a number if any bit has none.
pub fn flag_names(value: u64, set: FlagSet) -> String {
    let (names, prefix) = set.names();
    let mut known = 0u64;
    let mut out: Vec<String> = Vec::new();
    for &(name, bit) in names {
        if value >> bit & 1 == 1 {
            known |= 1 << bit;
            out.push(format!("{prefix}{name}"));
        }
    }
    if value & !known != 0 {
        out.push(format!("{:#x}", value & !known));
    }
    out.join(", ")
}

#[cfg(test)]
mod tests;
