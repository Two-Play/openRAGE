//! A Red Dead Redemption 2 collision of several bounds ("layers"), each with its own flags and materials: the
//! collision of an interior, with one layer for what weapons, ped and horses hit and another for the camera.
//!
//! The layers become the children of the template's composite. For more than one child the composite gets a
//! hierarchy of its own (`0xA0`, laid out like a bound's, with one child in each leaf: measured on the game's
//! files), over the children's boxes; the children are listed in the order of its leaves.

use rage_resource::{Resource, ResourceError};

use crate::math;
use crate::ybn::child_transform;

use super::super::geometry::{Built, Node, children_hierarchy};
use super::super::layers::{BoundMaterial, Layer, Primitive, PrimitiveKind};
use super::{
    Appender, BVH_BOUND, COMPOSITE, CollisionMesh, SYS, Structure, attach_composite_box, bad, build_layer,
    copy_structure, finish_pages, padded, structure_source, write_bound, write_hierarchy,
};
use crate::collision::ybn_write::{node_bytes, put_u16};

/// Most layers (the count is 16 bits, and each is a bound of its own).
const MAX_LAYERS: usize = 4096;

/// A layer as written: its bound and its box.
pub(super) struct Written {
    pub(super) bound: u64,
    pub(super) built: Built,
    pub(super) type_flags: u64,
    pub(super) include_flags: u64,
    /// Where the composite moves the bound: the rows of its matrix, the last one the translation (`None`: nowhere).
    pub(super) transform: Option<[[f32; 3]; 4]>,
}

fn check_layers(layers: &[Layer]) -> Result<(), ResourceError> {
    if layers.is_empty() || layers.len() > MAX_LAYERS {
        return Err(bad(format!("a collision has 1 to {MAX_LAYERS} layers, not {}", layers.len())));
    }
    for (i, l) in layers.iter().enumerate() {
        if l.materials.len() > 255 {
            return Err(bad(format!("layer {i} has more than 255 materials")));
        }
        let of_primitives = l.primitives.iter().map(|p| p.material);
        let used = l.mesh.materials.iter().flatten().copied().chain(of_primitives);
        let used = used.map(|m| m as usize + 1).max().unwrap_or(0);
        if used > l.materials.len().max(1) {
            return Err(bad(format!(
                "layer {i} has triangles of material {} but {} materials",
                used - 1,
                l.materials.len()
            )));
        }
    }
    Ok(())
}

/// The union of the layers' boxes.
fn union_box(layers: &[Written]) -> ([f32; 3], [f32; 3]) {
    let (mut min, mut max) = ([f32::MAX; 3], [f32::MIN; 3]);
    for w in layers {
        for k in 0..3 {
            min[k] = min[k].min(w.built.min[k]);
            max[k] = max[k].max(w.built.max[k]);
        }
    }
    (min, max)
}

