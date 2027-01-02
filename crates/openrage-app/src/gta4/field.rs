//! GTA IV's map around a flying camera: the detailed objects an episode's
//! placement files put near it.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rage_formats::math::{IDENTITY, Mat4};
use rage_formats::wpl::Instance;

use super::{TextureIndex, episode_placements, is_lod_model, load_placed, named_near, texture_index};
use crate::models::LoadedModel;
use crate::world::{CELL, Levels, NearField, densest};

/// An episode's map (`""` the base game, `TLAD/`, `TBoGT/`).
pub struct Field {
    game: PathBuf,
    /// Where its models are looked for first.
    near: PathBuf,
    all: Arc<Vec<Instance>>,
    index: Arc<TextureIndex>,
    /// The low-detail stand-ins, read on first use.
    stand_ins: Option<Vec<StandIn>>,
    levels: Levels,
}

/// A low-detail stand-in for distant views: drawn between how far the
/// objects it stands in for are drawn and how far it is drawn itself.
#[derive(Debug, Clone, PartialEq)]
struct StandIn {
    name: String,
    transform: Mat4,
    child_distance: f32,
    distance: f32,
}

impl Field {
    /// Reads every placement of the episode (once per game and episode).
    pub fn new(game: &Path, episode: &str) -> Self {
        Self::with(game, episode, episode_placements(game, episode), texture_index(game))
    }

    fn with(game: &Path, episode: &str, all: Arc<Vec<Instance>>, index: Arc<TextureIndex>) -> Self {
        let near = game.join(episode.trim_end_matches('/'));
        Self { game: game.to_owned(), near, all, index, stand_ins: None, levels: Levels::Auto }
    }

    /// The episode's low-detail stand-ins: those of the placement files
    /// lying loose in its folder of maps (the game's when it has none).
    fn stand_ins(&mut self) -> &[StandIn] {
        let (game, near, index) = (&self.game, &self.near, &self.index);
        self.stand_ins.get_or_insert_with(|| {
            let files = loose_placements(&near.join("pc/data/maps"));
            let files = if files.is_empty() { loose_placements(&game.join("pc/data/maps")) } else { files };
            files.iter().flat_map(|data| file_stand_ins(index, data)).collect()
        })
    }

    /// Where a flight starts: amid the most detailed objects.
    pub fn start(&self) -> Option<[f32; 3]> {
        let detailed = |i: &&Instance| self.index.model_name(i.model_hash).is_some_and(|n| !is_lod_model(&n));
        densest(self.all.iter().filter(detailed).map(|i| i.position), CELL)
    }

    /// How many objects the episode places.
    pub fn objects(&self) -> usize {
        self.all.len()
    }
}

impl NearField for Field {
    fn objects_near(&mut self, centre: [f32; 3], radius: f32) -> Vec<(String, Mat4)> {
        if self.levels == Levels::StandIns {
            return Vec::new();
        }
        named_near(&self.index, &self.all, &[centre], radius, &[])
    }

    fn objects_far(&mut self, centre: [f32; 3], radius: f32) -> Vec<(String, Mat4, f32)> {
        let levels = self.levels;
        if levels == Levels::Detail {
            return Vec::new();
        }
        let up_close = levels == Levels::StandIns;
        self.stand_ins()
            .iter()
            .filter(|s| seen_from(s, centre, if up_close { 0.0 } else { radius }, up_close))
            .map(|s| (s.name.clone(), s.transform, s.child_distance.max(radius)))
            .collect()
    }

    fn load(&self, names: &[String]) -> Vec<(String, LoadedModel)> {
        names.chunks(AT_ONCE).flat_map(|some| self.load_lean(some)).collect()
    }

    fn set_levels(&mut self, levels: Levels) {
        self.levels = levels;
    }
}

/// How wide and high the textures of the map's models are at most, and how many models are read at the same time:
/// each brings the whole dictionaries of its textures until it is made lean.
const SIDE: u32 = 1024;
const AT_ONCE: usize = 24;

impl Field {
    /// The models of these names, keeping only the textures they show and sharing them.
    fn load_lean(&self, names: &[String]) -> Vec<(String, LoadedModel)> {
        let named: Vec<(String, Mat4)> = names.iter().map(|n| (n.clone(), IDENTITY)).collect();
        let Ok(scene) = load_placed(&self.game, &named, &self.near, &|_, _| {}) else { return Vec::new() };
        let lean = |(name, mut model, _): (String, LoadedModel, _)| {
            model.make_lean(SIDE);
            (name, model)
        };
        scene.models.into_iter().map(lean).collect()
    }
}

