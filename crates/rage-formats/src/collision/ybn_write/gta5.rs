//! A GTA V collision of several bounds (the same in Legacy and Enhanced), each with its own flags, materials and
//! colours: what a `.ybn` of the game holds. [`read_bounds`] reads it, [`replace_collision_bounds`] writes it, and
//! [`bounds_xml`] and [`bounds_from_xml`] put it into text and back.
//!
//! What [`super`] says of a bound holds here too; besides (measured on the game's files):
//!
//! * polygon that is no triangle: its type in the low 3 bits of byte 0; a sphere's centre and a capsule's or
//!   cylinder's first end at 2 (u16), the radius at 4, the second end at 8 (0 for a sphere); a box's four
//!   alternating corners at 4, 6, 8 and 10; all ones after that;
//! * the top bit of a triangle's vertex indices is a flag of that corner;
//! * material (8 bytes): type, procedural id, room (5 bits) and ped density (3 bits), flags (u16), the number of
//!   its colour in the bound's list (from 1; 0: none), 16 bits of unknown use;
//! * `0xB8` a colour (red, green, blue, alpha) for each vertex, or null (then `0x82` is 0, else 1); `0xF8` the
//!   colours of the materials, their number at `0x121`;
//! * composite: `0x88` the box of each child (min, a 1, max, its margin), `0x90` two 32-bit words of flags for
//!   each (what it is, what it collides with), `0x6C` the sum of its children's. Only a composite of more than
//!   five children has a hierarchy (`0xA8`); its leaves name one child each. The w of a transform's four columns
//!   holds 0, 1, 1, 0 as integers.

use rage_resource::Resource;
use rage_resource::ResourceError;
use rage_resource::builder::{BlockId, Builder, Segment};

use super::geometry::{Built, build_as_given, children_tree};
use super::layers::{Primitive, PrimitiveKind};
use super::{
    CollisionMesh, GFX, SYS, Structure, Tables, bad, copy_structure, kind, padded, put_bound_box, put_f32, put_u16,
    put_u32, put_vec3, structure_source, write_bvh_bound, write_hierarchy,
};
use crate::math;
use crate::ybn::child_transform;

mod xml;
mod xml_export;

pub use xml::bounds_from_xml;
pub use xml_export::bounds_xml;

/// A composite with more children than this has a hierarchy.
const FLAT_CHILDREN: usize = 5;
/// Most bounds of one file.
const MAX_BOUNDS: usize = 4096;
const COMPOSITE_SIZE: usize = 0xB0;

/// A material of a GTA V bound.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CollisionMaterial {
    /// Its number in the game's `materials.dat`.
    pub kind: u8,
    pub procedural: u8,
    /// The room of an interior it belongs to (0–31).
    pub room: u8,
    /// How many peds walk on it (0–7).
    pub ped_density: u8,
    pub flags: u16,
    /// The number of its colour in the bound's list, from 1 (0: none).
    pub colour: u8,
    pub unknown: u16,
}

impl CollisionMaterial {
    fn from_bytes(b: [u8; 8]) -> Self {
        CollisionMaterial {
            kind: b[0],
            procedural: b[1],
            room: b[2] & 0x1F,
            ped_density: b[2] >> 5,
            flags: u16::from_le_bytes([b[3], b[4]]),
            colour: b[5],
            unknown: u16::from_le_bytes([b[6], b[7]]),
        }
    }

    fn to_bytes(self) -> [u8; 8] {
        let (flags, unknown) = (self.flags.to_le_bytes(), self.unknown.to_le_bytes());
        let room = self.room & 0x1F | self.ped_density << 5;
        [self.kind, self.procedural, room, flags[0], flags[1], self.colour, unknown[0], unknown[1]]
    }
}

/// One bound of a GTA V collision.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CollisionBound {
    /// What it is.
    pub type_flags: u32,
    /// What it collides with.
    pub include_flags: u32,
    /// The vertices and triangles; `materials` of the mesh are indices into [`CollisionBound::materials`].
    pub mesh: CollisionMesh,
    /// The flag of each corner of each triangle (empty: none is set).
    pub corner_flags: Vec<[bool; 3]>,
    /// The polygons that are no triangles; their vertices are among the mesh's.
    pub primitives: Vec<Primitive>,
    pub materials: Vec<CollisionMaterial>,
    /// Red, green, blue and alpha of each vertex, or empty.
    pub vertex_colours: Vec<[u8; 4]>,
    pub material_colours: Vec<[u8; 4]>,
    /// How far the game's tests reach beyond the polygons (0: as the file it is written into).
    pub margin: f32,
    pub inertia: [f32; 3],
    pub volume: f32,
}

