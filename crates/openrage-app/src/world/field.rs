//! Flying over a whole map that has no levels of detail to stream (GTA V as
//! read here, GTA IV): the detailed objects around the camera, and where a
//! flight starts.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rage_crypto::GtaVKeys;
use rage_formats::math::{IDENTITY, Mat4};
use rayon::prelude::*;

use super::{Files, MapEntity, Placed, World, load_placed, map_entities, read_map, shown_in_scenes};
use crate::models::LoadedModel;

/// The objects of a map around a point, and their models.
pub trait NearField: Send {
    /// Every detailed object placed within `radius` metres (horizontally) of
    /// `centre`: its model's name and where it stands.
    fn objects_near(&mut self, centre: [f32; 3], radius: f32) -> Vec<(String, Mat4)>;
    /// The models of these names with their textures; those that cannot be
    /// loaded are left out.
    fn load(&self, names: &[String]) -> Vec<(String, LoadedModel)>;
    /// Whether the model of this name is ground, which is loaded before what stands on it.
    fn is_ground(&self, _name: &str) -> bool {
        false
    }
    /// How many models are shown at the same time at most (the nearest).
    fn most(&self) -> usize {
        usize::MAX
    }
}

/// How wide and high the textures of the map's models are kept at most, and
/// how many models are read at the same time: each brings the whole
/// dictionaries of its textures until it is made lean.
const LEAN: (u32, usize) = (1024, 8);
/// The same for RDR2, whose models bring far more and larger ones.
const LEAN_UNNAMED: (u32, usize) = (512, 4);
/// How many of RDR2's models are shown at most, so that a town does not fill the memory.
const LEAN_MOST: usize = 2000;

/// The side of the squares in which [`densest`] counts (metres).
pub const CELL: f32 = 400.0;

/// The middle of the square of `cell` metres that holds the most points, at
/// the median height of its points; `None` without points.
pub fn densest(points: impl IntoIterator<Item = [f32; 3]>, cell: f32) -> Option<[f32; 3]> {
    let mut cells: HashMap<(i64, i64), Vec<f32>> = HashMap::new();
    for p in points.into_iter().filter(|p| p.iter().all(|v| v.is_finite())) {
        let key = ((p[0] / cell).floor() as i64, (p[1] / cell).floor() as i64);
        cells.entry(key).or_default().push(p[2]);
    }
    // The most points; on a tie the lowest square, so the answer does not depend on the order.
    let ((x, y), mut heights) = cells.into_iter().max_by(|a, b| a.1.len().cmp(&b.1.len()).then(b.0.cmp(&a.0)))?;
    heights.sort_by(f32::total_cmp);
    let z = heights[heights.len() / 2];
    Some([(x as f32 + 0.5) * cell, (y as f32 + 0.5) * cell, z])
}

/// GTA V's map around the camera: the detailed objects of the map files
/// (`.ymap`) whose extents reach it. Files read are kept while they are near.
pub struct Field {
    world: World,
    files: Files,
    game: PathBuf,
    keys: Option<Arc<GtaVKeys>>,
    /// Detailed objects shown in scenes, by map file.
    read: HashMap<String, Arc<Vec<MapEntity>>>,
    /// RDR2: objects whose name is not known are shown too (their files are
    /// found by the hash), and the models keep only small textures.
    unnamed: bool,
    /// The threads that read RDR2's models (they keep small dictionaries).
    few: Option<rayon::ThreadPool>,
}

impl Field {
    pub fn new(world: World, files: Files, game: &Path, keys: Option<Arc<GtaVKeys>>) -> Self {
        Self { world, files, game: game.to_owned(), keys, read: HashMap::new(), unnamed: false, few: None }
    }

    /// The same, showing the objects without a known name too.
    pub fn with_unnamed(mut self) -> Self {
        self.unnamed = true;
        let (side, at_once) = LEAN_UNNAMED;
        let small = move |_| crate::models::keep_small_on_this_thread(side);
        self.few = rayon::ThreadPoolBuilder::new().num_threads(at_once).start_handler(small).build().ok();
        self
    }

    /// Where a flight starts: amid the most map files.
    pub fn start(&self) -> Option<[f32; 3]> {
        densest(self.world.maps.iter().map(|(_, lo, hi)| std::array::from_fn(|k| (lo[k] + hi[k]) / 2.0)), CELL)
    }

    /// The map files whose extents reach within `radius` of `centre` (horizontally).
    fn maps_near(&self, centre: [f32; 3], radius: f32) -> Vec<&str> {
        let reaches =
            |lo: &[f32; 3], hi: &[f32; 3]| (0..2).all(|k| centre[k] + radius >= lo[k] && centre[k] - radius <= hi[k]);
        self.world.maps.iter().filter(|(_, lo, hi)| reaches(lo, hi)).map(|(p, ..)| p.as_str()).collect()
    }
}

/// How far from the camera an object may stand to be shown: room shells are
/// large and placed by a corner, so they reach further.
pub(super) fn reach(e: &MapEntity, radius: f32) -> f32 {
    if e.in_interior && e.placed.archetype.contains("shell") { radius * 2.5 } else { radius }
}

/// Whether an object is shown: as in scenes, with `unnamed` those without a known name too.
fn shown(archetype: &str, unnamed: bool) -> bool {
    if !unnamed {
        return shown_in_scenes(archetype);
    }
    // Without the names of the shaders, what only helps the game (tracks pressed into the
    // ground, tests for what is hidden) cannot be told from what is seen: left out by name.
    let helps = ["heighttracks", "_decal", "_occ"].iter().any(|h| archetype.contains(h));
    !helps && shown_in_scenes(archetype.trim_start_matches("hash_"))
}

