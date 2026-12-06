//! Flying over a whole map that has no levels of detail to stream (GTA V as
//! read here, GTA IV): the detailed objects around the camera, and where a
//! flight starts.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use rage_crypto::GtaVKeys;
use rage_formats::math::{IDENTITY, Mat4};
use rayon::prelude::*;

use super::{Files, LodLink, LodLinks, MapEntity, Placed, World, load_placed, map_file, read_map, shown_in_scenes};
use crate::models::LoadedModel;

/// Which levels of detail a map shows: chosen by distance as in the game, or
/// one of them only, to see what each holds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Levels {
    #[default]
    Auto,
    /// The detailed objects around the camera, with no stand-in among them.
    Detail,
    /// The low-detail stand-ins only, the finest of them up close too.
    StandIns,
}

/// The objects of a map around a point, and their models.
pub trait NearField: Send {
    /// Every detailed object placed within `radius` metres (horizontally) of
    /// `centre`: its model's name and where it stands.
    fn objects_near(&mut self, centre: [f32; 3], radius: f32) -> Vec<(String, Mat4)>;
    /// The models of these names with their textures; those that cannot be
    /// loaded are left out.
    fn load(&self, names: &[String]) -> Vec<(String, LoadedModel)>;
    /// The low-detail stand-ins seen beyond `radius` from `centre`, asked
    /// for right after [`NearField::objects_near`] with the same place:
    /// each with the distance it takes over from finer ones at.
    fn objects_far(&mut self, _centre: [f32; 3], _radius: f32) -> Vec<(String, Mat4, f32)> {
        Vec::new()
    }
    /// Whether the model of this name is ground, which is loaded before what stands on it.
    fn is_ground(&self, _name: &str) -> bool {
        false
    }
    /// How many models are shown at the same time at most (the nearest).
    fn most(&self) -> usize {
        usize::MAX
    }
    /// Changes when other objects are near the same place than before (something was switched on or off).
    fn revision(&self) -> u64 {
        0
    }
    /// Which levels of detail to give from now on.
    fn set_levels(&mut self, _levels: Levels) {}
}

/// A part of the map that is not there in the game until its story asks
/// for it, and lies where other parts lie: shown only when switched on.
pub struct Extra {
    pub label: &'static str,
    /// What the names of its map files start with.
    starts: &'static [&'static str],
    /// The square its map files lie in (west, south, east, north), where the names are not enough.
    within: Option<[f32; 4]>,
}

/// GTA V's: the prologue's town, the island of the Cayo Perico heist and the aircraft carrier.
pub const GTA5_EXTRAS: &[Extra] = &[
    Extra { label: "North Yankton", starts: &["prologue", "plg_"], within: None },
    Extra { label: "Cayo Perico", starts: &["h4_"], within: Some([3000.0, -7500.0, 7000.0, -3500.0]) },
    Extra { label: "Aircraft carrier", starts: &["hei_carrier"], within: None },
];

impl Extra {
    /// Whether the map file at `vpath` between `lo` and `hi` belongs to it.
    fn has(&self, vpath: &str, lo: &[f32; 3], hi: &[f32; 3]) -> bool {
        let name = vpath.rsplit('/').next().unwrap_or(vpath).to_ascii_lowercase();
        let (x, y) = ((lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0);
        let inside = self.within.is_none_or(|[w, s, e, n]| x >= w && x <= e && y >= s && y <= n);
        inside && self.starts.iter().any(|start| name.starts_with(start))
    }
}

/// The update a file of the game came with (`mpheist` of `…/dlcpacks/mpheist/…`); none: the game itself.
fn pack(vpath: &str) -> String {
    let lower = vpath.to_ascii_lowercase();
    let after = |folder: &str| lower.split_once(folder).and_then(|(_, rest)| rest.split('/').next().map(str::to_owned));
    after("dlcpacks/").or_else(|| after("dlc_patch/")).unwrap_or_default()
}

/// What of a map is shown only when switched on; shared with whoever switches.
#[derive(Default)]
pub struct Switches {
    /// One bit for each group of interiors.
    interiors: AtomicU64,
    /// One bit for each of the map's [`Extra`]s.
    extras: AtomicU32,
}

impl Switches {
    /// Shows or hides the interiors of this group.
    pub fn show_interiors(&self, group: usize, on: bool) {
        let one = 1u64 << group.min(63);
        if on {
            self.interiors.fetch_or(one, Ordering::Relaxed);
        } else {
            self.interiors.fetch_and(!one, Ordering::Relaxed);
        }
    }