fn vec3(res: &Resource, at: u64) -> Result<[f32; 3], ResourceError> {
    Ok([res.u32(at)?, res.u32(at + 4)?, res.u32(at + 8)?].map(f32::from_bits))
}

fn float(res: &Resource, at: u64) -> Result<f32, ResourceError> {
    Ok(f32::from_bits(res.u32(at)?))
}

/// The bounds of a collision file's composite. Fails where writing them anew would lose something: bounds that
/// are no triangle mesh, or that a transform moves.
pub fn read_bounds(res: &Resource) -> Result<Vec<CollisionBound>, ResourceError> {
    check_composite(res)?;
    let (list, transforms, flags) = (res.u64(SYS + 0x70)?, res.u64(SYS + 0x78)?, res.u64(SYS + 0x90)?);
    (0..u64::from(res.u16(SYS + 0xA0)?))
        .map(|i| {
            let at = res.u64(list + i * 8)?;
            if transforms != 0 && child_transform(res, transforms, i)? != math::IDENTITY {
                return Err(bad(format!("bound {i} of the collision is moved by a transform")));
            }
            let flags = if flags == 0 { (0, 0) } else { (res.u32(flags + i * 8)?, res.u32(flags + i * 8 + 4)?) };
            read_bound(res, at, flags).map_err(|e| bad(format!("bound {i}: {e}")))
        })
        .collect()
}

fn check_composite(res: &Resource) -> Result<(), ResourceError> {
    match res.u8(SYS + 0x10)? {
        kind::COMPOSITE => Ok(()),
        _ => Err(bad("the collision file's root is not a composite")),
    }
}

fn read_bound(res: &Resource, at: u64, flags: (u32, u32)) -> Result<CollisionBound, ResourceError> {
    let kind = if (SYS..GFX).contains(&at) { res.u8(at + 0x10)? } else { return Err(bad("it is missing")) };
    if kind != kind::BVH {
        return Err(bad(format!("it is of type {kind}, not a triangle mesh with a hierarchy (8)")));
    }
    let mut out = CollisionBound {
        type_flags: flags.0,
        include_flags: flags.1,
        margin: float(res, at + 0x2C)?,
        inertia: vec3(res, at + 0x60)?,
        volume: float(res, at + 0x6C)?,
        ..Default::default()
    };
    let vertices = u64::from(res.u32(at + 0xD0)?);
    out.mesh.positions = positions(res, at, vertices)?;
    out.vertex_colours = colours(res, res.u64(at + 0xB8)?, vertices)?;
    out.material_colours = colours(res, res.u64(at + 0xF8)?, u64::from(res.u8(at + 0x121)?))?;
    let materials = res.u64(at + 0xF0)?;
    out.materials = (0..u64::from(res.u8(at + 0x120)?))
        .map(|i| Ok(CollisionMaterial::from_bytes(eight(res.bytes(materials + i * 8, 8)?))))
        .collect::<Result<_, ResourceError>>()?;
    read_polygons(res, at, &mut out)?;
    Ok(out)
}

fn eight(b: &[u8]) -> [u8; 8] {
    std::array::from_fn(|i| b[i])
}

/// The vertices of a bound, out of their quantized form.
fn positions(res: &Resource, at: u64, count: u64) -> Result<Vec<[f32; 3]>, ResourceError> {
    let (quantum, centre, list) = (vec3(res, at + 0x90)?, vec3(res, at + 0xA0)?, res.u64(at + 0xB0)?);
    (0..count)
        .map(|i| {
            let raw = res.bytes(list + i * 6, 6)?;
            let q = |k: usize| f32::from(i16::from_le_bytes([raw[k * 2], raw[k * 2 + 1]]));
            Ok(std::array::from_fn(|k| q(k) * quantum[k] + centre[k]))
        })
        .collect()
}

/// The `count` colours at `list` (none where it is null).
fn colours(res: &Resource, list: u64, count: u64) -> Result<Vec<[u8; 4]>, ResourceError> {
    if list == 0 {
        return Ok(Vec::new());
    }
    Ok(res.bytes(list, count as usize * 4)?.as_chunks::<4>().0.to_vec())
}