/// Whether a stand-in is drawn from `centre`: as in the game, and outside
/// `radius`, where the detailed objects are; `up_close` also where they would be.
fn seen_from(s: &StandIn, centre: [f32; 3], radius: f32, up_close: bool) -> bool {
    let t = &s.transform;
    let flat = (t[12] - centre[0]).powi(2) + (t[13] - centre[1]).powi(2);
    let far = (flat + (t[14] - centre[2]).powi(2)).sqrt();
    flat > radius * radius && far <= s.distance && (up_close || far > s.child_distance)
}

/// The placement files (`.wpl`) below `dir`, not those inside map archives.
fn loose_placements(dir: &Path) -> Vec<Vec<u8>> {
    let mut paths = Vec::new();
    super::collect_placement_files(dir, &mut paths);
    paths.retain(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("wpl")));
    paths.sort();
    paths.iter().filter_map(|p| std::fs::read(p).ok()).collect()
}

/// A placement file's stand-ins. Each object names the one standing in for
/// it by its number in the file; a stand-in takes over beyond the farthest
/// distance its objects there are drawn at.
fn file_stand_ins(index: &TextureIndex, data: &[u8]) -> Vec<StandIn> {
    let Ok(wpl) = rage_formats::wpl::parse(data) else { return Vec::new() };
    let mut child_distance = vec![0.0f32; wpl.instances.len()];
    for i in &wpl.instances {
        if let Some(d) = usize::try_from(i.lod).ok().and_then(|l| child_distance.get_mut(l)) {
            *d = d.max(index.draw_distance(i.model_hash).unwrap_or(0.0));
        }
    }
    wpl.instances
        .iter()
        .zip(child_distance)
        .filter_map(|(i, child_distance)| {
            let name = index.model_name(i.model_hash).filter(|n| is_lod_model(n))?;
            let distance = index.draw_distance(i.model_hash).filter(|d| *d > 0.0)?;
            let transform = rage_formats::math::from_trs(i.position, i.rotation, [1.0; 3]);
            Some(StandIn { name, transform, child_distance, distance })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instance(x: f32, model: &str) -> Instance {
        Instance {
            position: [x, 0.0, 4.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            model_hash: rage_core::hash::joaat(model),
            flags: 0,
            lod: -1,
            extra: [0; 2],
        }
    }

    fn index() -> Arc<TextureIndex> {
        let mut index = TextureIndex::default();
        index.add_ide("objs\nLamp, lamp_txd, 100, 0\nlod_block, lamp_txd, 100, 0\nend\n");
        Arc::new(index)
    }

    fn field(all: Vec<Instance>) -> Field {
        Field::with(Path::new("/nowhere"), "TLAD/", Arc::new(all), index())
    }

    #[test]
    fn the_objects_near_the_camera_are_the_detailed_named_ones() {
        let mut f = field(vec![
            instance(10.0, "lamp"),
            instance(20.0, "lod_block"),
            instance(30.0, "nameless"),
            instance(900.0, "lamp"),
        ]);
        let near = f.objects_near([0.0, 0.0, 300.0], 100.0);
        assert_eq!(near.len(), 1, "only the horizontal distance counts");
        assert_eq!((near[0].0.as_str(), near[0].1[12]), ("Lamp", 10.0));
        assert!(f.objects_near([5000.0, 0.0, 0.0], 100.0).is_empty());
    }

    #[test]
    fn only_one_of_the_levels_can_be_shown() {
        let mut f = field(vec![instance(10.0, "lamp")]);
        f.stand_ins = Some(vec![StandIn {
            name: "lod_block".into(),
            transform: rage_formats::math::from_trs([50.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], [1.0; 3]),
            child_distance: 100.0,
            distance: 500.0,
        }]);
        let shown = |f: &mut Field| (f.objects_near([0.0; 3], 100.0).len(), f.objects_far([0.0; 3], 100.0).len());
        assert_eq!(shown(&mut f), (1, 0), "the stand-in has handed over");
        f.set_levels(Levels::StandIns);
        assert_eq!(shown(&mut f), (0, 1), "the stand-in in their place");
        f.set_levels(Levels::Detail);
        assert_eq!(shown(&mut f), (1, 0));
        assert!(f.objects_far([400.0, 0.0, 0.0], 100.0).is_empty(), "no stand-ins at all");
    }

    #[test]
    fn a_flight_starts_amid_the_detailed_objects() {
        let mut all: Vec<Instance> = (0..5).map(|k| instance(1000.0 + k as f32, "lod_block")).collect();
        all.extend([instance(10.0, "lamp"), instance(20.0, "lamp")]);
        let f = field(all);
        assert_eq!(f.start(), Some([200.0, 200.0, 4.0]));
        assert_eq!(f.objects(), 7);
        assert_eq!(field(Vec::new()).start(), None);
    }

    #[test]
    fn models_of_an_episode_are_looked_for_in_its_folder_first() {
        let f = field(Vec::new());
        assert_eq!(f.near, Path::new("/nowhere/TLAD"));
        assert!(f.load(&["Lamp".to_owned()]).is_empty(), "no model files");
    }
}
