//! What the meshes of a Red Dead Redemption 2 drawable move with: the bones of a skinned geometry's blend
//! indices, or the one bone a fixed model stands on.

use rage_resource::{Resource, ResourceError};

use super::{
    Appender, FORMAT_RGBA8_UINT, NewMesh, Place, SLOT_INDICES, SYS, TemplateGeometry, bad, drawable_address,
    read_slots, template_geometries,
};
use crate::drawable::{Gen, read_drawable_gen};
use crate::math;

/// How the template binds the meshes of a model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Binding {
    /// On this bone, in its space (bone 0: model space).
    Fixed(u16),
    /// To the model's bone tags, and the geometry's own table (its address, 0: none).
    Skinned(Vec<u16>, u64),
}

pub(super) fn binding_of(template: &Resource, g: &TemplateGeometry) -> Result<Binding, ResourceError> {
    let binding = template.u32(g.model + 0x30)?;
    if binding >> 8 & 0xFF == 0 {
        return Ok(Binding::Fixed((binding >> 24) as u16));
    }
    Ok(Binding::Skinned(model_tags(template, g.model, binding)?, template.u64(g.geometry + 0x18)?))
}

/// The bone tags the blend indices of a skinned model stand for, if it has a list.
fn model_tags(template: &Resource, model: u64, binding: u32) -> Result<Vec<u16>, ResourceError> {
    let table = template.u64(model + 0x28)?;
    if !(SYS..0x7000_0000).contains(&table) {
        return Ok(Vec::new());
    }
    (0..u64::from(binding & 0xFF)).map(|k| template.u16(table + k * 2)).collect()
}

/// How `mesh`, made from `source`, is bound, and the template's model to copy for it. A geometry's own
/// table goes with the geometry, so it makes no other model.
pub(super) fn model_for(
    template: &Resource,
    geometries: &[TemplateGeometry],
    source: &TemplateGeometry,
    mesh: &NewMesh,
) -> Result<(Binding, u64), ResourceError> {
    let own = match binding_of(template, source)? {
        Binding::Skinned(tags, _) => Binding::Skinned(tags, 0),
        fixed => fixed,
    };
    let Some(bone) = mesh.model.filter(|m| !m.skinned).map(|m| u16::from(m.bone)) else {
        return Ok((own, source.model));
    };
    for g in geometries {
        if binding_of(template, g)? == Binding::Fixed(bone) {
            return Ok((Binding::Fixed(bone), g.model));
        }
    }
    Err(bad(format!("a mesh is on bone {bone}, where the template has no model")))
}

/// The bones the fixed models at `place` stand on, over all detail levels; empty when that is bone 0 for
/// all or the drawable has skinned models.
pub fn fixed_bones_rdr2_at(template: &Resource, place: Place) -> Result<Vec<u16>, ResourceError> {
    let mut out = Vec::new();
    for g in template_geometries(template, drawable_address(template, place)?)? {
        match binding_of(template, &g)? {
            Binding::Skinned(..) => return Ok(Vec::new()),
            Binding::Fixed(bone) if !out.contains(&bone) => out.push(bone),
            Binding::Fixed(_) => {}
        }
    }
    Ok(if out.iter().all(|&b| b == 0) { Vec::new() } else { out })
}

/// What the blend indices of meshes with a shader stand for ([`NewMesh::blend`] has the indices).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoneSlots {
    /// The bone of each index: its tag, or its number in the skeleton.
    pub bones: Vec<u16>,
    pub by_tag: bool,
}

