//! Red Dead Redemption 2 collisions as XML: the text [`super::layers_from_xml`] reads back.
//!
//! One element per line without indentation, so it can be put inside another XML (a drawable's `<Bounds>`).
//! Values that are zero are left out. Material names are stored by the game as a hash only: they are written as
//! that number, except `DEFAULT`.

use std::fmt::Write;

use rage_resource::{Resource, ResourceError};

use super::layers::{BoundMaterial, DEFAULT_MATERIAL, FlagSet, Layer, PrimitiveKind, flag_names};
use super::rdr2::read_layer;
use super::{SYS, bad, gta6};
use crate::math::{self, Mat4};
use crate::ybn::child_transform;

const SPHERE: u8 = 0;
const CAPSULE: u8 = 1;
const BOX: u8 = 3;
const BVH: u8 = 5;
const COMPOSITE: u8 = 6;
const CYLINDER: u8 = 9;

fn vec3(res: &Resource, at: u64) -> Result<[f32; 3], ResourceError> {
    Ok([res.u32(at)?, res.u32(at + 4)?, res.u32(at + 8)?].map(f32::from_bits))
}

fn float(res: &Resource, at: u64) -> Result<f32, ResourceError> {
    Ok(f32::from_bits(res.u32(at)?))
}

fn point(out: &mut String, name: &str, [x, y, z]: [f32; 3]) {
    let _ = writeln!(out, "<{name} x=\"{x}\" y=\"{y}\" z=\"{z}\" />");
}

fn value(out: &mut String, name: &str, v: impl std::fmt::Display + PartialEq + Default) {
    if v != Default::default() {
        let _ = writeln!(out, "<{name} value=\"{v}\" />");
    }
}

/// Whose bounds are written: the games lay them out alike, but for the flags' meaning and GTA VI's groups.
#[derive(Clone, Copy, PartialEq)]
enum Of {
    Rdr2,
    Gta6,
}

impl Of {
    /// The names of flags. They were only measured in Red Dead Redemption 2, so GTA VI's flags are numbers.
    fn names(self, set: FlagSet) -> Option<FlagSet> {
        (self == Self::Rdr2).then_some(set)
    }
}

fn flags(out: &mut String, name: &str, v: u64, set: Option<FlagSet>) {
    if v != 0 {
        let text = set.map_or_else(|| format!("{v:#x}"), |set| flag_names(v, set));
        let _ = writeln!(out, "<{name}>{text}</{name}>");
    }
}

/// The values every bound starts with.
fn base(out: &mut String, res: &Resource, at: u64) -> Result<(), ResourceError> {
    point(out, "BoxMin", vec3(res, at + 0x30)?);
    point(out, "BoxMax", vec3(res, at + 0x20)?);
    point(out, "BoxCenter", vec3(res, at + 0x40)?);
    point(out, "SphereCenter", vec3(res, at + 0x50)?);
    value(out, "SphereRadius", float(res, at + 0x14)?);
    value(out, "Margin", float(res, at + 0x2C)?);
    // A mass of zero is written too: without it the reader takes 1.
    let _ = writeln!(out, "<Mass value=\"{}\" />", float(res, at + 0x6C)?);
    point(out, "Inertia", vec3(res, at + 0x60)?);
    value(out, "Unknown_11h", res.u8(at + 0x11)?);
    Ok(())
}

fn material(out: &mut String, m: &BoundMaterial, of: Of) {
    out.push_str("<Item>\n");
    let name = if m.hash == DEFAULT_MATERIAL { "DEFAULT".to_owned() } else { m.hash.to_string() };
    let _ = writeln!(out, "<Name>{name}</Name>");
    value(out, "ProcID", m.procedural);
    value(out, "RoomID", m.room);
    value(out, "PedDens", m.ped_density);
    flags(out, "Flags", u64::from(m.flags), of.names(FlagSet::Material));
    value(out, "Unk", m.unknown);
    out.push_str("</Item>\n");
}

/// A primitive bound's one material, as elements of the bound.
fn own_material(out: &mut String, m: &BoundMaterial, of: Of) {
    let name = if m.hash == DEFAULT_MATERIAL { "DEFAULT".to_owned() } else { m.hash.to_string() };
    let _ = writeln!(out, "<MaterialName>{name}</MaterialName>");
    value(out, "ProceduralID", m.procedural);
    value(out, "RoomID", m.room);
    value(out, "PedDens", m.ped_density);
    flags(out, "MaterialFlags", u64::from(m.flags), of.names(FlagSet::Material));
    value(out, "MaterialUnk", m.unknown);
}

/// The vertices (from the centre of the box, as the reader adds it) and the polygons.
fn geometry(out: &mut String, res: &Resource, at: u64, layer: &Layer) -> Result<(), ResourceError> {
    let (max, min) = (vec3(res, at + 0x20)?, vec3(res, at + 0x30)?);
    let centre: [f32; 3] = std::array::from_fn(|k| (min[k] + max[k]) / 2.0);
    out.push_str("<Vertices>\n");
    for p in &layer.mesh.positions {
        let [x, y, z] = std::array::from_fn(|k| p[k] - centre[k]);
        let _ = writeln!(out, "{x}, {y}, {z}");
    }
    out.push_str("</Vertices>\n<Polygons>\n");
    for (t, m) in layer.mesh.indices.as_chunks::<3>().0.iter().zip(&layer.mesh.materials) {
        let _ = writeln!(out, "Tri {} {} {} {}", m.unwrap_or(0), t[0], t[1], t[2]);
    }
    for p in &layer.primitives {
        let _ = write!(out, "{} {}", p.kind.word(), p.material);
        for v in p.points() {
            let _ = write!(out, " {v}");
        }
        if p.kind != PrimitiveKind::Box {
            let _ = write!(out, " {}", p.radius);
        }
        out.push('\n');
    }
    out.push_str("</Polygons>\n");
    Ok(())
}

