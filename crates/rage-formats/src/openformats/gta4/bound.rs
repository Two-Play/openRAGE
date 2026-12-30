//! The collision of a fragment's children, as in `.child` files.

use rage_resource::{Resource, ResourceError};

use super::super::text::{Writer, num, nums};
use super::need;
use crate::drawable::{bad, floats};
use crate::model::wdr::ptr;

const SPHERE: u8 = 0;
const CAPSULE: u8 = 1;
const BOX: u8 = 3;
const GEOMETRY: u8 = 4;
const CURVED: u8 = 5;
const BVH: u8 = 10;
const COMPOSITE: u8 = 12;
/// The deepest nesting of composites followed.
const DEEPEST: usize = 8;

/// A vector: three numbers, and the fourth where the file has one.
fn vector(res: &Resource, at: u64) -> Result<String, ResourceError> {
    let v: [f32; 4] = floats(res, at)?;
    Ok(nums(&v[..if v[3].is_nan() { 3 } else { 4 }]))
}

fn vector3(res: &Resource, at: u64) -> Result<String, ResourceError> {
    Ok(nums(&floats::<3>(res, at)?))
}

fn material(res: &Resource, at: u64) -> Result<String, ResourceError> {
    Ok(format!("{} {} {}", res.u8(at)?, res.u8(at + 1)?, res.u16(at + 2)?))
}

/// The bound at `at` (0: none).
pub(super) fn write(w: &mut Writer, res: &Resource, at: u64, depth: usize) -> Result<(), ResourceError> {
    if at == 0 {
        w.line("empty");
        return Ok(());
    }
    if depth > DEEPEST {
        return Err(bad("bounds inside bounds without end"));
    }
    let kind = res.u8(at + 4)?;
    w.line(format!(
        "Type {}",
        match kind {
            SPHERE => "BoundSphere",
            CAPSULE => "BoundCapsule",
            BOX => "BoundBox",
            GEOMETRY => "BoundGeometry",
            CURVED => "BoundCurvedGeometry",
            BVH => "BoundBVH",
            COMPOSITE => "BoundComposite",
            other => return Err(bad(format!("a bound of the unknown kind {other}"))),
        }
    ));
    let (centroid, mass) = (res.u8(at + 5)?, res.u8(at + 6)?);
    w.line(format!("CentroidPresent {centroid}"));
    w.line(format!("CGPresent {mass}"));
    for (name, value) in ["Radius", "WorldRadius"].iter().zip(floats::<2>(res, at + 8)?) {
        w.line(format!("{name} {}", num(value)));
    }
    w.line(format!("AABBMax {}", vector(res, at + 0x10)?));
    w.line(format!("AABBMin {}", vector(res, at + 0x20)?));
    if centroid != 0 {
        w.line(format!("Centroid {}", vector(res, at + 0x30)?));
    }
    if mass != 0 {
        w.line(format!("CenterOfMass {}", vector(res, at + 0x50)?));
    }
    if !matches!(kind, SPHERE | CAPSULE) {
        w.line(format!("Margin {}", vector3(res, at + 0x70)?));
    }
    match kind {
        SPHERE => w.line(format!("Material {}", material(res, at + 0x90)?)),
        CAPSULE => {
            w.line(format!("Material {}", material(res, at + 0xD0)?));
            w.line(format!("CapsuleRadius {}", num(floats::<1>(res, at + 0x80)?[0])));
            w.line(format!("CapsuleHeight {}", num(floats::<1>(res, at + 0x90)?[0])));
        }
        BOX => {
            w.line(format!("VertexScale {}", vector(res, at + 0x90)?));
            w.line(format!("VertexOffset {}", vector(res, at + 0xA0)?));
            w.line(format!("Extents {}", vector(res, at + BOX_SIZE)?));
            w.line(format!("Material {}", material(res, at + 0x220)?));
        }
        COMPOSITE => composite(w, res, at, depth)?,
        _ => geometry(w, res, at, kind)?,
    }
    Ok(())
}

/// Where a box keeps the lengths of its sides.
const BOX_SIZE: u64 = 0xD0;