    /// Shows or hides the extra of this number.
    pub fn show_extra(&self, number: usize, on: bool) {
        let one = 1u32 << number.min(31);
        if on {
            self.extras.fetch_or(one, Ordering::Relaxed);
        } else {
            self.extras.fetch_and(!one, Ordering::Relaxed);
        }
    }

    fn interiors(&self, group: usize) -> bool {
        self.interiors.load(Ordering::Relaxed) >> group.min(63) & 1 == 1
    }

    fn extra(&self, number: usize) -> bool {
        self.extras.load(Ordering::Relaxed) >> number.min(31) & 1 == 1
    }

    fn revision(&self) -> u64 {
        let extras = u64::from(self.extras.load(Ordering::Relaxed));
        self.interiors.load(Ordering::Relaxed) ^ extras.wrapping_mul(0x9E37_79B9_7F4A_7C15)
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

/// The middle of the `points` in the square around `square` (as [`densest`] gives it), at its height.
fn amid(points: &[[f32; 3]], square: [f32; 3]) -> Option<[f32; 3]> {
    let inside: Vec<&[f32; 3]> =
        points.iter().filter(|p| (0..2).all(|k| (p[k] - square[k]).abs() <= CELL / 2.0)).collect();
    let mean = |k: usize| inside.iter().map(|p| p[k]).sum::<f32>() / inside.len() as f32;
    (!inside.is_empty()).then(|| [mean(0), mean(1), square[2]])
}

/// GTA V's map around the camera: the detailed objects of the map files
/// (`.ymap`) whose extents reach it. Files read are kept while they are near.
pub struct Field {
    world: World,
    files: Files,
    game: PathBuf,
    keys: Option<Arc<GtaVKeys>>,
    /// The objects shown in scenes, by map file: the detailed ones and the
    /// low-detail stand-ins seen from afar.
    read: HashMap<String, Arc<ReadMap>>,
    /// RDR2: objects whose name is not known are shown too (their files are
    /// found by the hash), and the models keep only small textures.
    unnamed: bool,
    /// The threads that read RDR2's models (they keep small dictionaries).
    few: Option<rayon::ThreadPool>,
    /// The parts of the map shown only when switched on, the one each map
    /// file belongs to (as [`World::maps`]), and what is switched on.
    extras: &'static [Extra],
    extra_of: Vec<Option<usize>>,
    switches: Arc<Switches>,
    /// The updates whose map files place interiors (the game itself: empty), each a group to switch on.
    interiors: Vec<String>,
    levels: Levels,
}

impl Field {
    pub fn new(world: World, files: Files, game: &Path, keys: Option<Arc<GtaVKeys>>) -> Self {
        let mut field = Self {
            world,
            files,
            game: game.to_owned(),
            keys,
            read: HashMap::new(),
            unnamed: false,
            few: None,
            extras: &[],
            extra_of: Vec::new(),
            switches: Arc::default(),
            interiors: Vec::new(),
            levels: Levels::Auto,
        };
        field.interiors = field.world.with_interiors.iter().map(|vpath| pack(vpath)).collect();
        field.interiors.sort_unstable();
        field.interiors.dedup();
        field.set_extras(GTA5_EXTRAS);
        field
    }

    fn set_extras(&mut self, extras: &'static [Extra]) {
        let of = |(vpath, lo, hi): &(String, [f32; 3], [f32; 3])| extras.iter().position(|e| e.has(vpath, lo, hi));
        self.extra_of = self.world.maps.iter().map(of).collect();
        self.extras = extras;
    }

    /// The switches for what is shown only when asked for.
    pub fn switches(&self) -> Arc<Switches> {
        Arc::clone(&self.switches)
    }

    /// The parts of the map that can be switched on, each with where a flight to it starts;
    /// those the game does not have are left out (their number stays).
    pub fn extras(&self) -> Vec<(usize, &'static str, [f32; 3])> {
        let middle = |(_, lo, hi): &(String, [f32; 3], [f32; 3])| std::array::from_fn(|k| (lo[k] + hi[k]) / 2.0);
        let at = |number: usize| {
            let own = self.world.maps.iter().zip(&self.extra_of).filter(|(_, of)| **of == Some(number));
            let middles: Vec<[f32; 3]> = own.map(|(map, _)| middle(map)).collect();
            amid(&middles, densest(middles.iter().copied(), CELL)?)
        };
        self.extras.iter().enumerate().filter_map(|(n, e)| Some((n, e.label, at(n)?))).collect()
    }

    /// The groups of interiors that can be switched on, each with its number and the update
    /// it came with (the game itself: empty). One group for all where the map files do not tell.
    pub fn interiors(&self) -> Vec<(usize, String)> {
        if self.interiors.is_empty() {
            return vec![(0, String::new())];
        }
        self.interiors.iter().cloned().enumerate().map(|(n, pack)| (n.min(63), pack)).collect()
    }

    /// Whether the interiors the map file at `vpath` places are shown.
    fn shows_interiors(&self, vpath: &str) -> bool {
        let group = self.interiors.binary_search(&pack(vpath)).unwrap_or(0);
        self.switches.interiors(group)
    }

    /// The same, showing the objects without a known name too.
    pub fn with_unnamed(mut self) -> Self {
        self.unnamed = true;
        self.set_extras(&[]);
        let (side, at_once) = LEAN_UNNAMED;
        let small = move |_| crate::models::keep_small_on_this_thread(side);
        self.few = rayon::ThreadPoolBuilder::new().num_threads(at_once).start_handler(small).build().ok();
        self
    }

    /// Where a flight starts: amid the most map files.
    pub fn start(&self) -> Option<[f32; 3]> {
        let always = self.world.maps.iter().zip(&self.extra_of).filter(|(_, of)| of.is_none());
        densest(always.map(|((_, lo, hi), _)| std::array::from_fn(|k| (lo[k] + hi[k]) / 2.0)), CELL)
    }

    /// The map files whose extents reach within `radius` of `centre` (horizontally).
    fn maps_near(&self, centre: [f32; 3], radius: f32) -> Vec<&str> {
        let reaches =
            |lo: &[f32; 3], hi: &[f32; 3]| (0..2).all(|k| centre[k] + radius >= lo[k] && centre[k] - radius <= hi[k]);
        let on = |of: &Option<usize>| of.is_none_or(|number| self.switches.extra(number));
        let shown = self.world.maps.iter().zip(&self.extra_of).filter(|(_, of)| on(of));
        shown.filter(|((_, lo, hi), _)| reaches(lo, hi)).map(|((p, ..), _)| p.as_str()).collect()
    }
}

/// How far from the camera an object may stand to be shown: room shells are
/// large and placed by a corner, so they reach further.
pub(super) fn reach(e: &MapEntity, radius: f32) -> f32 {
    if e.in_interior && e.placed.archetype.contains("shell") { radius * 2.5 } else { radius }
}

/// A map file's name as others name it as their parent: without folders and `.ymap`.
fn map_name(vpath: &str) -> String {
    let file = vpath.rsplit('/').next().unwrap_or(vpath);
    file.strip_suffix(".ymap").unwrap_or(file).to_ascii_lowercase()
}

/// Whether a low-detail stand-in is drawn from `centre`. As in the game, a
/// stand-in and the finer ones it stands in for are never drawn together:
/// whether it hands over to them is told by the distance to it alone
/// ([`handed_over`]), for them as for itself. So it is drawn where its
/// coarser one, `parent`, has handed over to it and it has not handed over
/// to its finer ones. Without a coarser one (or one not read), it is drawn
/// as far as its own distance reaches; one that nothing coarser takes over
/// from (much of GTA V's ground near towns) reaches [`ALONE_REACH`] at
/// least, where the game's distance settings would still show it, rather
/// than leave a hole.
pub(super) fn seen_from_afar(
    e: &MapEntity,
    own: &LodLink,
    parent: Option<&LodLink>,
    centre: [f32; 3],
    radius: f32,
) -> bool {
    let t = &e.placed.transform;
    let reach = if e.has_parent { e.lod_dist } else { e.lod_dist.max(ALONE_REACH) };
    let after_coarser = match parent {
        Some(p) => handed_over(p, centre, radius),
        None => distance([t[12], t[13], t[14]], centre) <= reach,
    };
    after_coarser && !handed_over(own, centre, radius)
}

/// Whether a detailed object is drawn from `centre`: where its stand-in has
/// handed over to the detailed ones ([`handed_over`]); without one, within
/// its reach of `radius`.
/// The finest stand-in, where it has handed over to the detailed objects:
/// shown in their place when only stand-ins are wanted.
pub(super) fn finest_up_close(
    e: &MapEntity,
    own: &LodLink,
    parent: Option<&LodLink>,
    centre: [f32; 3],
    radius: f32,
) -> bool {
    let t = &e.placed.transform;
    let after_coarser = parent.is_none_or(|p| handed_over(p, centre, radius));
    own.level == 1 && after_coarser && distance([t[12], t[13], t[14]], centre) <= e.lod_dist.max(radius)
}

pub(super) fn seen_near(e: &MapEntity, stand_in: Option<&LodLink>, centre: [f32; 3], radius: f32) -> bool {
    let t = &e.placed.transform;
    match stand_in {
        Some(s) => handed_over(s, centre, radius),
        None => (t[12] - centre[0]).powi(2) + (t[13] - centre[1]).powi(2) <= reach(e, radius).powi(2),
    }
}

/// Whether a stand-in has handed over to the finer ones it stands in for,
/// seen from `centre`: within its hand-over distance of it. Detailed objects
/// are read only around the camera, so one standing in for them hands over
/// within `radius` at most (and at `radius` when the map gives no distance).
pub(super) fn handed_over(link: &LodLink, centre: [f32; 3], radius: f32) -> bool {
    let within = match link.level {
        1 if link.child_lod_dist <= 0.0 => radius,
        1 => link.child_lod_dist.min(radius),
        _ => link.child_lod_dist,
    };
    distance(link.position, centre) <= within
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt()
}

/// How far a stand-in without a coarser one is drawn at least (metres).
const ALONE_REACH: f32 = 1500.0;

/// Whether a low-detail stand-in is shown: all but those that only help the
/// game, whether their names are known or not (GTA V keeps most in drawable
/// dictionaries, found by the hash).
fn shown_from_afar(archetype: &str) -> bool {
    !archetype.contains("proxy")
}

/// Whether an object is shown: as in scenes, with `unnamed` those without a known name too.
fn shown(archetype: &str, unnamed: bool) -> bool {
    if !unnamed {
        return shown_in_scenes(archetype);
    }
    // Without the names of the shaders, what only helps the game (tracks pressed into the
    // ground, tests for what is hidden) cannot be told from what is seen: left out by name.
    let helps = ["heighttracks", "_occ"].iter().any(|h| archetype.contains(h));
    !helps && shown_in_scenes(archetype.trim_start_matches("hash_"))
}

/// A map file as read: the entities shown from it, and its chain of stand-ins.
type ReadMap = (Vec<MapEntity>, LodLinks);

impl NearField for Field {
    fn objects_near(&mut self, centre: [f32; 3], radius: f32) -> Vec<(String, Mat4)> {
        let wanted: Vec<String> = self.maps_near(centre, radius).into_iter().map(str::to_owned).collect();
        let unread: Vec<&String> = wanted.iter().filter(|p| !self.read.contains_key(*p)).collect();
        let (world, game, keys, unnamed) = (&self.world, &self.game, &self.keys, self.unnamed);
        let fresh: Vec<(String, Arc<ReadMap>)> = unread
            .par_iter()
            .map(|vpath| {
                let xml = read_map(game, keys.clone(), vpath).unwrap_or_default();
                let (entities, links) = map_file(world, &xml);
                let shown = entities.into_iter().filter(|e| match e.high_detail {
                    true => shown(&e.placed.archetype, unnamed),
                    false => !e.in_interior && shown_from_afar(&e.placed.archetype),
                });
                ((*vpath).clone(), Arc::new((shown.collect(), links)))
            })
            .collect();
        self.read.extend(fresh);
        // What is farther than twice the reach is read again when the camera comes back.
        let kept: HashSet<String> = self.maps_near(centre, radius * 2.0).into_iter().map(str::to_owned).collect();
        self.read.retain(|p, _| kept.contains(p));
        let (by_name, levels) = (self.by_name(), self.levels);
        if levels == Levels::StandIns {
            return Vec::new();
        }
        wanted
            .iter()
            .filter_map(|p| Some((self.shows_interiors(p), self.read.get(p)?)))
            .flat_map(|(inside, read)| {
                let (entities, links) = (&read.0, &read.1);
                let parent_file = links.parent.as_ref().and_then(|n| by_name.get(n).copied());
                entities.iter().filter(move |e| e.high_detail && (inside || !e.in_interior)).filter(move |e| {
                    let stand_in = links.entities.get(e.index).and_then(|l| links.parent_of(l, parent_file));
                    seen_near(e, stand_in.filter(|_| levels == Levels::Auto), centre, radius)
                })
            })
            .map(|e| (e.placed.archetype.clone(), e.placed.transform))
            .collect()
    }

    fn objects_far(&mut self, centre: [f32; 3], radius: f32) -> Vec<(String, Mat4, f32)> {
        // A file seen from here contains the camera within its extents, which reach as far as
        // its objects are drawn: among those just read for the near objects.
        let seen: Vec<&str> = self.maps_near(centre, 0.0);
        let (by_name, levels) = (self.by_name(), self.levels);
        if levels == Levels::Detail {
            return Vec::new();
        }
        seen.iter()
            .filter_map(|p| self.read.get(*p))
            .flat_map(|read| {
                let (entities, links) = (&read.0, &read.1);
                let parent_file = links.parent.as_ref().and_then(|n| by_name.get(n).copied());
                entities.iter().filter(|e| !e.high_detail).filter(move |e| {
                    let Some(own) = links.entities.get(e.index) else { return false };
                    let parent = links.parent_of(own, parent_file);
                    seen_from_afar(e, own, parent, centre, radius)
                        || levels == Levels::StandIns && finest_up_close(e, own, parent, centre, radius)
                })
            })
            .map(|e| (e.placed.archetype.clone(), e.placed.transform, e.child_lod_dist.max(radius)))
            .collect()
    }

    fn is_ground(&self, name: &str) -> bool {
        self.files.models.get(name).is_some_and(|path| path.contains("/terrain/"))
    }

    fn most(&self) -> usize {
        if self.unnamed { LEAN_MOST } else { usize::MAX }
    }

    fn set_levels(&mut self, levels: Levels) {
        self.levels = levels;
    }

    fn revision(&self) -> u64 {
        self.switches.revision()
    }

    fn load(&self, names: &[String]) -> Vec<(String, LoadedModel)> {
        match &self.few {
            Some(few) => few.install(|| self.load_lean(names, LEAN_UNNAMED)),
            None => self.load_lean(names, LEAN),
        }
    }
}

impl Field {
    /// The files read, by their names: where the coarser stand-ins of a file are looked for.
    fn by_name(&self) -> HashMap<String, &LodLinks> {
        self.read.iter().map(|(p, read)| (map_name(p), &read.1)).collect()
    }

    /// The models of these names made lean, `at_once` at the same time.
    fn load_lean(&self, names: &[String], (side, at_once): (u32, usize)) -> Vec<(String, LoadedModel)> {
        let lean = |(name, mut model): (String, LoadedModel)| {
            model.make_lean(side);
            (name, model)
        };
        names
            .chunks(at_once)
            .flat_map(|some| self.load_some(some, side).into_par_iter().map(lean).collect::<Vec<_>>())
            .collect()
    }

    /// The models of these names, all at the same time; the dictionaries
    /// they share are read with textures of at most `side`.
    fn load_some(&self, names: &[String], side: u32) -> Vec<(String, LoadedModel)> {
        let placed: Vec<Placed> = names.iter().map(|n| Placed { archetype: n.clone(), transform: IDENTITY }).collect();
        load_placed(&self.world, &self.files, (&self.game, self.keys.clone(), side), &placed, &|_, _| {})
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
        assert!(!shown("l_09_heighttracks_decals02", true) && shown("l_09_decal_mud001", true));
    }

    fn field(maps: &[(&str, f32, f32)]) -> Field {
        let map = |(name, x, y): &(&str, f32, f32)| {
            ((*name).to_owned(), [x - 50.0, y - 50.0, 0.0], [x + 50.0, y + 50.0, 9.0])
        };
        let world = World { maps: maps.iter().map(map).collect(), ..World::default() };
        Field::new(world, Files::default(), Path::new("/nowhere"), None)
    }

    #[test]
    fn parts_that_are_not_always_there_are_left_out_until_switched_on() {
        let f = field(&[
            ("a/town_01.ymap", 0.0, 0.0),
            ("b/Prologue03.ymap", 20.0, 0.0),
            ("c/h4_islandx.ymap", 4500.0, -5000.0),
        ]);
        assert_eq!(f.maps_near([0.0; 3], 100.0), ["a/town_01.ymap"]);
        assert_eq!(f.start(), Some([200.0, 200.0, 4.5]));
        let (switches, before) = (f.switches(), f.revision());
        switches.show_extra(0, true);
        assert_eq!(f.maps_near([0.0; 3], 100.0), ["a/town_01.ymap", "b/Prologue03.ymap"]);
        assert_ne!(f.revision(), before);
        switches.show_extra(0, false);
        assert_eq!((f.maps_near([0.0; 3], 100.0).len(), f.revision()), (1, before));
    }

    #[test]
    fn the_parts_a_game_has_are_offered_with_where_they_lie() {
        // A club's poster of the island's update is in the town, not on the island.
        let f = field(&[("b/prologue03.ymap", 3300.0, -4900.0), ("c/h4_clubposter.ymap", 900.0, 100.0)]);
        assert_eq!(f.extras(), [(0, "North Yankton", [3300.0, -4900.0, 4.5])]);
        assert_eq!(f.maps_near([900.0, 100.0, 0.0], 100.0), ["c/h4_clubposter.ymap"]);
        assert!(field(&[("b/prologue03.ymap", 0.0, 0.0)]).with_unnamed().extras().is_empty());
    }

    #[test]
    fn switching_changes_the_revision_and_back() {
        let switches = Switches::default();
        assert!(!switches.interiors(0) && !switches.extra(2));
        let before = switches.revision();
        switches.show_interiors(3, true);
        switches.show_extra(2, true);
        assert!(switches.interiors(3) && !switches.interiors(0) && switches.extra(2) && !switches.extra(1));
        assert_ne!(switches.revision(), before);
        switches.show_interiors(3, false);
        switches.show_extra(2, false);
        assert_eq!(switches.revision(), before);
    }

    #[test]
    fn interiors_are_grouped_by_the_update_they_came_with() {
        assert_eq!(pack("update/x64/dlcpacks/MPHeist/dlc.rpf/a.ymap"), "mpheist");
        assert_eq!(pack("update/update.rpf/dlc_patch/mpbiker/a.ymap"), "mpbiker");
        assert_eq!(pack("x64h.rpf/levels/a.ymap"), "");
        let mut f = field(&[("x64h.rpf/a.ymap", 0.0, 0.0)]);
        assert_eq!(f.interiors(), [(0, String::new())]);
        f.world.with_interiors = vec!["dlcpacks/mpheist/b.ymap".into(), "x64h.rpf/a.ymap".into()];
        let f = Field::new(f.world, Files::default(), Path::new("/nowhere"), None);
        assert_eq!(f.interiors(), [(0, String::new()), (1, "mpheist".to_owned())]);
        assert!(!f.shows_interiors("dlcpacks/mpheist/b.ymap"));
        f.switches().show_interiors(1, true);
        assert!(f.shows_interiors("dlcpacks/mpheist/b.ymap") && !f.shows_interiors("x64h.rpf/a.ymap"));
    }

    #[test]
    fn a_shell_inside_an_interior_reaches_further() {
        let entity = |name: &str, in_interior| MapEntity {
            placed: Placed { archetype: name.into(), transform: IDENTITY },
            high_detail: true,
            in_interior,
            lod_dist: f32::MAX,
            child_lod_dist: 0.0,
            stands_in_for_detail: false,
            has_parent: false,
            index: 0,
        };
        assert_eq!(reach(&entity("v_shell_01", true), 100.0), 250.0);
        assert_eq!(reach(&entity("v_shell_01", false), 100.0), 100.0);
        assert_eq!(reach(&entity("chair", true), 100.0), 100.0);
    }

    /// A stand-in at `x` metres east of the camera on the ground.
    fn stand_in(x: f32, lod_dist: f32, child_lod_dist: f32, for_detail: bool, has_parent: bool) -> MapEntity {
        let mut transform = IDENTITY;
        transform[12] = x;
        MapEntity {
            placed: Placed { archetype: "a_lod".into(), transform },
            high_detail: false,
            in_interior: false,
            lod_dist,
            child_lod_dist,
            stands_in_for_detail: for_detail,
            has_parent,
            index: 0,
        }
    }

    /// A link of the chain at `x` metres east of the camera.
    fn link(level: u8, x: f32, child_lod_dist: f32) -> LodLink {
        LodLink { level, position: [x, 0.0, 0.0], child_lod_dist, parent: None }
    }

    #[test]
    fn a_stand_in_is_seen_between_where_it_hands_over_and_how_far_it_reaches() {
        // A coarse one without a coarser one hands over within 400 metres and reaches 1500.
        let coarse =
            |x| seen_from_afar(&stand_in(x, 1500.0, 400.0, false, true), &link(2, x, 400.0), None, [0.0; 3], 250.0);
        assert!(!coarse(300.0) && coarse(401.0) && coarse(1500.0) && !coarse(1501.0));
        // Without a coarser one at all it stays further still.
        let alone = stand_in(ALONE_REACH, 500.0, 150.0, false, false);
        assert!(seen_from_afar(&alone, &link(2, ALONE_REACH, 150.0), None, [0.0; 3], 250.0));
    }

    #[test]
    fn a_stand_in_for_detailed_objects_hands_over_within_the_radius_at_most() {
        let e = |x| stand_in(x, 500.0, 0.0, true, true);
        // Its own distance (150) when shorter than the radius.
        assert!(!seen_from_afar(&e(100.0), &link(1, 100.0, 150.0), None, [0.0; 3], 250.0));
        assert!(seen_from_afar(&e(200.0), &link(1, 200.0, 150.0), None, [0.0; 3], 250.0));
        // The radius when its own is longer, or missing: the detailed objects are read only within it.
        assert!(seen_from_afar(&e(300.0), &link(1, 300.0, 1000.0), None, [0.0; 3], 250.0));
        assert!(!seen_from_afar(&e(200.0), &link(1, 200.0, 0.0), None, [0.0; 3], 250.0));
    }

    #[test]
    fn a_stand_in_and_what_it_stands_in_for_are_never_drawn_together() {
        let centre = [0.0; 3];
        // A LOD 240 m away, handing over at 200: its detailed objects, 230 m away and within the radius, wait.
        let lod = link(1, 240.0, 200.0);
        let detail = |x: f32| {
            let mut e = stand_in(x, 300.0, 0.0, false, true);
            e.high_detail = true;
            e
        };
        let lod_entity = stand_in(240.0, 800.0, 200.0, true, true);
        let drawn = |c: [f32; 3]| {
            (
                seen_from_afar(&lod_entity, &lod, Some(&link(2, 0.0, 5000.0)), c, 250.0),
                seen_near(&detail(230.0), Some(&lod), c, 250.0),
            )
        };
        assert_eq!(drawn(centre), (true, false));
        // Nearer the LOD, all of it hands over at once.
        assert_eq!(drawn([100.0, 0.0, 0.0]), (false, true));
        // A detailed object without a stand-in is drawn within the radius of its own place.
        assert!(seen_near(&detail(230.0), None, centre, 250.0) && !seen_near(&detail(260.0), None, centre, 250.0));
    }

    #[test]
    fn with_stand_ins_only_the_finest_stays_where_it_handed_over() {
        let lod_entity = stand_in(100.0, 500.0, 150.0, true, true);
        let parent = link(2, 0.0, 5000.0);
        let up_close =
            |x: f32| finest_up_close(&lod_entity, &link(1, 100.0, 150.0), Some(&parent), [x, 0.0, 0.0], 250.0);
        assert!(up_close(0.0) && up_close(100.0), "where the detailed objects would be");
        assert!(!up_close(-1000.0), "beyond its own reach");
        let coarse = stand_in(100.0, 500.0, 150.0, true, true);
        assert!(!finest_up_close(&coarse, &link(2, 100.0, 150.0), None, [0.0; 3], 250.0), "only the finest");
    }

    #[test]
    fn a_stand_in_beyond_its_distance_is_seen_while_its_parent_hands_over_to_it() {
        let e = stand_in(1700.0, 1500.0, 400.0, false, true);
        let own = link(2, 1700.0, 400.0);
        let parent = |x: f32| LodLink { level: 3, position: [x, 0.0, 0.0], child_lod_dist: 1500.0, parent: None };
        assert!(!seen_from_afar(&e, &own, None, [0.0; 3], 250.0));
        assert!(seen_from_afar(&e, &own, Some(&parent(1400.0)), [0.0; 3], 250.0));
        assert!(!seen_from_afar(&e, &own, Some(&parent(1600.0)), [0.0; 3], 250.0));
    }

    #[test]
    fn the_parent_of_a_stand_in_is_the_next_level_in_its_file_or_else_in_the_parent_file() {
        let link = |level, parent| LodLink { level, position: [0.0; 3], child_lod_dist: 0.0, parent };
        let own = LodLinks {
            parent: Some("area_lod".into()),
            entities: vec![link(2, Some(0)), link(1, Some(0)), link(1, Some(1))],
        };
        let above = LodLinks { parent: None, entities: vec![link(3, None), link(4, None)] };
        // The LOD at 1 names 0: a SLOD1 in its own file.
        assert_eq!(own.parent_of(&own.entities[1], Some(&above)), Some(&own.entities[0]));
        // The SLOD1 at 0 names 0 too: its own file holds no SLOD2 there, the parent file does.
        assert_eq!(own.parent_of(&own.entities[0], Some(&above)), Some(&above.entities[0]));
        // A place holding no next level anywhere: none.
        assert_eq!(own.parent_of(&own.entities[2], Some(&above)), None);
        assert_eq!(map_name("x64.rpf/levels/cs4_LOD.ymap"), "cs4_lod");
    }
}
