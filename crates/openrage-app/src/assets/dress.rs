//! A vehicle's model as the game shows it: the real model (not a patch's
//! empty placeholder), the textures it inherits (`txdRelationships`) and
//! its first livery.

use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
use rage_crypto::GtaVKeys;
use rage_formats::drawable::{Drawable, param};
use rage_formats::ytd::TextureDictionary;
use rage_rpf::vfs::Node;

use super::vehicles::Vehicle;
use crate::models::{self, LoadedModel};

/// Models with fewer triangles are placeholders (4 vertices, one quad).
const PLACEHOLDER: usize = 16;

/// Loads `v`'s model with its inherited textures and first livery.
pub fn load(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, v: &Vehicle) -> Result<LoadedModel> {
    let mut model = real_model(game_dir, keys.clone(), v)?;
    for path in &v.dictionaries {
        if let Some(dict) = dictionary(game_dir, keys.clone(), path) {
            let name = path.rsplit('/').next().unwrap_or(path).to_owned();
            model.add_textures(name, dict);
        }
    }
    put_livery(game_dir, keys, v, &mut model);
    Ok(model)
}

/// The newest of `v`'s models that is not a placeholder.
fn real_model(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, v: &Vehicle) -> Result<LoadedModel> {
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

fn dictionary(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, path: &str) -> Option<TextureDictionary> {
    let (Node::ArchiveFile(rpf, id), _) = rage_mods::resolve(game_dir, path, keys).ok()? else { return None };
    rage_formats::ytd::parse(&rpf.read_resource(id).ok()?).ok()
}

/// Whether a texture name stands for "no livery".
fn is_blank(name: &str) -> bool {
    name.eq_ignore_ascii_case("blank")
}

/// The livery layers of the model's shaders that show nothing: `blank`, or
/// a picture the model's dictionaries do not hold.
fn empty_liveries(model: &LoadedModel) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (_, d) in &model.drawables {
        for name in d.shaders.iter().filter_map(|s| s.overlay_texture()) {
            if (is_blank(name) || model.texture(d, name).is_none()) && !out.iter().any(|o| o == name) {
                out.push(name.to_owned());
            }
        }
    }
    out
}

/// The livery picture a livery mod part names: the second colour layer of its shader.
fn livery_texture(part: &Drawable) -> Option<String> {
    part.shaders.iter().filter_map(|s| s.overlay_texture()).find(|t| !is_blank(t)).map(str::to_owned)
}

/// Puts the first livery mod part's picture (`…_livery1`) on the paint
/// shaders that have an empty livery layer, and the part's own textures
/// beside the model's.
fn put_livery(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, v: &Vehicle, model: &mut LoadedModel) {
    let empty = empty_liveries(model);
    if empty.is_empty() {
        return;
    }
    let parts = crate::vehicle_mods::mod_parts(game_dir, keys.clone(), &v.name);
    let Some(part) = parts.iter().find(|p| p.name.to_ascii_lowercase().ends_with("livery1")) else { return };
    let Ok(livery) = models::load(game_dir, keys, &part.vpath) else { return };
    let Some(texture) = livery.drawables.iter().find_map(|(_, d)| livery_texture(d)) else { return };
    let own: Vec<TextureDictionary> = livery.drawables.into_iter().filter_map(|(_, d)| d.textures).collect();
    set_livery(model, &empty, &texture);
    for dict in own {
        model.add_textures(format!("{}.ytd", part.name), dict);
    }
}

/// Binds `texture` to the livery layers that name one of `empty`.
pub fn set_livery(model: &mut LoadedModel, empty: &[String], texture: &str) {
    let is_empty = |n: &str| empty.iter().any(|e| e == n);
    for s in model.drawables.iter_mut().flat_map(|(_, d)| &mut d.shaders) {
        let mut changed = false;
        for (h, name) in &mut s.samplers {
            if (*h == param::DIFFUSE_TEX2 || *h == param::DIFFUSE_SAMPLER2) && is_empty(name) {
                *name = texture.to_owned();
                changed = true;
            }
        }
        if changed {
            s.textures.iter_mut().filter(|n| is_empty(n)).for_each(|n| *n = texture.to_owned());
        }
    }
}