fn composite(w: &mut Writer, res: &Resource, at: u64, depth: usize) -> Result<(), ResourceError> {
    let count = u64::from(res.u16(at + 0x90)?);
    let (children, matrices) = (ptr(res, at + 0x80)?, ptr(res, at + 0x84)?);
    w.line(format!("Children {count}"));
    w.open();
    for i in 0..count {
        let child = ptr(res, children + i * 4)?;
        if child != 0 {
            w.line(format!("phBound {i}"));
            w.open();
            write(w, res, child, depth + 1)?;
            w.close();
        }
    }
    w.close();
    w.line(format!("ChildTransforms {count}"));
    w.open();
    for i in 0..count {
        matrix(w, res, &format!("Matrix {i}"), matrices + i * 64)?;
    }
    w.close();
    Ok(())
}

/// A matrix as a block with its axes and its position.
pub(super) fn matrix(w: &mut Writer, res: &Resource, name: &str, at: u64) -> Result<(), ResourceError> {
    w.line(name);
    w.open();
    for row in 0..4 {
        w.line(vector3(res, at + row * 16)?);
    }
    w.close();
    Ok(())
}

fn geometry(w: &mut Writer, res: &Resource, at: u64, kind: u8) -> Result<(), ResourceError> {
    let vertices = u64::from(res.u32(at + 0xC8)?);
    let polygons = u64::from(res.u32(at + 0xCC)?);
    if kind == GEOMETRY {
        match ptr(res, at + 0x84)? {
            0 => w.line("Shrunk empty"),
            shrunk => points(w, res, "Shrunk", shrunk, vertices)?,
        }
    }
    let first = if polygons == 0 { 0 } else { need(res, ptr(res, at + 0x8C)?, "a bound's list of polygons")? };
    w.line(format!("Polygons {polygons}"));
    w.open();
    for i in 0..polygons {
        let row = res.bytes(first + i * 32, 32)?;
        w.block(format!("Polygon {i}"), |w| {
            w.line(format!("Material {}", row[0x0C]));
            w.line(format!("Vertices {}", shorts(&row[0x10..0x18])));
            w.line(format!("Siblings {}", shorts(&row[0x18..0x20])));
        });
    }
    w.close();
    w.line(format!("VertexScale {}", vector(res, at + 0x90)?));
    w.line(format!("VertexOffset {}", vector(res, at + 0xA0)?));
    points(w, res, "Vertices", ptr(res, at + 0xB0)?, vertices)?;
    let (materials, count) = (ptr(res, at + 0xD0)?, u64::from(res.u8(at + 0xD8)?));
    w.line(format!("Materials {count}"));
    w.open();
    for i in 0..count {
        w.line(material(res, materials + i * 4)?);
    }
    w.close();
    if kind == CURVED { curved_edges(w, res, at) } else { Ok(()) }
}

fn shorts(bytes: &[u8]) -> String {
    let all = bytes.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b).to_string());
    all.collect::<Vec<_>>().join(" ")
}

fn points(w: &mut Writer, res: &Resource, name: &str, at: u64, count: u64) -> Result<(), ResourceError> {
    let bytes =
        if count == 0 { &[] } else { res.bytes(need(res, at, "a bound's list of vertices")?, count as usize * 6)? };
    w.block(format!("{name} {count}"), |w| bytes.as_chunks::<6>().0.iter().for_each(|v| w.line(shorts(v))));
    Ok(())
}

fn curved_edges(w: &mut Writer, res: &Resource, at: u64) -> Result<(), ResourceError> {
    let (first, count) = (ptr(res, at + 0xE4)?, u64::from(res.u32(at + 0xEC)?));
    w.line(format!("CurvedEdges {count}"));
    w.open();
    for edge in (0..count).map(|i| first + i * 0x30) {
        w.line("edge");
        w.open();
        w.line(format!("unk_V {}", vector(res, edge)?));
        w.line(format!("unk_V2 {}", vector(res, edge + 0x10)?));
        w.line(format!("unk_F {}", num(floats::<1>(res, edge + 0x20)?[0])));
        w.line(format!("Vertices {} {}", res.u32(edge + 0x24)?, res.u32(edge + 0x28)?));
        w.close();
    }
    w.close();
    Ok(())
}
