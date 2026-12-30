//! Bounds made from their XML alone, with no file to copy structures from: for the collision embedded in a
//! drawable.
//!
//! A bound starts with no vtable (the game's files have zeroes there). The values in the fourth word of the
//! vectors and the other constants are those of the game's files.

use rage_resource::ResourceError;
use roxmltree::Node;

use super::super::geometry::Built;
use super::super::layers::{FlagSet, parse_flags};
use super::super::xml::{centre, layer, material, point, transform};
use super::layers::{Written, attach_layers, write_layers};
use super::{Appender, BOUND_SIZE, BVH_SIZE, COMPOSITE, Structure, bad, padded};
use crate::collision::ybn_write::{put_u32, put_vec3};

const SPHERE: u8 = 0;
const CAPSULE: u8 = 1;
const BOX: u8 = 3;
const BVH_BOUND: u8 = 5;
const CYLINDER: u8 = 9;
/// Size of a composite, of a box or sphere, and of a capsule or cylinder.
const COMPOSITE_SIZE: usize = 0xB0;
const PLAIN_SIZE: usize = 0x70;
const ROUND_SIZE: usize = 0x80;
/// What the game keeps in the fourth word of some vectors.
const W_QUANTUM: u32 = 0x52A3_33D8;
const W_SMALL: u32 = 0x3B23_D70A;
const W_INVERSE: u32 = 0x4B47_FE70;

/// The structures of a BVH bound with nothing in them, as [`super::write_bound`] fills them.
fn blank_structure() -> Structure {
    let mut bound = vec![0; BOUND_SIZE];
    bound[0x10] = BVH_BOUND;
    bound[0x11] = 0x40;
    put_u32(&mut bound, 0x3C, 1);
    for at in [0x60, 0x64, 0x68, 0x6C] {
        put_u32(&mut bound, at, 1.0f32.to_bits());
    }
    put_u32(&mut bound, 0x9C, W_QUANTUM);
    put_u32(&mut bound, 0xAC, W_SMALL);
    put_u32(&mut bound, 0x140, 0xFFFF);
    let mut bvh = vec![0; BVH_SIZE];
    put_u32(&mut bvh, 0x0C, 1);
    put_u32(&mut bvh, 0x2C, W_SMALL);
    put_u32(&mut bvh, 0x3C, W_INVERSE);
    put_u32(&mut bvh, 0x4C, W_QUANTUM);
    Structure { bound, bvh, material: vec![0; 8] }
}

/// A child's value of the `value` attribute, `default` without it.
fn number(item: Node, name: &str, default: f32) -> Result<f32, String> {
    let child = item.children().find(|c| c.tag_name().name() == name);
    let Some(v) = child.and_then(|c| c.attribute("value")) else { return Ok(default) };
    v.trim().parse::<f32>().ok().filter(|x| x.is_finite()).ok_or_else(|| format!("{name} {v} is no number"))
}

/// A [`number`] that is a length, so not below zero.
fn length(item: Node, name: &str, default: f32) -> Result<f32, String> {
    let v = number(item, name, default)?;
    if v < 0.0 { Err(format!("{name} {v} is negative")) } else { Ok(v) }
}

/// A bound's box and sphere as its XML says, into `out`. The game keeps centres and radii that are not those of
/// the box, so they are taken from the XML and not worked out again.
fn put_extent(out: &mut [u8], item: Node) -> Result<(), String> {
    let (min, max) = (point(item, "BoxMin")?, point(item, "BoxMax")?);
    let middle = centre(item)?;
    put_vec3(out, 0x20, max);
    put_vec3(out, 0x30, min);
    put_vec3(out, 0x40, point(item, "BoxCenter").unwrap_or(middle));
    put_vec3(out, 0x50, point(item, "SphereCenter").unwrap_or(middle));
    let half = (0..3).map(|k| (max[k] - min[k]) / 2.0);
    let around = half.map(|h| h * h).sum::<f32>().sqrt();
    put_u32(out, 0x14, length(item, "SphereRadius", around)?.to_bits());
    Ok(())
}

/// [`put_extent`] for a bound already appended at `at`, whose box and sphere were worked out from what it holds.
fn keep_extent(out: &mut Appender, at: u64, item: Node) -> Result<(), String> {
    let start = out.offset(at);
    put_extent(&mut out.system[start..start + PLAIN_SIZE], item)
}

/// The values every bound starts with, from its XML, into `out` (at least [`PLAIN_SIZE`] long).
fn put_base(out: &mut [u8], item: Node) -> Result<(), String> {
    put_extent(out, item)?;
    put_u32(out, 0x3C, 1);
    put_u32(out, 0x2C, number(item, "Margin", 0.0)?.to_bits());
    put_vec3(out, 0x60, point(item, "Inertia").unwrap_or([1.0; 3]));
    put_u32(out, 0x6C, number(item, "Mass", 1.0)?.to_bits());
    let unknown = number(item, "Unknown_11h", 0.0)?;
    out[0x11] = unknown.clamp(0.0, 255.0) as u8;
    Ok(())
}

/// A box, sphere, capsule or cylinder.
fn primitive(item: Node, kind: u8) -> Result<Vec<u8>, String> {
    let size = if kind == CAPSULE || kind == CYLINDER { ROUND_SIZE } else { PLAIN_SIZE };
    let mut out = vec![0; size];
    out[0x10] = kind;
    put_base(&mut out, item)?;
    if size == ROUND_SIZE {
        put_u32(&mut out, 0x70, length(item, "HalfHeight", 0.0)?.to_bits());
    }
    // A primitive's one material is written as elements of the bound itself.
    if item.children().any(|c| c.tag_name().name() == "MaterialName") {
        let bytes = material(item)?.to_bytes();
        out[0x4C..0x50].copy_from_slice(&bytes[..4]);
        out[0x5C..0x60].copy_from_slice(&bytes[4..]);
    }
    Ok(out)
}