fn read_polygons(res: &Resource, at: u64, out: &mut CollisionBound) -> Result<(), ResourceError> {
    let (list, materials) = (res.u64(at + 0x88)?, res.u64(at + 0x118)?);
    for i in 0..u64::from(res.u32(at + 0xD4)?) {
        let p = res.bytes(list + i * 16, 16)?;
        let material = if materials == 0 { 0 } else { res.u8(materials + i)? };
        let word = |o: usize| u16::from_le_bytes([p[o], p[o + 1]]);
        if p[0] & 7 == 0 {
            let corners = [word(4), word(6), word(8)];
            out.mesh.indices.extend(corners.map(|v| u32::from(v & 0x7FFF)));
            out.mesh.materials.push(Some(material));
            out.corner_flags.push(corners.map(|v| v & 0x8000 != 0));
            continue;
        }
        let kind = PrimitiveKind::ALL.into_iter().find(|&k| k as u8 == p[0] & 7);
        let kind = kind.ok_or_else(|| bad(format!("polygon {i} is of an unknown type {}", p[0] & 7)))?;
        let places = match kind {
            PrimitiveKind::Box => [4, 6, 8, 10],
            _ => [2, 8, 8, 8],
        };
        let mut vertices = [0; 4];
        for (v, o) in vertices.iter_mut().zip(places).take(kind.vertex_count()) {
            *v = u32::from(word(o));
        }
        let radius = if kind == PrimitiveKind::Box { 0.0 } else { f32::from_le_bytes([p[4], p[5], p[6], p[7]]) };
        out.primitives.push(Primitive { kind, vertices, radius, material });
    }
    check(out)
}

/// Whether a bound can be written: every number names something it has.
fn check(b: &CollisionBound) -> Result<(), ResourceError> {
    let vertices = b.mesh.positions.len();
    let triangles = b.mesh.indices.len() / 3;
    if triangles + b.primitives.len() == 0 || !b.mesh.indices.len().is_multiple_of(3) {
        return Err(bad("it has no polygons"));
    }
    let named = b.mesh.indices.iter().chain(b.primitives.iter().flat_map(|p| p.points()));
    if named.copied().any(|v| v as usize >= vertices) {
        return Err(bad("it has polygons of vertices it does not have"));
    }
    let numbers = b.mesh.positions.iter().flatten().chain(b.primitives.iter().map(|p| &p.radius));
    if numbers.chain([&b.margin, &b.volume]).chain(&b.inertia).any(|v| !v.is_finite()) {
        return Err(bad("it has positions or radii that are not numbers"));
    }
    let used = b.mesh.materials.iter().map(|m| m.unwrap_or(0)).chain(b.primitives.iter().map(|p| p.material));
    if b.materials.is_empty() || b.materials.len() > 255 || used.max().unwrap_or(0) as usize >= b.materials.len() {
        return Err(bad(format!("it has {} materials (1 to 255), or polygons of others", b.materials.len())));
    }
    if b.material_colours.len() > 255 {
        return Err(bad("it has more than 255 material colours"));
    }
    if let Some(m) = b.materials.iter().find(|m| m.colour as usize > b.material_colours.len()) {
        let have = b.material_colours.len();
        return Err(bad(format!("it has a material of colour {} but {have} material colours", m.colour)));
    }
    let of_vertices = b.vertex_colours.len();
    if of_vertices != 0 && of_vertices != vertices {
        return Err(bad(format!("it has {vertices} vertices but {of_vertices} vertex colours")));
    }
    let lists = [b.mesh.materials.len(), b.corner_flags.len()];
    if lists.iter().any(|&n| n != 0 && n != triangles) {
        return Err(bad("it has a list of the wrong length for its triangles"));
    }
    Ok(())
}

/// The polygons in the hierarchy's order (see the module and [`super`]).
fn polygon_bytes(b: &CollisionBound, g: &Built, order: &[usize]) -> Vec<u8> {
    let mut out = Vec::with_capacity(g.polygons.len() * 16);
    for ((polygon, primitive), &from) in g.polygons.iter().zip(&g.primitives).zip(order) {
        out.extend_from_slice(&match primitive {
            Some(p) => primitive_bytes(p),
            None => {
                let (corners, area, neighbours, _) = polygon;
                let flags = b.corner_flags.get(from).copied().unwrap_or_default();
                let mut t = [0; 16];
                put_f32(&mut t, 0, *area);
                t[0] &= !7;
                for k in 0..3 {
                    put_u16(&mut t, 4 + k * 2, corners[k] | u16::from(flags[k]) << 15);
                    put_u16(&mut t, 10 + k * 2, neighbours[k].cast_unsigned());
                }
                t
            }
        });
    }
    out
}

fn primitive_bytes(p: &Primitive) -> [u8; 16] {
    let mut out = [0xFF; 16];
    out[..4].copy_from_slice(&[p.kind as u8, 0, 0, 0]);
    let vertex = |k: usize| p.vertices[k] as u16;
    if p.kind == PrimitiveKind::Box {
        for k in 0..4 {
            put_u16(&mut out, 4 + k * 2, vertex(k));
        }
        return out;
    }
    put_u16(&mut out, 2, vertex(0));
    put_f32(&mut out, 4, p.radius);
    put_u16(&mut out, 8, if p.kind == PrimitiveKind::Sphere { 0 } else { vertex(1) });
    out
}

