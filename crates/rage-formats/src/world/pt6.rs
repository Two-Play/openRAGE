//! GTA VI particle effect dictionaries (`.#pt`), a relative of GTA V's `.ypt`.
//!
//! Root: name `0x10`, effect rules `0x28`, emitter rules `0x30`, particle
//! rules `0x38`, models `0x40`, samplers `0x58`.
//!
//! The three rule dictionaries are laid out like GTA V's: name hashes at
//! `0x20` (u16 count at `0x28`), pointers at `0x30` (u16 count at `0x38`),
//! the hashes in rising order. Effect and emitter rules keep their name at
//! `0x20`, particle rules at `0x178`; a rule's hash is the hash of its name.
//!
//! Models and samplers are no longer part of the file. In their place are two
//! hash maps: a pointer to the slots, the number of slots (`+0x08`) and of
//! entries (`+0x10`). A slot points to a chain of entries, each a hash and the
//! next entry at `0x10`; an entry lies in the slot `hash % slots`. The rest of
//! an entry is zero in the file.
//!
//! * Every hash of the first map names a model of a drawable dictionary of
//!   the `drawables.rpf` beside the effect lists, and all models of the
//!   dictionary with the file's own name are in the map.
//! * Every hash of the second map is a key of the dictionary inside a model
//!   of `drawablesamplers.rpf` (in half of the cases the model with the
//!   file's own name). What those entries are was not looked at; the
//!   archive's name says samplers, so textures are likely.
//!
//! Not read: the object at root `0x08`, the list at `0x20` (29 pairs of
//! hashes, the same bytes in every file) and what follows the maps. What rules
//! hold besides their name is read by [`model`].
//!
//! Found by looking at the files: all 226 of the game read this way.

use rage_resource::{Resource, ResourceError};

mod model;
pub use model::model;

/// Most slots and entries a hash map may have (the largest seen has 211 slots).
const MAX_MAP: u32 = 1 << 16;

/// A particle effect dictionary.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParticleDictionary {
    pub name: String,
    /// Effects, the names scripts and the game use.
    pub effects: Vec<String>,
    /// Emitter rules (where and how particles are spawned).
    pub emitters: Vec<String>,
    /// Particle rules (how single particles look and behave).
    pub particles: Vec<String>,
    /// Name hashes of the models used (they lie in `drawables.rpf`), rising.
    pub models: Vec<u32>,
    /// Hashes of the second map (entries of `drawablesamplers.rpf`), rising.
    pub samplers: Vec<u32>,
    /// Parts that could not be read.
    pub errors: Vec<String>,
}

fn string(res: &Resource, ptr: u64) -> Result<String, ResourceError> {
    if ptr != 0 { res.string(ptr) } else { Ok(String::new()) }
}

/// The names of a rule dictionary whose rules keep their name at `name_at`.
fn names(res: &Resource, dict: u64, name_at: u64) -> Result<Vec<String>, ResourceError> {
    if dict == 0 {
        return Ok(Vec::new());
    }
    let list = res.u64(dict + 0x30)?;
    let count = u64::from(res.u16(dict + 0x38)?);
    let mut out = Vec::with_capacity(count as usize);
    for i in 0..count {
        let rule = res.u64(list + i * 8)?;
        out.push(string(res, res.u64(rule + name_at)?)?);
    }
    Ok(out)
}

/// How many slots and entries the hash map at `at` has.
fn map_size(res: &Resource, at: u64) -> Result<(u32, u32), ResourceError> {
    let (slot_count, count) = (res.u32(at + 0x08)?, res.u32(at + 0x10)?);
    if slot_count > MAX_MAP || count > MAX_MAP {
        return Err(ResourceError::Format(format!("a hash map of {slot_count} slots and {count} entries")));
    }
    Ok((slot_count, count))
}

