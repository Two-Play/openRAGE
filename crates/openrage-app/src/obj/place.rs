//! The places of a template as [`super::targets`] lists them.

use anyhow::Result;
use rage_formats::drawable::Skeleton;
use rage_formats::ydr_write::{self as w, Place};
use rage_resource::Resource;

use super::{Bones, Target, Weights};

/// The target at `place` of `template`, with its bones (vehicles) or the
/// original's weights (other skinned models).
pub(super) fn target(template: &Resource, place: Place, names: Vec<String>) -> Result<Target> {
    let t = Target::new(place, names, w::usable_shaders_at(template, place)?)
        .with_shader_info(w::shader_infos_at(template, place)?);
    if !w::is_skinned_at(template, place)? {
        return Ok(t);
    }
    skinned(t, template, place)
}

fn skinned(mut t: Target, template: &Resource, place: Place) -> Result<Target> {
    let original = w::read_at(template, place)?;
    let bones: Option<Vec<String>> = original.skeleton.as_ref().map(bone_names);
    match bones {
        Some(names) if Bones::is_vehicle(&names) => {
            t = t.with_bones(Bones::new(names).with_own_models(w::bones_with_own_models(template)))
        }
        _ => {
            if let Some(weights) = Weights::from_meshes(&original.meshes) {
                t = t.with_weights(weights);
            }
        }
    }
    Ok(t)
}

fn bone_names(skeleton: &Skeleton) -> Vec<String> {
    skeleton.bones.iter().map(|b| b.name.clone()).collect()
}

/// Adds the models of fragment children (wheels) as targets in their bone's space.
pub(super) fn add_children(template: &Resource, targets: &mut Vec<Target>) {
    for (i, child) in w::child_models(template).into_iter().enumerate() {
        // Children this writer cannot fill (no usable geometry) keep their models.
        let Ok(t) = target(template, Place::Child(i), vec![child.bone.clone()]) else { continue };
        if t.shaders.is_empty() {
            continue;
        }
        targets.push(t.in_bone_space(&child.transform));
    }
}