impl NearField for Field {
    fn objects_near(&mut self, centre: [f32; 3], radius: f32) -> Vec<(String, Mat4)> {
        let wanted: Vec<String> = self.maps_near(centre, radius).into_iter().map(str::to_owned).collect();
        let unread: Vec<&String> = wanted.iter().filter(|p| !self.read.contains_key(*p)).collect();
        let (world, game, keys, unnamed) = (&self.world, &self.game, &self.keys, self.unnamed);
        let fresh: Vec<(String, Arc<Vec<MapEntity>>)> = unread
            .par_iter()
            .map(|vpath| {
                let xml = read_map(game, keys.clone(), vpath).unwrap_or_default();
                let shown = map_entities(world, &xml)
                    .into_iter()
                    .filter(|e| e.high_detail && shown(&e.placed.archetype, unnamed));
                ((*vpath).clone(), Arc::new(shown.collect()))
            })
            .collect();
        self.read.extend(fresh);
        // What is farther than twice the reach is read again when the camera comes back.
        let kept: HashSet<String> = self.maps_near(centre, radius * 2.0).into_iter().map(str::to_owned).collect();
        self.read.retain(|p, _| kept.contains(p));
        let within = |t: &Mat4, r: f32| (t[12] - centre[0]).powi(2) + (t[13] - centre[1]).powi(2) <= r * r;
        wanted
            .iter()
            .filter_map(|p| self.read.get(p))
            .flat_map(|entities| entities.iter())
            .filter(|e| within(&e.placed.transform, reach(e, radius)))
            .map(|e| (e.placed.archetype.clone(), e.placed.transform))
            .collect()
    }

    fn is_ground(&self, name: &str) -> bool {
        self.files.models.get(name).is_some_and(|path| path.contains("/terrain/"))
    }

    fn most(&self) -> usize {
        if self.unnamed { LEAN_MOST } else { usize::MAX }
    }

    fn load(&self, names: &[String]) -> Vec<(String, LoadedModel)> {
        match &self.few {
            Some(few) => few.install(|| self.load_lean(names, LEAN_UNNAMED)),
            None => self.load_lean(names, LEAN),
        }
    }
}

impl Field {
    /// The models of these names made lean, `at_once` at the same time.
    fn load_lean(&self, names: &[String], (side, at_once): (u32, usize)) -> Vec<(String, LoadedModel)> {
        let lean = |(name, mut model): (String, LoadedModel)| {
            model.make_lean(side);
            (name, model)
        };
        names
            .chunks(at_once)
            .flat_map(|some| self.load_some(some).into_par_iter().map(lean).collect::<Vec<_>>())
            .collect()
    }

    /// The models of these names, all at the same time.
    fn load_some(&self, names: &[String]) -> Vec<(String, LoadedModel)> {
        let placed: Vec<Placed> = names.iter().map(|n| Placed { archetype: n.clone(), transform: IDENTITY }).collect();
        load_placed(&self.world, &self.files, &self.game, self.keys.clone(), &placed, &|_, _| {})
            .into_iter()
            .map(|(name, model, _)| (name, model))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_densest_square_wins_at_the_median_height() {
        let points = [[10.0, 10.0, 5.0], [20.0, 30.0, 1.0], [399.0, 1.0, 9.0], [900.0, 900.0, 0.0]];
        assert_eq!(densest(points, 400.0), Some([200.0, 200.0, 5.0]));
        assert_eq!(densest([[-10.0, -10.0, 3.0]], 400.0), Some([-200.0, -200.0, 3.0]));
    }

    #[test]
    fn no_points_give_no_place_and_broken_ones_are_skipped() {
        assert_eq!(densest(std::iter::empty(), 400.0), None);
        assert_eq!(densest([[f32::NAN, 0.0, 0.0]], 400.0), None);
    }

    #[test]
    fn a_tie_goes_to_the_lowest_square_whatever_the_order() {
        let a = [[10.0, 10.0, 0.0], [810.0, 10.0, 0.0]];
        let b = [[810.0, 10.0, 0.0], [10.0, 10.0, 0.0]];
        assert_eq!(densest(a, 400.0), densest(b, 400.0));
        assert_eq!(densest(a, 400.0), Some([200.0, 200.0, 0.0]));
    }

    #[test]
    fn objects_without_a_known_name_are_shown_only_when_asked_for() {
        assert!(shown("house_01", false) && shown("house_01", true));
        assert!(!shown("hash_0a1b2c3d", false) && shown("hash_0a1b2c3d", true));
        assert!(!shown("house_01_lod", true) && !shown("door_proxy", true));
        assert!(!shown("l_09_decal_mud001", true) && shown("l_09_decal_mud001", false));
    }

    #[test]
    fn a_shell_inside_an_interior_reaches_further() {
        let entity = |name: &str, in_interior| MapEntity {
            placed: Placed { archetype: name.into(), transform: IDENTITY },
            high_detail: true,
            in_interior,
        };
        assert_eq!(reach(&entity("v_shell_01", true), 100.0), 250.0);
        assert_eq!(reach(&entity("v_shell_01", false), 100.0), 100.0);
        assert_eq!(reach(&entity("chair", true), 100.0), 100.0);
    }
}
