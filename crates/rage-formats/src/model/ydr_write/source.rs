//! The geometries of a template that new meshes are copied from: one per
//! shader, with its vertex layout and, when skinned, its bone table.

use rage_resource::{Resource, ResourceError};

use super::bad;

/// A geometry of the template to copy for one shader.
pub(super) struct TemplateGeometry {
    pub(super) geometry: u64,
    pub(super) vertex_buffer: u64,
    pub(super) index_buffer: u64,
    pub(super) model: u64,
    pub(super) stride: usize,
    pub(super) layout: Layout,
    /// Skinned: the geometry's bone table (skeleton indices); the vertices'
    /// blend indices point into it.
    pub(super) bones: Option<Vec<u16>>,
}

/// The slots of a vertex declaration that hold something.
#[derive(Debug, Clone)]
pub(super) struct Layout {
    /// (slot, byte offset, DXGI format)
    pub(super) slots: Vec<(usize, usize, u8)>,
}

pub(super) fn format_size(format: u8) -> Option<usize> {
    Some(match format {
        2 => 16,                // R32G32B32A32_FLOAT
        6 => 12,                // R32G32B32_FLOAT
        10 => 8,                // R16G16B16A16_FLOAT
        16 => 8,                // R32G32_FLOAT
        24 | 28 | 30 | 34 => 4, // R10G10B10A2_UNORM, R8G8B8A8_UNORM, R8G8B8A8_UINT, R16G16_FLOAT
        _ => return None,
    })
}

pub(super) fn read_layout(res: &Resource, decl: u64, stride: usize) -> Result<Layout, ResourceError> {
    let offsets = res.bytes(decl, 52 * 4)?;
    let formats = res.bytes(decl + 52 * 4 + 52, 52)?;
    let mut slots = Vec::new();
    for slot in 0..52 {
        let f = formats[slot];
        if f == 0 {
            continue;
        }
        let off = u32::from_le_bytes(offsets[slot * 4..slot * 4 + 4].try_into().unwrap()) as usize;
        let size =
            format_size(f).ok_or_else(|| bad(format!("vertex slot {slot} has format {f}, which cannot be written")))?;
        if off + size > stride {
            return Err(bad(format!("vertex slot {slot} lies outside the vertex")));
        }
        slots.push((slot, off, f));
    }
    if !slots.iter().any(|&(s, _, f)| s == 0 && f == 6) {
        return Err(bad("the template's vertices have no float3 positions"));
    }
    Ok(Layout { slots })
}

/// A model of the template: whether it is skinned, where its geometries and their shaders are, their number.
struct ModelHeader {
    skinned: bool,
    geoms: u64,
    mapping: u64,
    count: u64,
}

fn read_model_header(res: &Resource, model: u64) -> Result<ModelHeader, ResourceError> {
    let skinned = (res.u32(model + 0x28)? >> 8) & 0xFF != 0;
    let geoms = res.u64(model + 0x08)?;
    let mapping = res.u64(model + 0x20)?;
    Ok(ModelHeader { skinned, geoms, mapping, count: res.u16(model + 0x10)? as u64 })
}

/// A geometry's vertex layout and, if skinned, its bone table.
type LayoutAndBones = (Layout, Option<Vec<u16>>);

/// The bone table and blend slots of a skinned geometry this writer can fill; `None` for the others.
fn skinned_layout(
    res: &Resource,
    geometry: u64,
    table: u64,
    decl: u64,
    stride: usize,
) -> Result<Option<LayoutAndBones>, ResourceError> {
    // Skinned geometries this writer cannot fill are skipped.
    let Ok(layout) = read_layout(res, decl, stride) else { return Ok(None) };
    let blend = |slot, format| layout.slots.iter().any(|&(s, _, f)| s == slot && f == format);
    let count = res.u16(geometry + 0x72)? as u64;
    if table == 0 || count == 0 || count > 256 || !blend(16, 28) || !blend(20, 30) {
        return Ok(None);
    }
    let bones = (0..count).map(|i| res.u16(table + i * 2)).collect::<Result<Vec<_>, _>>()?;
    Ok(Some((layout, Some(bones))))
}

/// The layout of an unskinned geometry (one without a bone table).
fn fixed_layout(res: &Resource, table: u64, decl: u64, stride: usize) -> Result<Option<LayoutAndBones>, ResourceError> {
    if table != 0 {
        return Ok(None);
    }
    Ok(Some((read_layout(res, decl, stride)?, None)))
}

/// The geometry of `model` to copy for its shader, if it can be copied.
fn read_template_geometry(
    res: &Resource,
    model: u64,
    skinned: bool,
    geometry: u64,
) -> Result<Option<TemplateGeometry>, ResourceError> {
    let table = res.u64(geometry + 0x68)?;
    let vertex_buffer = res.u64(geometry + 0x18)?;
    let index_buffer = res.u64(geometry + 0x38)?;
    let stride = res.u32(vertex_buffer + 0x0C)? as usize;
    let decl = res.u64(vertex_buffer + 0x38)?;
    let found = if skinned {
        skinned_layout(res, geometry, table, decl, stride)?
    } else {
        fixed_layout(res, table, decl, stride)?
    };
    let Some((layout, bones)) = found else { return Ok(None) };
    Ok(Some(TemplateGeometry { geometry, vertex_buffer, index_buffer, model, stride, layout, bones }))
}

/// Adds the geometries of `model` whose shader has none yet to `fixed` or `skinned`.
fn collect_model_geometries(
    res: &Resource,
    model: u64,
    fixed: &mut Vec<(u16, TemplateGeometry)>,
    skinned: &mut Vec<(u16, TemplateGeometry)>,
) -> Result<(), ResourceError> {
    let header = read_model_header(res, model)?;
    for g in 0..header.count {
        let geometry = res.u64(header.geoms + g * 8)?;
        let shader = if header.mapping != 0 { res.u16(header.mapping + g * 2)? } else { 0 };
        let out = if header.skinned { &mut *skinned } else { &mut *fixed };
        if out.iter().any(|(s, _)| *s == shader) {
            continue;
        }
        if let Some(found) = read_template_geometry(res, model, header.skinned, geometry)? {
            out.push((shader, found));
        }
    }
    Ok(())
}

/// Adds the geometries of the models of the level of detail list at `list` to `fixed` or `skinned`.
fn collect_lod_geometries(
    res: &Resource,
    list: u64,
    fixed: &mut Vec<(u16, TemplateGeometry)>,
    skinned: &mut Vec<(u16, TemplateGeometry)>,
) -> Result<(), ResourceError> {
    let models = res.u64(list)?;
    for m in 0..res.u16(list + 8)? as u64 {
        let model = res.u64(models + m * 8)?;
        if model != 0 {
            collect_model_geometries(res, model, fixed, skinned)?;
        }
    }
    Ok(())
}

/// The template's geometries, one per shader index (the first found).
/// Fixed (unskinned) geometries when the template has any; otherwise the
/// skinned ones (vehicles: the whole body is one skinned model, every vertex
/// moving with one bone).
pub(super) fn template_geometries(res: &Resource, root: u64) -> Result<Vec<(u16, TemplateGeometry)>, ResourceError> {
    let mut fixed: Vec<(u16, TemplateGeometry)> = Vec::new();
    let mut skinned: Vec<(u16, TemplateGeometry)> = Vec::new();
    for lod in 0..4 {
        let list = res.u64(root + 0x50 + lod * 8)?;
        if list != 0 {
            collect_lod_geometries(res, list, &mut fixed, &mut skinned)?;
        }
    }
    Ok(if fixed.is_empty() { skinned } else { fixed })
}
