//! The game's global detail textures (GTA V): fine surface patterns such as
//! `env_smooth_concrete2` that shaders with a detail map (weapons, many map
//! props) bind by name without keeping a copy next to the model.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use rage_crypto::GtaVKeys;
use rage_formats::drawable::Drawable;
use rage_formats::ytd::TextureDictionary;
use rage_rpf::vfs::Node;

/// Where the game keeps them.
pub(super) const MAP_DETAIL: &str = "x64a.rpf/textures/mapdetail.ytd";

/// The name the textures taken from it are shown under.
pub(super) const NAME: &str = "mapdetail.ytd";

/// Adds the detail textures the drawables name and no dictionary loaded so
/// far holds: only those, not the whole dictionary.
pub(super) fn add(
    game_dir: &Path,
    keys: Option<Arc<GtaVKeys>>,
    drawables: &[(String, Drawable)],
    external: &mut Vec<(String, TextureDictionary)>,
) {
    let missing = super::missing_textures(drawables, external);
    if missing.is_empty() {
        return;
    }
    if let Some(dict) = map_detail(game_dir, keys).and_then(|d| pick(&d, &missing)) {
        external.push((NAME.to_owned(), dict));
    }
}

/// The textures of `dict` named in `wanted` (any case), as a dictionary of
/// their own; none if it holds none of them.
pub(super) fn pick(dict: &TextureDictionary, wanted: &[String]) -> Option<TextureDictionary> {
    let keep: Vec<bool> =
        dict.textures.iter().map(|t| wanted.iter().any(|w| w.eq_ignore_ascii_case(&t.name))).collect();
    if !keep.contains(&true) {
        return None;
    }
    let mut out = dict.clone();
    let mut k = keep.iter();
    out.textures.retain(|_| *k.next().unwrap_or(&false));
    if out.stored.len() == keep.len() {
        let mut k = keep.iter();
        out.stored.retain(|_| *k.next().unwrap_or(&false));
    } else {
        out.stored.clear();
    }
    Some(out)
}

/// The game's detail dictionary, read once per game.
fn map_detail(game_dir: &Path, keys: Option<Arc<GtaVKeys>>) -> Option<Arc<TextureDictionary>> {
    type Cache = Mutex<HashMap<PathBuf, Option<Arc<TextureDictionary>>>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(found) = cache.lock().ok().and_then(|c| c.get(game_dir).cloned()) {
        return found;
    }
    let dict = (|| {
        let (Node::ArchiveFile(rpf, id), _) = rage_mods::resolve(game_dir, MAP_DETAIL, keys).ok()? else {
            return None;
        };
        rage_formats::ytd::parse(&rpf.read_resource(id).ok()?).ok().map(Arc::new)
    })();
    if let Ok(mut c) = cache.lock() {
        c.insert(game_dir.to_path_buf(), dict.clone());
    }
    dict
}