/// One 64-byte transform per child: the identity (the w of each row holds other data).
fn identity_transforms(n: usize) -> Vec<u8> {
    let rows: [f32; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    let one: Vec<u8> = rows.iter().flat_map(|v| v.to_le_bytes()).collect();
    one.repeat(n)
}

/// The flags of each child: two 64-bit words.
fn flag_entries(layers: &[Written]) -> Vec<u8> {
    layers.iter().flat_map(|w| w.type_flags.to_le_bytes().into_iter().chain(w.include_flags.to_le_bytes())).collect()
}

/// The children's transforms (the identity where there is none).
fn transform_entries(layers: &[Written]) -> Vec<u8> {
    let mut out = identity_transforms(layers.len());
    for (entry, w) in out.as_chunks_mut::<64>().0.iter_mut().zip(layers) {
        let Some(rows) = w.transform else { continue };
        for (row, values) in entry.as_chunks_mut::<16>().0.iter_mut().zip(rows) {
            for (at, v) in row.as_chunks_mut::<4>().0.iter_mut().zip(values) {
                *at = v.to_le_bytes();
            }
        }
    }
    out
}

/// The layers in the order of the composite's hierarchy, and its nodes (none for a single layer).
fn order_layers(layers: Vec<Written>) -> Result<(Vec<Written>, Vec<Node>), ResourceError> {
    if layers.len() < 2 {
        return Ok((layers, Vec::new()));
    }
    let boxes: Vec<_> = layers.iter().map(|w| (w.built.min, w.built.max)).collect();
    let (order, nodes) = children_hierarchy(&boxes)?;
    let mut slots: Vec<Option<Written>> = layers.into_iter().map(Some).collect();
    let ordered = order.into_iter().filter_map(|i| slots[i].take()).collect();
    Ok((ordered, nodes))
}

/// Makes the layers the children of the composite at `composite` (which stays where it is), with a hierarchy
/// over them unless `flat`.
pub(super) fn attach_layers(
    out: &mut Appender,
    composite: u64,
    layers: Vec<Written>,
    bvh_template: &[u8],
    flat: bool,
) -> Result<(), ResourceError> {
    let (layers, nodes) = if flat { (layers, Vec::new()) } else { order_layers(layers)? };
    let (min, max) = union_box(&layers);
    let envelope = Built::envelope(min, max, nodes);
    let list: Vec<u8> = layers.iter().flat_map(|w| w.bound.to_le_bytes()).collect();
    let children = out.add(&padded(list));
    let transforms = out.add(&transform_entries(&layers));
    let flags = out.add(&flag_entries(&layers));
    let bvh = if envelope.nodes.is_empty() {
        0
    } else {
        let nodes = out.add(&padded(node_bytes(&envelope)));
        out.add(&write_hierarchy(bvh_template.to_vec(), &envelope, nodes))
    };
    for (at, to) in
        [(0x70, children), (0x78, transforms), (0x80, transforms), (0x88, flags), (0x90, flags), (0xA0, bvh)]
    {
        out.put_u64(composite + at, to);
    }
    let count = layers.len() as u16;
    let start = out.offset(composite);
    put_u16(&mut out.system, start + 0x98, count);
    put_u16(&mut out.system, start + 0x9A, count);
    attach_composite_box(out, composite, &envelope);
    Ok(())
}

/// The template (a Red Dead Redemption 2 `.ybn` with a composite as root) with its collision replaced by `layers`.
/// The structures are copied from a BVH bound of the template, else of `donor`.
pub fn replace_collision_layers_rdr2(
    template: &Resource,
    layers: &[Layer],
    donor: Option<&Resource>,
) -> Result<Resource, ResourceError> {
    check_layers(layers)?;
    check_composite(
        template,
        "the collision file's root is not a composite: layers need a file whose collision is one",
    )?;
    let (src, src_at) = structure_source(template, donor)?;
    let structure = copy_structure(src, src_at)?;
    let mut out = Appender { system: template.system.clone() };
    let written = write_layers(&mut out, layers, &structure)?;
    attach_layers(&mut out, SYS, written, &structure.bvh, is_flat(template)?)?;
    finish_pages(&mut out.system)?;
    Ok(Resource { version: template.version, system: out.system, graphics: template.graphics.clone() })
}

/// Some of the game's composites of several bounds have no hierarchy: they stay without one.
fn is_flat(composite: &Resource) -> Result<bool, ResourceError> {
    Ok(composite.u16(SYS + 0x9A)? > 1 && composite.u64(SYS + 0xA0)? == 0)
}

fn check_composite(res: &Resource, message: &str) -> Result<(), ResourceError> {
    if res.u8(SYS + 0x10)? == COMPOSITE { Ok(()) } else { Err(bad(message)) }
}

/// Each layer written as a bound of its own.
pub(super) fn write_layers(
    out: &mut Appender,
    layers: &[Layer],
    structure: &Structure,
) -> Result<Vec<Written>, ResourceError> {
    let mut written = Vec::with_capacity(layers.len());
    for layer in layers {
        let table: Vec<BoundMaterial> =
            if layer.materials.is_empty() { vec![BoundMaterial::default()] } else { layer.materials.clone() };
        let mut structure = structure.clone();
        if layer.margin > 0.0 {
            structure.bound[0x2C..0x30].copy_from_slice(&layer.margin.to_le_bytes());
        }
        let built = build_layer(layer, &structure)?;
        let bound = write_bound(out, &built, structure, Some(&table));
        let (type_flags, include_flags) = (layer.type_flags, layer.include_flags);
        written.push(Written { bound, built, type_flags, include_flags, transform: None });
    }
    Ok(written)
}

/// A triangle mesh bound as a layer: its polygons, materials, margin and the given flags.
pub(in crate::collision::ybn_write) fn read_layer(
    res: &Resource,
    bound: u64,
    flags: (u64, u64),
) -> Result<Layer, ResourceError> {
    if res.u8(bound + 0x10)? != BVH_BOUND {
        return Err(bad("a bound of the collision is not a triangle mesh"));
    }
    let mut mesh = read_positions(res, bound)?;
    let primitives = read_polygons(res, bound, &mut mesh)?;
    let materials = read_material_table(res, bound)?;
    let margin = f32::from_bits(res.u32(bound + 0x2C)?);
    Ok(Layer { type_flags: flags.0, include_flags: flags.1, mesh, materials, primitives, margin })
}

fn read_vec3(res: &Resource, at: u64) -> Result<[f32; 3], ResourceError> {
    Ok([res.u32(at)?, res.u32(at + 4)?, res.u32(at + 8)?].map(f32::from_bits))
}

/// The vertices of a bound, out of their quantised form.
fn read_positions(res: &Resource, bound: u64) -> Result<CollisionMesh, ResourceError> {
    let (verts, count) = (res.u64(bound + 0xB0)?, res.u32(bound + 0xD0)? as u64);
    let (quantum, centre) = (read_vec3(res, bound + 0x90)?, read_vec3(res, bound + 0xA0)?);
    let mut mesh = CollisionMesh::default();
    for i in 0..count {
        let raw = res.bytes(verts + i * 6, 6)?;
        let q: [f32; 3] = std::array::from_fn(|k| f32::from(i16::from_le_bytes([raw[k * 2], raw[k * 2 + 1]])));
        mesh.positions.push(std::array::from_fn(|k| q[k] * quantum[k] + centre[k]));
    }
    Ok(mesh)
}

/// The polygons of a bound: its triangles (indices and each one's material) go into `mesh`, the others are
/// returned.
fn read_polygons(res: &Resource, bound: u64, mesh: &mut CollisionMesh) -> Result<Vec<Primitive>, ResourceError> {
    let (polys, count) = (res.u64(bound + 0x88)?, res.u32(bound + 0xD4)? as u64);
    let materials_at = res.u64(bound + 0x118)?;
    let mut primitives = Vec::new();
    for i in 0..count {
        let p = res.bytes(polys + i * 16, 16)?;
        let material = res.u8(materials_at + i)?;
        if p[3] == 0 {
            mesh.indices.extend([4, 6, 8].map(|k| u32::from(u16::from_le_bytes([p[k], p[k + 1]]) & 0x7FFF)));
            mesh.materials.push(Some(material));
        } else {
            primitives.push(read_primitive(p, material)?);
        }
    }
    Ok(primitives)
}

/// A polygon that is no triangle: see [`super::primitive_bytes`].
fn read_primitive(p: &[u8], material: u8) -> Result<Primitive, ResourceError> {
    let kind = PrimitiveKind::ALL.into_iter().find(|&k| k as u8 == p[3]);
    let kind = kind.ok_or_else(|| bad(format!("the collision has polygons of an unknown type {}", p[3])))?;
    let at = |o: usize| u32::from(u16::from_le_bytes([p[o], p[o + 1]]) & 0x7FFF);
    let vertices = match kind {
        PrimitiveKind::Box => [at(4), at(6), at(8), at(10)],
        PrimitiveKind::Sphere => [at(0), 0, 0, 0],
        _ => [at(0), at(8), 0, 0],
    };
    let radius = if kind == PrimitiveKind::Box { 0.0 } else { f32::from_le_bytes([p[4], p[5], p[6], p[7]]) };
    Ok(Primitive { kind, vertices, radius, material })
}

fn read_material_table(res: &Resource, bound: u64) -> Result<Vec<BoundMaterial>, ResourceError> {
    let table = res.u64(bound + 0xF0)?;
    (0..res.u8(bound + 0x120)? as u64)
        .map(|i| Ok(BoundMaterial::from_bytes(res.bytes(table + i * 8, 8)?.try_into().unwrap_or_default())))
        .collect()
}

/// A child's transform, if it is not the identity.
fn check_unmoved(res: &Resource, transforms: u64, i: u64) -> Result<(), ResourceError> {
    // The w of each row holds other data.
    if transforms != 0 && child_transform(res, transforms, i)? != math::IDENTITY {
        return Err(bad("a bound of the collision is moved by a transform"));
    }
    Ok(())
}

/// The children of a collision file's composite as layers (so a file can be written anew with its own flags and
/// materials). Fails for a file whose root is no composite, whose children are not triangle meshes, or are moved.
pub fn read_layers_rdr2(res: &Resource) -> Result<Vec<Layer>, ResourceError> {
    check_composite(res, "the collision file's root is not a composite")?;
    let (list, transforms) = (res.u64(SYS + 0x70)?, res.u64(SYS + 0x78)?);
    let flags = layer_flags_rdr2(res);
    let n = res.u16(SYS + 0x9A)? as u64;
    if flags.len() as u64 != n {
        return Err(bad("the collision file's composite has no flags for its children"));
    }
    (0..n)
        .map(|i| {
            check_unmoved(res, transforms, i)?;
            read_layer(res, res.u64(list + i * 8)?, flags[i as usize])
        })
        .collect()
}

/// The type and include flags of each child of a collision file's composite (none if the root is no composite).
pub fn layer_flags_rdr2(res: &Resource) -> Vec<(u64, u64)> {
    if res.u8(SYS + 0x10).ok() != Some(COMPOSITE) {
        return Vec::new();
    }
    let (Ok(flags), Ok(n)) = (res.u64(SYS + 0x88), res.u16(SYS + 0x9A)) else { return Vec::new() };
    (0..n as u64).filter_map(|i| Some((res.u64(flags + i * 16).ok()?, res.u64(flags + i * 16 + 8).ok()?))).collect()
}
