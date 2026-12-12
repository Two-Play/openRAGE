//! Textures a single model takes through its archetype from anywhere in the
//! game (GTA V): the texture dictionary the `.ytyp` names, which may lie in
//! another archive or DLC pack, and the ones above it (`gtxd`). Map scenes
//! give their models these; the viewer and the asset explorer use them for
//! what a model still lacks after the dictionaries next to it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use rage_core::hash::joaat;
use rage_crypto::GtaVKeys;

use super::{Files, World, shared};
use crate::models::LoadedModel;

/// Adds to `model` (from file `vpath`) the textures it lacks from its
/// archetype's dictionary (first one in the same folder) and the ones above it. Only when the world was
/// read before (its cache, also an older one: archetypes keep their
/// dictionaries): it is not read for one model.
pub fn add_archetype_textures(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, vpath: &str, model: &mut LoadedModel) {
    if !model.lacks_textures() || !crate::detect::is_gta5_dir(game_dir) {
        return;
    }
    crate::models::add_folder_dictionary(game_dir, keys.clone(), vpath, model);
    if !model.lacks_textures() {
        return;
    }
    let Some(known) = known(game_dir) else { return };
    let Some(own) = archetype_dictionary(&known.world, model_name(vpath)) else { return };
    let read = |txd: &str| known.texture_file(txd).and_then(|p| shared::read(game_dir, keys.clone(), p));
    shared::add_textures(model, Some(own), &known.world.parents, &read);
}

/// The file name of a model without folder and extension.
fn model_name(vpath: &str) -> &str {
    let file = vpath.rsplit('/').next().unwrap_or(vpath);
    file.split_once('.').map_or(file, |(stem, _)| stem)
}

/// The texture dictionary of archetype `name`: the files name many
/// archetypes by hash only (`hash_949F49C7`).
pub(super) fn archetype_dictionary<'a>(world: &'a World, name: &str) -> Option<&'a str> {
    let lower = name.to_ascii_lowercase();
    let hash = joaat(&lower);
    [name.to_owned(), lower, format!("hash_{hash:08X}"), format!("hash_{hash:08x}")]
        .iter()
        .find_map(|n| world.archetypes.get(n))
        .and_then(|a| a.textures.as_deref())
}

/// What a game's archetypes and texture files are, read once.
struct Known {
    world: World,
    files: Files,
    /// Texture dictionary names by their hash: archetypes whose dictionary
    /// the files name by hash only (`hash_3e6225a8`).
    by_hash: HashMap<u32, String>,
}

impl Known {
    fn new(world: World, files: Files) -> Self {
        let by_hash = files.textures.keys().map(|n| (joaat(&n.to_ascii_lowercase()), n.clone())).collect();
        Self { world, files, by_hash }
    }

    /// The file of texture dictionary `txd` (a name or `hash_…`).
    fn texture_file(&self, txd: &str) -> Option<&String> {
        self.files.textures.get(txd).or_else(|| {
            let hash = u32::from_str_radix(txd.strip_prefix("hash_")?, 16).ok()?;
            self.files.textures.get(self.by_hash.get(&hash)?)
        })
    }
}

/// The archetypes and texture files of a game, read once.
fn known(game_dir: &Path) -> Option<Arc<Known>> {
    type Cache = Mutex<HashMap<PathBuf, Option<Arc<Known>>>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(found) = cache.lock().ok().and_then(|c| c.get(game_dir).cloned()) {
        return found;
    }
    let read = super::last_read(game_dir).zip(super::files(game_dir).ok()).map(|(w, f)| Arc::new(Known::new(w, f)));
    if let Ok(mut c) = cache.lock() {
        c.insert(game_dir.to_path_buf(), read.clone());
    }
    read
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::Archetype;

    fn archetype(txd: &str) -> Archetype {
        Archetype { textures: Some(txd.to_owned()), drawables: None, interior: Vec::new() }
    }

    #[test]
    fn archetypes_are_found_by_name_or_by_hash() {
        let mut world = World::default();
        world.archetypes.insert("prop_named".into(), archetype("named_txd"));
        let hash = joaat("sf_mp_apa_y1_l2a");
        world.archetypes.insert(format!("hash_{hash:08x}"), archetype("sf_mp_apa_yacht_light"));
        assert_eq!(archetype_dictionary(&world, "Prop_Named"), Some("named_txd"));
        assert_eq!(archetype_dictionary(&world, "sf_mp_apa_y1_l2a"), Some("sf_mp_apa_yacht_light"));
        assert_eq!(archetype_dictionary(&world, "unknown"), None);
        assert_eq!(model_name("a/b.rpf/sf_mp_apa_y1_l2a.ydr"), "sf_mp_apa_y1_l2a");
    }

    #[test]
    fn dictionaries_named_by_hash_are_found_by_name() {
        let mut files = Files::default();
        files.textures.insert("apa_mp_apa_yacht_light".into(), "x.rpf/apa_mp_apa_yacht_light.ytd".into());
        let known = Known::new(World::default(), files);
        let path = Some(&"x.rpf/apa_mp_apa_yacht_light.ytd".to_owned());
        assert_eq!(known.texture_file("apa_mp_apa_yacht_light"), path);
        let hash = joaat("apa_mp_apa_yacht_light");
        assert_eq!(known.texture_file(&format!("hash_{hash:08x}")), path);
        assert_eq!(known.texture_file("hash_zz"), None);
    }
}
