//! The places of a template as [`super::targets`] lists them.

use anyhow::Result;
use rage_formats::drawable::{Shader, Skeleton};
use rage_formats::ydr_write::{self as w, Place};
use rage_resource::Resource;

use super::{Bones, Target, Weights, skin};

/// The target at `place` of `template`, with its bones (vehicles) or the
/// original's weights (other skinned models).
pub(super) fn target(template: &Resource, place: Place, names: Vec<String>) -> Result<Target> {
    let t = Target::new(place, names, w::usable_shaders_at(template, place)?)
        .with_shader_info(w::shader_infos_at(template, place)?)
        .with_shaders(&shaders_at(template, place)?);
    if !w::is_skinned_at(template, place)? {
        return on_pieces(bending(t, template, place)?, template, place);
    }
    skinned(t, template, place)
}

/// The shaders meshes at `place` use: a fragment child's are the body's.
fn shaders_at(template: &Resource, place: Place) -> Result<Vec<Shader>> {
    let owner = if matches!(place, Place::Child(_)) { Place::Main } else { place };
    Ok(w::read_at(template, owner)?.shaders)
}

/// Tells the shaders whose meshes bend with bones among fixed ones, and how the original's do.
fn bending(mut t: Target, template: &Resource, place: Place) -> Result<Target> {
    let shaders = w::skinned_among_fixed_at(template, place)?;
    if shaders.is_empty() {
        return Ok(t);
    }
    let original = w::read_at(template, place)?;
    t.bending = Some(skin::Bending { shaders, nearest: Weights::from_meshes(&original.meshes) });
    t.rig = Some(skin::Rig {
        skeleton: original.skeleton.unwrap_or_default(),
        nearest: None,
        slots: None,
        cloth: Vec::new(),
    });
    Ok(t)
}

/// A place whose fixed models stand on bones: every part goes to the bone it is named after.
fn on_pieces(mut t: Target, template: &Resource, place: Place) -> Result<Target> {
    let bones = w::fixed_bones_at(template, place)?;
    let skeleton = if bones.is_empty() { None } else { w::read_at(template, place)?.skeleton };
    let Some(skeleton) = skeleton else { return Ok(t) };
    t.stand_on(&bones, skeleton);
    Ok(t)
}

impl Target {
    /// The place's models stand on `bones` of `skeleton`.
    pub(super) fn stand_on(&mut self, bones: &[u16], skeleton: Skeleton) {
        let name = |b: u16| skeleton.bones.get(usize::from(b)).map_or_else(String::new, |b| b.name.clone());
        let named: Vec<(u16, String)> = bones.iter().map(|&b| (b, name(b))).collect();
        self.bones = Some(Bones::of_pieces(&named));
        self.pieces = skin::pieces(bones, &skeleton);
        self.rig = Some(skin::Rig { skeleton, nearest: None, slots: None, cloth: Vec::new() });
    }
}

fn skinned(mut t: Target, template: &Resource, place: Place) -> Result<Target> {
    let original = w::read_at(template, place)?;
    t.rig = Some(skin::Rig {
        skeleton: original.skeleton.clone().unwrap_or_default(),
        nearest: Weights::from_meshes(&original.meshes),
        slots: None,
        cloth: Vec::new(),
    });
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
        match target(template, Place::Child(i), vec![child.bone.clone()]) {
            Ok(t) if !t.shaders.is_empty() => targets.push(t.in_bone_space(&child.transform)),
            // Its meshes must not end up in the body either.
            _ => targets[0].not_here.push(child.bone),
        }
    }
    if rage_formats::drawable::parse_fragment(template).is_ok_and(|f| !f.cloths.is_empty()) {
        targets[0].not_here.push(CLOTH.to_owned());
    }
}

/// What the viewer and the exports call a fragment's cloth, which has data of its own for every vertex.
pub(super) const CLOTH: &str = "cloth";