/// Adds the bound; gives it with its geometry and margin.
fn write_bound(
    b: &mut Builder,
    bound: &CollisionBound,
    structure: &Structure,
) -> Result<(BlockId, Built, f32), ResourceError> {
    check(bound)?;
    let Structure { bound: mut bytes, bvh, .. } = structure.clone();
    if bound.margin > 0.0 {
        put_f32(&mut bytes, 0x2C, bound.margin);
    }
    put_vec3(&mut bytes, 0x60, bound.inertia);
    put_f32(&mut bytes, 0x6C, bound.volume);
    let margin = super::margin_of(&bytes);
    let (built, order) = build_as_given(&bound.mesh, &bound.primitives, margin)?;
    let tables = Tables {
        polygons: polygon_bytes(bound, &built, &order),
        materials: bound.materials.iter().flat_map(|m| m.to_bytes()).collect(),
        poly_materials: built.polygons.iter().map(|p| p.3).collect(),
        vertex_colours: bound.vertex_colours.concat(),
        material_colours: bound.material_colours.concat(),
    };
    let at = write_bvh_bound(b, &built, bytes, bvh, tables);
    Ok((at, built, margin))
}

/// The identity, with the integers the game keeps in the w of each column.
fn transform() -> Vec<u8> {
    let mut out = vec![0; 64];
    for k in 0..3 {
        put_f32(&mut out, k * 20, 1.0);
    }
    put_u32(&mut out, 0x1C, 1);
    put_u32(&mut out, 0x2C, 1);
    out
}

/// The box of a child: min, a 1, max, its margin.
fn child_box(g: &Built, margin: f32) -> Vec<u8> {
    let mut out = vec![0; 32];
    put_vec3(&mut out, 0, g.min);
    put_u32(&mut out, 0x0C, 1);
    put_vec3(&mut out, 0x10, g.max);
    put_f32(&mut out, 0x1C, margin);
    out
}

/// A collision file (`.ybn`) like `template` with `bounds` as its collision, and nothing left of the old one. The
/// structures are copied from a triangle mesh bound of the template, else of `donor` (as for
/// [`super::replace_collision`]).
pub fn replace_collision_bounds(
    template: &Resource,
    bounds: &[CollisionBound],
    donor: Option<(&Resource, bool)>,
) -> Result<Vec<u8>, ResourceError> {
    if bounds.is_empty() || bounds.len() > MAX_BOUNDS {
        return Err(bad(format!("a collision has 1 to {MAX_BOUNDS} bounds, not {}", bounds.len())));
    }
    check_composite(template)?;
    let (src, src_at) = structure_source(template, SYS, donor)?;
    let mut structure = copy_structure(src, src_at)?;
    structure.bound[0x08..0x10].fill(0); // a donor's root holds its file's pages info
    let mut b = Builder::new();
    let mut root = template.bytes(SYS, COMPOSITE_SIZE)?.to_vec();
    root[0x70..COMPOSITE_SIZE].fill(0);
    let root = b.add(Segment::System, root);
    b.add_pages_info(root, 0x08);

    let mut written = Vec::with_capacity(bounds.len());
    for (i, bound) in bounds.iter().enumerate() {
        written.push(write_bound(&mut b, bound, &structure).map_err(|e| bad(format!("bound {i}: {e}")))?);
    }
    let boxes: Vec<_> = written.iter().map(|(_, g, _)| (g.min, g.max)).collect();
    let tree = children_tree(&boxes)?;
    let n = bounds.len();
    let list = b.add(Segment::System, padded(vec![0; n * 8]));
    for (i, (bound, ..)) in written.iter().enumerate() {
        b.pointer(list, i * 8, *bound, 0);
    }
    let transforms = b.add(Segment::System, transform().repeat(n));
    let child_boxes = b.add(Segment::System, written.iter().flat_map(|(_, g, margin)| child_box(g, *margin)).collect());
    let flags = bounds.iter().flat_map(|x| [x.type_flags, x.include_flags]).flat_map(u32::to_le_bytes).collect();
    let flags = b.add(Segment::System, padded(flags));
    for (at, to) in
        [(0x70, list), (0x78, transforms), (0x80, transforms), (0x88, child_boxes), (0x90, flags), (0x98, flags)]
    {
        b.pointer(root, at, to, 0);
    }
    if n > FLAT_CHILDREN {
        let bvh = write_hierarchy(&mut b, &tree, structure.bvh);
        b.pointer(root, 0xA8, bvh, 0);
    }
    let d = b.data_mut(root);
    put_u16(d, 0xA0, n as u16);
    put_u16(d, 0xA2, n as u16);
    put_bound_box(d, 0, &tree);
    put_f32(d, 0x6C, bounds.iter().map(|x| x.volume).sum());
    b.build(template.version)
}

#[cfg(test)]
mod tests;
