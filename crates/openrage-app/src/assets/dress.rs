//! A vehicle's real model: not a patch's empty placeholder. The model loader
//! adds the textures it inherits and its first livery.

use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
use rage_crypto::GtaVKeys;

use super::vehicles::Vehicle;
use crate::models::{self, LoadedModel};

/// Models with fewer triangles are placeholders (4 vertices, one quad).
const PLACEHOLDER: usize = 16;

/// Loads the newest of `v`'s models that is not a placeholder.
pub fn load(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, v: &Vehicle) -> Result<LoadedModel> {
    for path in v.model_path.iter().chain(&v.older_models) {
        let model = models::load(game_dir, keys.clone(), path)?;
        if !is_placeholder(&model) {
            return Ok(model);
        }
    }
    // Only placeholders (vehicles of GTA V Enhanced alone): no picture.
    anyhow::bail!("no model, only placeholders")
}

/// Whether a model shows next to nothing.
pub fn is_placeholder(model: &LoadedModel) -> bool {
    model.triangle_count(&model.default_look().parts) < PLACEHOLDER
}
