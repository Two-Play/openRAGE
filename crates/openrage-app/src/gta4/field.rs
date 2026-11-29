//! GTA IV's map around a flying camera: the detailed objects an episode's
//! placement files put near it.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rage_formats::math::{IDENTITY, Mat4};
use rage_formats::wpl::Instance;

use super::{TextureIndex, episode_placements, is_lod_model, load_placed, named_near, texture_index};
use crate::models::LoadedModel;
use crate::world::{CELL, NearField, densest};

/// An episode's map (`""` the base game, `TLAD/`, `TBoGT/`).
pub struct Field {
    game: PathBuf,
    /// Where its models are looked for first.
    near: PathBuf,
    all: Arc<Vec<Instance>>,
    index: Arc<TextureIndex>,
}

impl Field {
    /// Reads every placement of the episode (once per game and episode).
    pub fn new(game: &Path, episode: &str) -> Self {
        Self::with(game, episode, episode_placements(game, episode), texture_index(game))
    }

    fn with(game: &Path, episode: &str, all: Arc<Vec<Instance>>, index: Arc<TextureIndex>) -> Self {
        Self { game: game.to_owned(), near: game.join(episode.trim_end_matches('/')), all, index }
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
        named_near(&self.index, &self.all, &[centre], radius, &[])
    }

    fn load(&self, names: &[String]) -> Vec<(String, LoadedModel)> {
        let named: Vec<(String, Mat4)> = names.iter().map(|n| (n.clone(), IDENTITY)).collect();
        load_placed(&self.game, &named, &self.near, &|_, _| {})
            .map(|scene| scene.models.into_iter().map(|(name, model, _)| (name, model)).collect())
            .unwrap_or_default()
    }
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
