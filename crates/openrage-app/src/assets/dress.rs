//! An asset's real model: not a patch's empty placeholder. The model loader
//! adds the textures it inherits and, for vehicles, its first livery; a
//! model of a patch takes the textures of its older versions it lacks.

use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
use rage_crypto::GtaVKeys;
use rage_formats::ytd::TextureDictionary;
use rage_rpf::vfs::Node;

use super::{Asset, Category};
use crate::models::{self, LoadedModel};

/// Models with fewer triangles are placeholders (4 vertices, one quad).
const PLACEHOLDER: usize = 16;

/// Loads the newest of the asset's models that is not a placeholder. Small
/// props may be that small by design: for them the newest model will do.
pub fn load(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, asset: &Asset) -> Result<LoadedModel> {
    let mut first = None;
    for (i, path) in asset.models().enumerate() {
        let mut model = models::load(game_dir, keys.clone(), path)?;
        if asset.category == Category::Peds && model.is_streamed_ped() {
            for older in asset.models().skip(i + 1) {
                if let Ok(older) = models::load(game_dir, keys.clone(), older) {
                    model.add_older_components(older);
                }
            }
        }
        model.add_dictionaries(older_textures(game_dir, keys.clone(), asset));
        if asset.category != Category::Vehicles {
            crate::world::add_archetype_textures(game_dir, keys.clone(), path, &mut model);
            super::tint::tint_props(&mut model);
        }
        if asset.category == Category::Weapons {
            super::tint::bake_palettes(&mut model);
        }
        if !is_placeholder(&model) {
            return Ok(model);
        }
        first.get_or_insert(model);
    }
    match first {
        Some(model) if asset.category != Category::Vehicles => Ok(model),
        // Only placeholders (vehicles of GTA V Enhanced alone): no picture.
        _ => anyhow::bail!("no model, only placeholders"),
    }
}

/// Whether a model shows next to nothing.
pub fn is_placeholder(model: &LoadedModel) -> bool {
    model.triangle_count(&model.default_look().parts) < PLACEHOLDER
}

/// The texture dictionaries named like the asset's model files (`w_pi_pistol.ytd`
/// next to each `w_pi_pistol.ydr`): patches often bring the model alone.
fn older_textures(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, asset: &Asset) -> Vec<(String, TextureDictionary)> {
    asset
        .models()
        .filter_map(|path| {
            let ytd = format!("{}.ytd", path.rsplit_once('.')?.0);
            let Ok((Node::ArchiveFile(rpf, id), _)) = rage_mods::resolve(game_dir, &ytd, keys.clone()) else {
                return None;
            };
            let dict = rage_formats::ytd::parse(&rpf.read_resource(id).ok()?).ok()?;
            Some((ytd.rsplit('/').next().unwrap_or(&ytd).to_owned(), dict))
        })
        .collect()
}