/// The type number of a bound's `type` attribute.
fn kind_of(item: Node) -> Result<u8, String> {
    match item.attribute("type") {
        Some("Sphere") => Ok(SPHERE),
        Some("Capsule") => Ok(CAPSULE),
        Some("Box") => Ok(BOX),
        Some("GeometryBVH") => Ok(BVH_BOUND),
        Some("Cylinder") => Ok(CYLINDER),
        other => Err(format!("a bound of type {} cannot be written", other.unwrap_or("?"))),
    }
}

/// The box around `min..max` where the rows of `m` move it.
fn moved(min: [f32; 3], max: [f32; 3], m: [[f32; 3]; 4]) -> ([f32; 3], [f32; 3]) {
    let (mut lo, mut hi) = (m[3], m[3]);
    for (row, (a, b)) in m.iter().zip(min.iter().zip(max)) {
        for k in 0..3 {
            lo[k] += (row[k] * a).min(row[k] * b);
            hi[k] += (row[k] * a).max(row[k] * b);
        }
    }
    (lo, hi)
}

/// A BVH bound, appended.
fn mesh_child(item: Node, out: &mut Appender) -> Result<Written, String> {
    let layer = layer(item)?;
    let written = write_layers(out, &[layer], &blank_structure()).map_err(|e| e.to_string())?;
    let written = written.into_iter().next().ok_or_else(|| "no bound was written".to_owned())?;
    keep_extent(out, written.bound, item)?;
    Ok(written)
}

/// Moves a written bound by `transform`.
fn place(written: &mut Written, transform: Option<[[f32; 3]; 4]>) {
    written.transform = transform;
    if let Some(m) = transform {
        (written.built.min, written.built.max) = moved(written.built.min, written.built.max, m);
    }
}

/// One bound (no composite), appended; its box is where its transform puts it.
fn child(item: Node, out: &mut Appender) -> Result<Written, String> {
    let kind = kind_of(item)?;
    let mut written = if kind == BVH_BOUND { mesh_child(item, out)? } else { plain_child(item, kind, out)? };
    place(&mut written, transform(item)?);
    Ok(written)
}

/// A box, sphere, capsule or cylinder with its flags, appended.
fn plain_child(item: Node, kind: u8, out: &mut Appender) -> Result<Written, String> {
    let bytes = primitive(item, kind)?;
    let (min, max) = (point(item, "BoxMin")?, point(item, "BoxMax")?);
    let flags = |name: &str, set| {
        let text = item.children().find(|c| c.tag_name().name() == name).and_then(|c| c.text());
        parse_flags(text.unwrap_or(""), set)
    };
    Ok(Written {
        bound: out.add(&padded(bytes)),
        built: Built::envelope(min, max, Vec::new()),
        type_flags: flags("TypeFlags", FlagSet::Type)?,
        include_flags: flags("IncludeFlags", FlagSet::Include)?,
        transform: None,
    })
}

/// A composite with its children, appended.
fn composite(bounds: Node, out: &mut Appender) -> Result<u64, String> {
    let items = bounds.children().filter(|c| c.tag_name().name() == "Bounds");
    let children = items
        .flat_map(|b| b.children().filter(Node::is_element))
        .enumerate()
        .map(|(i, item)| child(item, out).map_err(|e| format!("bound {i}: {e}")))
        .collect::<Result<Vec<_>, _>>()?;
    if children.is_empty() || children.len() > 4096 {
        return Err(format!("a composite has 1 to 4096 bounds, not {}", children.len()));
    }
    let flat = bounds.children().any(|c| c.tag_name().name() == "NoBVH" && c.attribute("value") == Some("true"));
    let mut root = vec![0; COMPOSITE_SIZE];
    root[0x10] = COMPOSITE;
    put_u32(&mut root, 0x3C, 1);
    let at = out.add(&root);
    // The box and sphere are the XML's (the children's without one); margin, mass and inertia the XML's.
    attach_layers(out, at, children, &blank_structure().bvh, flat).map_err(|e| e.to_string())?;
    let mass = number(bounds, "Mass", 1.0)?;
    let inertia = point(bounds, "Inertia").unwrap_or([1.0; 3]);
    let start = out.offset(at);
    put_u32(&mut out.system, start + 0x6C, mass.to_bits());
    put_vec3(&mut out.system, start + 0x60, inertia);
    if bounds.children().any(|c| c.tag_name().name() == "BoxMin") {
        keep_extent(out, at, bounds)?;
    }
    Ok(at)
}

/// Appends the bound of a `<Bounds>` element (a composite with its children, or one bound) to a system segment;
/// gives its address. Pages are the caller's to finish.
pub(crate) fn append_bounds_xml_rdr2(bounds: Node, out: &mut Appender) -> Result<u64, ResourceError> {
    let result = if bounds.attribute("type") == Some("Composite") {
        composite(bounds, out)
    } else {
        child(bounds, out).and_then(|w| match w.transform {
            None => Ok(w.bound),
            Some(_) => Err("a bound outside a composite cannot have a Transform".into()),
        })
    };
    result.map_err(bad)
}

#[cfg(test)]
mod tests;