/// The element's `type` for a bound of type `kind`.
fn type_name(kind: u8) -> Result<&'static str, ResourceError> {
    Ok(match kind {
        SPHERE => "Sphere",
        CAPSULE => "Capsule",
        BOX => "Box",
        BVH => "GeometryBVH",
        CYLINDER => "Cylinder",
        other => return Err(bad(format!("a bound of type {other} cannot be written as XML"))),
    })
}

fn transform(out: &mut String, moved: Option<Mat4>) {
    let Some(m) = moved.filter(|m| *m != math::IDENTITY) else { return };
    out.push_str("<Transform>\n");
    for row in m.as_chunks::<4>().0 {
        let _ = writeln!(out, "{} {} {} {}", row[0], row[1], row[2], row[3]);
    }
    out.push_str("</Transform>\n");
}

/// What a BVH bound holds: its materials, vertices and polygons.
fn mesh(out: &mut String, res: &Resource, at: u64, flags_of: (u64, u64), of: Of) -> Result<(), ResourceError> {
    let layer = read_layer(res, at, flags_of)?;
    out.push_str("<Materials>\n");
    layer.materials.iter().for_each(|m| material(out, m, of));
    out.push_str("</Materials>\n");
    geometry(out, res, at, &layer)?;
    if of == Of::Gta6 { gta6::groups_xml(out, res, at) } else { Ok(()) }
}

/// What a primitive bound holds besides the values of every bound: its half height and its material.
fn primitive(out: &mut String, res: &Resource, at: u64, kind: u8, of: Of) -> Result<(), ResourceError> {
    if kind == CAPSULE || kind == CYLINDER {
        value(out, "HalfHeight", float(res, at + 0x70)?);
    }
    let mut bytes = [0; 8];
    bytes[..4].copy_from_slice(res.bytes(at + 0x4C, 4)?);
    bytes[4..].copy_from_slice(res.bytes(at + 0x5C, 4)?);
    own_material(out, &BoundMaterial::from_bytes(bytes), of);
    Ok(())
}

/// A bound that is no composite, as the element `tag`; `flags_of` are its type and include flags.
fn child(
    out: &mut String,
    res: &Resource,
    at: u64,
    tag: &str,
    flags_of: (u64, u64),
    moved: Option<Mat4>,
    of: Of,
) -> Result<(), ResourceError> {
    let kind = res.u8(at + 0x10)?;
    let _ = writeln!(out, "<{tag} type=\"{}\" version=\"2\">", type_name(kind)?);
    base(out, res, at)?;
    transform(out, moved);
    flags(out, "TypeFlags", flags_of.0, of.names(FlagSet::Type));
    flags(out, "IncludeFlags", flags_of.1, of.names(FlagSet::Include));
    if kind == BVH {
        mesh(out, res, at, flags_of, of)?;
    } else {
        primitive(out, res, at, kind, of)?;
    }
    let _ = writeln!(out, "</{tag}>");
    Ok(())
}

/// The type and include flags of the `i`-th child in the list at `list` (none: zero).
fn child_flags(res: &Resource, list: u64, i: u64) -> Result<(u64, u64), ResourceError> {
    if list == 0 {
        return Ok((0, 0));
    }
    Ok((res.u64(list + i * 16)?, res.u64(list + i * 16 + 8)?))
}

fn composite(out: &mut String, res: &Resource, at: u64, tag: &str, of: Of) -> Result<(), ResourceError> {
    let _ = writeln!(out, "<{tag} type=\"Composite\" version=\"2\">");
    base(out, res, at)?;
    let n = u64::from(res.u16(at + 0x9A)?);
    if n > 1 && res.u64(at + 0xA0)? == 0 {
        out.push_str("<NoBVH value=\"true\" />\n");
    }
    out.push_str("<Bounds>\n");
    children(out, res, at, n, of)?;
    let _ = writeln!(out, "</Bounds>\n</{tag}>");
    Ok(())
}

/// The `n` bounds of the composite at `at`, each with its flags and transform.
fn children(out: &mut String, res: &Resource, at: u64, n: u64, of: Of) -> Result<(), ResourceError> {
    let (list, flag_list) = (res.u64(at + 0x70)?, res.u64(at + 0x88)?);
    for i in 0..n {
        let flags_of = child_flags(res, flag_list, i)?;
        let moved = child_transform(res, res.u64(at + 0x78)?, i)?;
        child(out, res, res.u64(list + i * 8)?, "Item", flags_of, Some(moved), of)?;
    }
    Ok(())
}

/// The bound at `at` of a Red Dead Redemption 2 resource as XML, in an element named `tag`: `RDR2Bounds` for a
/// collision file (`at` = [`Resource::ROOT`]), `Bounds` inside a drawable.
pub fn bounds_xml_rdr2(res: &Resource, at: u64, tag: &str) -> Result<String, ResourceError> {
    bounds_xml(res, at, tag, Of::Rdr2)
}

/// The bound of a GTA VI collision as XML, in an element named `tag`.
pub(super) fn bounds_xml_gta6(res: &Resource, tag: &str) -> Result<String, ResourceError> {
    bounds_xml(res, SYS, tag, Of::Gta6)
}

fn bounds_xml(res: &Resource, at: u64, tag: &str, of: Of) -> Result<String, ResourceError> {
    let mut out = String::new();
    if res.u8(at + 0x10)? == COMPOSITE {
        composite(&mut out, res, at, tag, of)?;
    } else {
        child(&mut out, res, at, tag, (0, 0), None, of)?;
    }
    Ok(out)
}
