//! Textures a single model takes through its archetype from anywhere in the
//! game (GTA V): the texture dictionary the `.ytyp` names, which may lie in
//! another archive or DLC pack, and the ones above it (`gtxd`). Map scenes
//! give their models these; the viewer and the asset explorer use them for
//! what a model still lacks after the dictionaries next to it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use rage_core::game::Game;
use rage_crypto::GtaVKeys;

use super::{Files, World, shared};
use crate::models::LoadedModel;

/// Whether the folder holds a program of GTA V, whatever else it holds.
pub(super) fn holds_gta5(game_dir: &Path) -> bool {
    matches!(crate::detect::game_of(game_dir, &["gta5"]), Some(Game::Gta5(_)))
}

/// Adds to `model` (from file `vpath`) the textures it lacks from its
/// archetype's dictionary (first one in the same folder) and the ones above it. Only when the world was
/// read before (its cache, also an older one: archetypes keep their
/// dictionaries): it is not read for one model.
pub fn add_archetype_textures(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, vpath: &str, model: &mut LoadedModel) {
    if !model.lacks_textures() || !holds_gta5(game_dir) {
        return;
    }
    crate::models::add_folder_dictionary(game_dir, keys.clone(), vpath, model);
    crate::assets::tint::tint_props(model);
    if !model.lacks_textures() {
        return;
    }
    let Some(known) = known(game_dir) else { return };
    let Some(own) = archetype_dictionary(&known.world, model_name(vpath)) else { return };
    let read = |txd: &str| {
        let (name, path) = known.files.texture_file(txd)?;
        Some((name.to_owned(), shared::read(game_dir, keys.clone(), path)?))
    };
    shared::add_textures(model, Some(own), &known.world.parents, &read);
    // A palette may be among them.
    crate::assets::tint::tint_props(model);
}

/// The file name of a model without folder and extension.
fn model_name(vpath: &str) -> &str {
    let file = vpath.rsplit('/').next().unwrap_or(vpath);
    file.split_once('.').map_or(file, |(stem, _)| stem)
}

/// The texture dictionary of archetype `name`: the files name many
/// archetypes by hash only (`hash_949F49C7`).
pub(super) fn archetype_dictionary<'a>(world: &'a World, name: &str) -> Option<&'a str> {
    super::find_named(&world.archetypes, name).and_then(|(_, a)| a.textures.as_deref())
}

/// One texture dictionary of an archetype's [chain](texture_chain).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextureStep {
    /// The dictionary as the archetype or the dictionary below it names it.
    pub dictionary: String,
    /// The path of its `.ytd` in the game (updates and DLC win), if there is one.
    pub file: Option<String>,
}

/// The texture dictionaries archetype `name` takes its textures from: the one its `.ytyp` names, then
/// the one above it, and so on (at most [`shared::DEEPEST`]). `None` for an archetype that is not
/// known or names no dictionary.
pub fn texture_chain(world: &World, files: &Files, name: &str) -> Option<Vec<TextureStep>> {
    let mut next = Some(archetype_dictionary(world, name)?.to_owned());
    let mut chain: Vec<TextureStep> = Vec::new();
    while let Some(txd) = next.take().filter(|_| chain.len() < shared::DEEPEST) {
        let found = files.texture_file(&txd);
        // What the files call it, as the parents are listed by it.
        let called = found.map_or(txd.as_str(), |(n, _)| n).to_owned();
        if chain.iter().any(|s| s.dictionary.eq_ignore_ascii_case(&txd)) {
            break;
        }
        next = super::find_named(&world.parents, &called).map(|(_, parent)| parent.clone());
        chain.push(TextureStep { dictionary: txd, file: found.map(|(_, path)| path.to_owned()) });
    }
    Some(chain)
}

/// What a game's archetypes and texture files are, read once.
struct Known {
    world: World,
    files: Files,
}

impl Known {
    fn new(world: World, files: Files) -> Self {
        Self { world, files }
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
    use rage_core::hash::joaat;

    use super::*;
    use crate::world::Archetype;

    fn archetype(txd: &str) -> Archetype {
        Archetype { textures: Some(txd.to_owned()), drawables: None, shadow_proxy: false, interior: Vec::new() }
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
    fn the_chain_follows_the_dictionaries_above_and_stops_at_a_loop() {
        let mut world = World::default();
        world.archetypes.insert("prop".into(), archetype("a"));
        world.parents = HashMap::from([("a".to_owned(), "b".to_owned()), ("b".to_owned(), "a".to_owned())]);
        let mut files = Files::default();
        files.textures.insert("a".into(), "x.rpf/a.ytd".into());
        let chain = texture_chain(&world, &files, "PROP").unwrap();
        let steps: Vec<(&str, Option<&str>)> =
            chain.iter().map(|s| (s.dictionary.as_str(), s.file.as_deref())).collect();
        assert_eq!(steps, [("a", Some("x.rpf/a.ytd")), ("b", None)]);
        assert_eq!(texture_chain(&world, &files, "unknown"), None);
    }

    #[test]
    fn dictionaries_named_by_hash_are_found_by_name() {
        let mut files = Files::default();
        files.textures.insert("apa_mp_apa_yacht_light".into(), "x.rpf/apa_mp_apa_yacht_light.ytd".into());
        let found = Some(("apa_mp_apa_yacht_light", "x.rpf/apa_mp_apa_yacht_light.ytd"));
        assert_eq!(files.texture_file("apa_mp_apa_yacht_light"), found);
        assert_eq!(files.texture_file("APA_MP_APA_Yacht_Light"), found);
        let hash = joaat("apa_mp_apa_yacht_light");
        assert_eq!(files.texture_file(&format!("hash_{hash:08x}")), found);
        assert_eq!(files.texture_file(&format!("HASH_{hash:08X}")), found);
        assert_eq!(files.texture_file("hash_zz"), None);
    }

    #[test]
    fn dictionaries_known_by_their_hash_only_are_found_in_either_case() {
        // RDR2: the files of unknown names are listed by their hash, archetypes name them so too.
        let mut files = Files::default();
        files.textures.insert("hash_3e6225a8".into(), "x.rpf/hash/3e6225a8.ytd".into());
        assert_eq!(files.texture_file("hash_3E6225A8"), Some(("hash_3e6225a8", "x.rpf/hash/3e6225a8.ytd")));
    }
}
