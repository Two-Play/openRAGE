//! The collision of a model, to show it with the model: the `.ybn` next to it, or the one inside the file.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Result, bail};
use rage_crypto::GtaVKeys;
use rage_rpf::vfs::Node;

use super::LoadedModel;

/// Loads the model at `vpath` with its detail level `level` (0 the most detailed, 3 the least), and the level it
/// really has (the next one that exists if the asked one is missing): GTA V drawables
/// and fragments, GTA IV, RDR2 and GTA VI models (a level a model lacks gives way to the next one); other
/// models come as they are.
pub fn load_lod(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, vpath: &str, level: u64) -> Result<(LoadedModel, u64)> {
    let (model, used) = rage_formats::drawable::with_first_lod(level, || super::load(game_dir, keys, vpath));
    Ok((model?, used))
}

/// The collision of the model at `vpath` (GTA V: a `.ybn` of the same name beside it, else the collision inside
/// the `.ydr` or `.yft`; other games: the `.ybn`/`.wbn` beside it).
pub fn load_collision(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, vpath: &str) -> Result<LoadedModel> {
    let (stem, ext) = vpath.rsplit_once('.').unwrap_or((vpath, ""));
    for beside in ["ybn", "wbn"] {
        if let Ok(model) = super::load(game_dir, keys.clone(), &format!("{stem}.{beside}")) {
            return Ok(model);
        }
    }
    let (node, _) = rage_mods::resolve(game_dir, vpath, keys)?;
    let Node::ArchiveFile(rpf, id) = node else { bail!("this model has no collision to show") };
    let res = rpf.read_resource(id)?;
    let Some((collision, _)) = rage_formats::ybn::parse_embedded(&res, ext.eq_ignore_ascii_case("ydr")) else {
        bail!("this model has no collision");
    };
    Ok(LoadedModel::from_drawables(vec![("collision".to_owned(), collision)]))
}