/// The bones meshes with `shader` at `place` can be bound to; `None` if they are not skinned.
pub fn bone_slots_rdr2_at(template: &Resource, place: Place, shader: u16) -> Result<Option<BoneSlots>, ResourceError> {
    let geometries = template_geometries(template, drawable_address(template, place)?)?;
    let Some(g) = geometries.iter().find(|g| g.shader == shader) else { return Ok(None) };
    let slots = read_slots(template, template.u64(g.geometry + 0x08)?)?;
    let indices = slots.iter().find(|s| s.slot == SLOT_INDICES && s.format == FORMAT_RGBA8_UINT);
    let (Binding::Skinned(tags, table), Some(indices)) = (binding_of(template, g)?, indices) else { return Ok(None) };
    if (SYS..0x7000_0000).contains(&table) {
        // The table says nothing about its length: as many as the geometry uses.
        let used = u64::from(indices.stream.iter().copied().max().unwrap_or(0)) + 1;
        let bones = (0..used).map(|i| template.u16(table + i * 2)).collect::<Result<_, _>>()?;
        return Ok(Some(BoneSlots { bones, by_tag: false }));
    }
    if tags.is_empty() {
        return Ok(Some(BoneSlots { bones: (0..256).collect(), by_tag: false }));
    }
    Ok(Some(BoneSlots { bones: tags, by_tag: true }))
}

/// The most bones a model's list can name: its count and the vertices' indices are bytes.
const MAX_MODEL_BONES_RDR2: usize = 255;

/// The template with `tags` added to the bone lists of the skinned models at `place`, so that new meshes can be
/// bound to them. Models that number the skeleton's bones, or whose geometries have a table of their own, stay as
/// they are.
pub fn with_bones_rdr2_at(template: &Resource, place: Place, tags: &[u16]) -> Result<Resource, ResourceError> {
    let mut models: Vec<u64> =
        template_geometries(template, drawable_address(template, place)?)?.iter().map(|g| g.model).collect();
    models.sort_unstable();
    models.dedup();
    let mut out = Appender { system: template.system.clone() };
    for model in models {
        let binding = template.u32(model + 0x30)?;
        let mut list = if binding >> 8 & 0xFF == 0 { Vec::new() } else { model_tags(template, model, binding)? };
        if list.is_empty() {
            continue;
        }
        let known = list.len();
        for tag in tags {
            if !list.contains(tag) {
                list.push(*tag);
            }
        }
        if list.len() == known {
            continue;
        }
        if list.len() > MAX_MODEL_BONES_RDR2 {
            return Err(bad(format!("a model can be bound to {MAX_MODEL_BONES_RDR2} bones, not to {}", list.len())));
        }
        let mut data: Vec<u8> = list.iter().flat_map(|t| t.to_le_bytes()).collect();
        data.resize(data.len().next_multiple_of(16), 0);
        let table = out.add(&data);
        let at = (model - SYS) as usize;
        let fields = out.system.get_mut(at..at + 0x34).ok_or_else(|| bad("a model does not fit the system memory"))?;
        fields[0x28..0x30].copy_from_slice(&table.to_le_bytes());
        fields[0x30] = list.len() as u8;
    }
    Ok(Resource { version: template.version, system: out.system, graphics: template.graphics.clone() })
}

/// The vertices of a level in model space: those on a bone are in the space of that bone.
pub(super) fn points_in_model_space(
    template: &Resource,
    drawable: u64,
    geometries: &[TemplateGeometry],
    meshes: &[NewMesh],
) -> Result<Vec<[f32; 3]>, ResourceError> {
    let mut out = Vec::new();
    let mut world = None;
    for mesh in meshes {
        let source = super::source_for(template, geometries, mesh)?;
        let bone = match model_for(template, geometries, source, mesh)?.0 {
            Binding::Fixed(bone) if bone != 0 => bone,
            _ => {
                out.extend_from_slice(&mesh.positions);
                continue;
            }
        };
        if world.is_none() {
            let skeleton = read_drawable_gen(template, drawable, Gen::Rdr2)?.skeleton;
            world = Some(skeleton.map(|s| s.world_transforms()).unwrap_or_default());
        }
        let place = world.as_ref().and_then(|w| w.get(usize::from(bone))).copied().unwrap_or(math::IDENTITY);
        out.extend(mesh.positions.iter().map(|p| math::transform_point(&place, *p)));
    }
    Ok(out)
}
