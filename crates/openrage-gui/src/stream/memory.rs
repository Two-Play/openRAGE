//! How much memory a map may take, by what the computer has and what is free: the models kept beyond it are let go
//! of, those not drawn for longest first, and what stands around the camera is shown less far when that is not enough.

use std::collections::HashMap;
use std::sync::Arc;

use super::Kept;
use crate::ModelPreview;

const MIB: u64 = 1 << 20;

/// A map always gets this much, or there is nothing to see.
const LEAST: u64 = 768 * MIB;
/// What the models not drawn may fill of a graphics card with memory of its own, together with those drawn.
const CARD: u64 = 4096 * MIB;
/// How much less far things are shown at a time, and the least of all.
const LESS: f32 = 0.85;
const NEAREST: f32 = 0.3;

/// The memory of the computer, in bytes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Computer {
    pub total: u64,
    pub free: u64,
}

impl Computer {
    fn now(system: &mut sysinfo::System) -> Self {
        system.refresh_memory();
        Self { total: system.total_memory(), free: system.available_memory() }
    }

    /// One with 8 GiB, half of it free: for where the system does not say.
    const UNKNOWN: Self = Self { total: 8192 * MIB, free: 4096 * MIB };
}

/// What models take, in bytes.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Taken {
    /// Of the computer's memory.
    pub ram: u64,
    /// On the graphics card.
    pub card: u64,
}

impl std::fmt::Display for Taken {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{} MiB and {} MiB on the graphics card", self.ram / MIB, self.card / MIB)
    }
}

/// The most the map's models may take now, when they take `held` of the computer's memory: a quarter of all there is,
/// and no more than leaves an eighth of it free for everything else.
fn most(computer: Computer, held: u64) -> u64 {
    let spare = (held + computer.free).saturating_sub(computer.total / 8);
    (computer.total / 4).min(spare).max(LEAST)
}

/// `OPENRAGE_MAP_MEMORY=<MiB>`: what a map may take instead, on the graphics card too.
fn wanted_most() -> Option<u64> {
    std::env::var("OPENRAGE_MAP_MEMORY").ok()?.parse::<u64>().ok().map(|mib| mib.max(1) * MIB)
}

/// Keeps a map within the computer's memory.
pub struct Memory {
    /// What tells how much memory there is.
    system: Option<sysinfo::System>,
    /// Told by the user, instead of what the computer has.
    fixed: Option<u64>,
    /// The graphics card has no memory of its own but uses the computer's.
    shared: bool,
    /// The most the models may take, as of the last round.
    most: u64,
    /// How far things are shown, of how far they should be.
    pub reach: f32,
}

impl Memory {
    pub fn new() -> Self {
        let fixed = wanted_most();
        Self::with(fixed, fixed.is_some() || crate::gpu::shares_memory())
    }

    pub(super) fn with(fixed: Option<u64>, shared: bool) -> Self {
        Self { system: sysinfo::System::new().ok(), fixed, shared, most: fixed.unwrap_or(u64::MAX), reach: 1.0 }
    }

    /// What of `taken` is the computer's memory.
    fn ram(&self, taken: Taken) -> u64 {
        if self.shared { taken.ram + taken.card } else { taken.ram }
    }

    fn is_too_much(&self, taken: Taken) -> bool {
        self.ram(taken) > self.most || !self.shared && taken.card > CARD
    }

    /// Lets go of the models not drawn for longest until the rest fits, and looks how much may be taken from now on.
    pub fn make_room(&mut self, models: &mut HashMap<u32, Kept>, turn: u64) {
        let mut held = Held::of(models.values());
        let ram = self.ram(held.taken);
        let computer = self.system.as_mut().map(Computer::now).filter(|c| c.total > 0);
        self.most = self.fixed.unwrap_or_else(|| most(computer.unwrap_or(Computer::UNKNOWN), ram));
        log::debug!("The map's models take {}, of {} MiB at most", held.taken, self.most / MIB);
        #[cfg(debug_assertions)]
        log::debug!("On the graphics card: {}", crate::gpu::held());
        if !self.is_too_much(held.taken) {
            return;
        }
        let mut idle: Vec<(u64, u32)> =
            models.iter().filter(|(_, k)| !k.far && k.drawn < turn).map(|(m, k)| (k.drawn, *m)).collect();
        idle.sort_unstable();
        for (_, m) in idle {
            if !self.is_too_much(held.taken) {
                break;
            }
            if let Some(gone) = models.remove(&m) {
                held.remove(&gone.preview);
            }
        }
    }

    /// Whether the models drawn in this round leave room for more.
    pub fn has_room(&self, models: &HashMap<u32, Kept>, turn: u64) -> bool {
        self.ram(drawn(models, turn)) < self.most
    }

    /// Shows things less far when those drawn alone take too much, and farther again all is loaded where the camera
    /// moved to (`settled`) and there is less. True when that changed.
    pub fn fit_reach(&mut self, models: &HashMap<u32, Kept>, turn: u64, settled: bool) -> bool {
        let taken = self.ram(drawn(models, turn)) as f32;
        let before = self.reach;
        // Twice as far is four times as many things.
        let farther = taken / (LESS * LESS);
        if taken > self.most as f32 {
            self.reach = (self.reach * LESS).max(NEAREST);
        } else if settled && farther < self.most as f32 * 0.9 {
            self.reach = (self.reach / LESS).min(1.0);
        }
        if self.reach < before {
            log::info!("The map shows things {:.0} % as far, to fit in {} MiB", self.reach * 100.0, self.most / MIB);
        }
        self.reach != before
    }
}