/// Adds the hashes of the chain of a slot that starts at `entry`; the map has `count` entries.
fn chain(res: &Resource, mut entry: u64, count: u32, out: &mut Vec<u32>) -> Result<(), ResourceError> {
    while entry != 0 {
        // A chain that runs in a circle would never end.
        if out.len() == count as usize {
            return Err(ResourceError::Format(format!("a hash map with more than its {count} entries")));
        }
        out.push(res.u32(entry)?);
        entry = res.u64(entry + 0x10)?;
    }
    Ok(())
}

/// The hashes of the hash map at `at`, in rising order.
fn keys(res: &Resource, at: u64) -> Result<Vec<u32>, ResourceError> {
    let slots = res.u64(at)?;
    if slots == 0 {
        return Ok(Vec::new());
    }
    let (slot_count, count) = map_size(res, at)?;
    let mut out = Vec::with_capacity(count as usize);
    for slot in 0..u64::from(slot_count) {
        chain(res, res.u64(slots + slot * 8)?, count, &mut out)?;
    }
    out.sort_unstable();
    Ok(out)
}

pub fn parse(res: &Resource) -> Result<ParticleDictionary, ResourceError> {
    let root = Resource::ROOT;
    let mut out = ParticleDictionary { name: string(res, res.u64(root + 0x10)?)?, ..Default::default() };
    let rules = [
        ("effects", 0x28, 0x20, &mut out.effects),
        ("emitters", 0x30, 0x20, &mut out.emitters),
        ("particle rules", 0x38, 0x178, &mut out.particles),
    ];
    for (what, at, name_at, list) in rules {
        match names(res, res.u64(root + at)?, name_at) {
            Ok(n) => *list = n,
            Err(e) => out.errors.push(format!("{what}: {e}")),
        }
    }
    for (what, at, list) in [("models", 0x40, &mut out.models), ("samplers", 0x58, &mut out.samplers)] {
        match keys(res, root + at) {
            Ok(k) => *list = k,
            Err(e) => out.errors.push(format!("{what}: {e}")),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: u64 = 0x5000_0000;

    struct Mem(Vec<u8>);

    impl Mem {
        fn new() -> Self {
            Mem(vec![0; 0x4000])
        }
        fn put(&mut self, at: usize, bytes: &[u8]) {
            self.0[at..at + bytes.len()].copy_from_slice(bytes);
        }
        fn ptr(&mut self, at: usize, to: usize) {
            self.put(at, &(BASE + to as u64).to_le_bytes());
        }
        /// A rule dictionary at `at` whose rules (at `rules`, 0x200 apart) keep their name at `name_at`.
        fn rules(&mut self, at: usize, rules: usize, name_at: usize, names: &[Option<&str>]) {
            self.ptr(at + 0x30, at + 0x80);
            self.put(at + 0x38, &(names.len() as u16).to_le_bytes());
            for (i, name) in names.iter().enumerate() {
                let rule = rules + i * 0x200;
                self.ptr(at + 0x80 + i * 8, rule);
                if let Some(n) = name {
                    let s = 0xF00 - i * 0x40 - at / 8;
                    self.put(s, n.as_bytes());
                    self.ptr(rule + name_at, s);
                }
            }
        }
        /// A hash map at the root's `at` with its slots at `slots` and its entries (0x20 each) behind them.
        fn map(&mut self, at: usize, slots: usize, slot_count: u32, hashes: &[u32]) {
            self.ptr(at, slots);
            self.put(at + 0x08, &slot_count.to_le_bytes());
            self.put(at + 0x10, &(hashes.len() as u32).to_le_bytes());
            for (i, hash) in hashes.iter().enumerate() {
                let entry = slots + slot_count as usize * 8 + i * 0x20;
                self.put(entry, &hash.to_le_bytes());
                // The entry goes to the end of its slot's chain.
                let mut link = slots + (hash % slot_count) as usize * 8;
                while self.0[link + 3] != 0 {
                    link =
                        u32::from_le_bytes(self.0[link..link + 4].try_into().unwrap()) as usize - BASE as usize + 0x10;
                }
                self.ptr(link, entry);
            }
        }
        fn res(self) -> Resource {
            Resource { version: 1, system: self.0, graphics: Vec::new() }
        }
    }

    #[test]
    fn an_empty_dictionary_has_no_parts() {
        assert_eq!(parse(&Mem::new().res()).unwrap(), ParticleDictionary::default());
    }

    #[test]
    fn the_name_and_the_names_of_all_three_rule_kinds_are_read() {
        let mut m = Mem::new();
        m.put(0xFC0, b"core\0");
        m.ptr(0x10, 0xFC0);
        m.rules(0x100, 0x1000, 0x20, &[Some("fx_a"), None, Some("fx_c")]);
        m.rules(0x200, 0x2000, 0x20, &[Some("emit")]);
        m.rules(0x300, 0x3000, 0x178, &[Some("rule")]);
        m.ptr(0x28, 0x100);
        m.ptr(0x30, 0x200);
        m.ptr(0x38, 0x300);
        let d = parse(&m.res()).unwrap();
        assert_eq!(d.name, "core");
        assert!(d.errors.is_empty(), "{:?}", d.errors);
        assert_eq!(d.effects, ["fx_a", "", "fx_c"]);
        assert_eq!(d.emitters, ["emit"]);
        assert_eq!(d.particles, ["rule"]);
        assert!(d.models.is_empty() && d.samplers.is_empty());
    }

    #[test]
    fn the_hashes_of_both_maps_are_read_through_their_chains() {
        let mut m = Mem::new();
        // 3 slots: 7 and 10 share slot 1, 9 lies in slot 0.
        m.map(0x40, 0x400, 3, &[10, 9, 7]);
        m.map(0x58, 0x600, 11, &[0xDEAD_BEEF]);
        let d = parse(&m.res()).unwrap();
        assert!(d.errors.is_empty(), "{:?}", d.errors);
        assert_eq!(d.models, [7, 9, 10]);
        assert_eq!(d.samplers, [0xDEAD_BEEF]);
    }

    #[test]
    fn a_chain_that_runs_in_a_circle_is_reported() {
        let mut m = Mem::new();
        m.map(0x40, 0x400, 3, &[10, 7]);
        // The second entry of slot 1 points back to the first.
        m.ptr(0x400 + 3 * 8 + 0x20 + 0x10, 0x400 + 3 * 8);
        m.map(0x58, 0x600, 11, &[5]);
        let d = parse(&m.res()).unwrap();
        assert_eq!(d.errors, ["models: a hash map with more than its 2 entries"]);
        assert!(d.models.is_empty());
        assert_eq!(d.samplers, [5]);
    }

    #[test]
    fn a_hash_map_of_an_absurd_size_is_reported() {
        let mut m = Mem::new();
        m.map(0x58, 0x600, 11, &[5]);
        m.put(0x60, &u32::MAX.to_le_bytes());
        let d = parse(&m.res()).unwrap();
        assert_eq!(d.errors.len(), 1);
        assert!(d.errors[0].starts_with("samplers: "), "{:?}", d.errors);
    }

    #[test]
    fn a_name_pointing_outside_the_resource_is_an_error() {
        let mut m = Mem::new();
        m.ptr(0x10, 0x9000);
        assert!(matches!(parse(&m.res()), Err(ResourceError::OutOfBounds { .. } | ResourceError::BadPointer(_))));
    }

    #[test]
    fn a_broken_rule_dictionary_is_reported_and_the_others_still_read() {
        let mut m = Mem::new();
        m.rules(0x200, 0x400, 0x20, &[Some("emit")]);
        m.ptr(0x28, 0x9000);
        m.ptr(0x30, 0x200);
        let d = parse(&m.res()).unwrap();
        assert_eq!(d.errors.len(), 1);
        assert!(d.errors[0].starts_with("effects: "), "{:?}", d.errors);
        assert!(d.effects.is_empty());
        assert_eq!(d.emitters, ["emit"]);
    }

    #[test]
    fn a_resource_too_small_for_its_root_is_an_error() {
        let res = Resource { version: 1, system: vec![0; 0x20], graphics: vec![] };
        assert!(matches!(parse(&res), Err(ResourceError::OutOfBounds { .. })));
    }
}