/// What the models drawn in this round take, with those always kept.
fn drawn(models: &HashMap<u32, Kept>, turn: u64) -> Taken {
    Held::of(models.values().filter(|k| k.far || k.drawn >= turn)).taken
}

/// What some models take; pictures several of them show count once.
#[derive(Default)]
struct Held {
    taken: Taken,
    /// How many of the models show a picture, by its address.
    pictures: HashMap<usize, u32>,
}

impl Held {
    fn of<'a>(models: impl Iterator<Item = &'a Kept>) -> Self {
        let mut held = Self::default();
        models.for_each(|k| held.add(&k.preview));
        held
    }

    fn add(&mut self, preview: &Arc<ModelPreview>) {
        let own = shape(preview);
        self.taken.ram += own.ram;
        self.taken.card += own.card;
        for picture in preview.materials.images() {
            let models = self.pictures.entry(Arc::as_ptr(picture) as usize).or_default();
            if *models == 0 {
                self.taken.card += picture.bytes() as u64;
            }
            *models += 1;
        }
    }

    fn remove(&mut self, preview: &Arc<ModelPreview>) {
        let own = shape(preview);
        self.taken.ram -= own.ram;
        self.taken.card -= own.card;
        for picture in preview.materials.images() {
            let models = self.pictures.entry(Arc::as_ptr(picture) as usize).or_default();
            *models = models.saturating_sub(1);
            if *models == 0 {
                self.taken.card -= picture.bytes() as u64;
            }
        }
    }
}

/// What the shape of a model takes: as read, and on the graphics card.
fn shape(preview: &ModelPreview) -> Taken {
    Taken { ram: preview.loaded.shape_bytes() as u64, card: crate::gpu::shape_bytes(&preview.loaded) as u64 }
}

#[cfg(test)]
mod tests {
    use super::super::tests::plain_preview;
    use super::*;

    const GIB: u64 = 1 << 30;

    fn model(drawn: u64, far: bool) -> Kept {
        Kept { drawn, ..super::super::kept(plain_preview(), far, true) }
    }

    /// What one of the models of these tests takes of the computer's memory.
    fn one() -> u64 {
        Held::of([model(0, false)].iter()).taken.ram
    }

    #[test]
    fn a_map_takes_a_quarter_of_the_memory() {
        assert_eq!(most(Computer { total: 16 * GIB, free: 12 * GIB }, 0), 4 * GIB);
        assert_eq!(most(Computer { total: 64 * GIB, free: 40 * GIB }, 3 * GIB), 16 * GIB);
    }

    #[test]
    fn a_map_leaves_room_for_other_programs() {
        // 1 GiB is held and 3 are free, 2 of which stay so.
        assert_eq!(most(Computer { total: 16 * GIB, free: 3 * GIB }, GIB), 2 * GIB);
        assert_eq!(most(Computer { total: 16 * GIB, free: 0 }, 0), LEAST);
    }

    #[test]
    fn those_not_drawn_for_longest_go_until_the_rest_fits() {
        let mut models: HashMap<u32, Kept> = (0..6).map(|m| (m, model(u64::from(m), false))).collect();
        models.insert(6, model(0, true));
        let mut memory = Memory::with(Some(one() * 4), false);
        memory.make_room(&mut models, 5);
        let mut left: Vec<u32> = models.into_keys().collect();
        left.sort_unstable();
        assert_eq!(left, [3, 4, 5, 6], "the one always kept and the newest");
    }

    #[test]
    fn what_is_drawn_is_never_let_go_of() {
        let mut models: HashMap<u32, Kept> = (0..4).map(|m| (m, model(9, false))).collect();
        let mut memory = Memory::with(Some(one()), false);
        memory.make_room(&mut models, 9);
        assert_eq!(models.len(), 4);
        assert!(!memory.has_room(&models, 9));
    }

    #[test]
    fn things_are_shown_less_far_when_those_drawn_do_not_fit() {
        let models: HashMap<u32, Kept> = (0..4).map(|m| (m, model(9, false))).collect();
        let mut memory = Memory::with(Some(one() * 2), false);
        assert!(memory.fit_reach(&models, 9, false));
        assert_eq!(memory.reach, LESS);
        (0..20).for_each(|_| _ = memory.fit_reach(&models, 9, false));
        assert_eq!(memory.reach, NEAREST);
        assert!(!memory.fit_reach(&models, 9, false), "no nearer, so that there is something to see");
    }

    #[test]
    fn things_are_shown_farther_again_where_there_are_fewer() {
        let models: HashMap<u32, Kept> = HashMap::from([(0, model(9, false))]);
        let mut memory = Memory::with(Some(one() * 4), false);
        memory.reach = LESS;
        assert!(!memory.fit_reach(&models, 9, false), "not while the camera stands still");
        assert!(memory.fit_reach(&models, 9, true));
        assert_eq!(memory.reach, 1.0);
    }

    #[test]
    fn without_a_graphics_card_of_its_own_its_memory_counts_too() {
        let taken = Taken { ram: 3, card: 4 };
        assert_eq!(Memory::with(None, true).ram(taken), 7);
        assert_eq!(Memory::with(None, false).ram(taken), 3);
    }
}
