//! Navigation meshes of GTA V (`.ynv`, `CNavMesh`, one file per area of the map) as XML, and back.
//!
//! Root (368 bytes): flags `0x10`, size of the box `0x60`, vertices `0x70`, corners `0x80`, edges `0x88` (both
//! `0x90` many), areas its polygons lead to `0x94` (count, then 32 numbers), polygons `0x118`, tree of sectors
//! `0x120`, portals `0x128`, links to portals `0x130`; then the numbers of vertices, polygons, of the area, of
//! bytes, points, portals and links to portals.
//!
//! Vertices, corners, edges and polygons are lists in parts of at most 16 KB (48 bytes: count `0x08`, table of
//! parts `0x10`, table of first items `0x18`, number of parts `0x20`).
//!
//! * Vertex (6 bytes): three u16, from one side of the box to the other. Corner (2): a vertex.
//! * Edge (8): two u32, each a place in the list of areas (5 bits), a polygon (14 bits) and 13 bits of flags.
//! * Polygon (48): flags `0x00`, number of corners `0x02` (upper 11 bits), first corner `0x04`, area `0x06`, box
//!   in quarters of a metre `0x18` (i16: lowest and highest x, y, z), flags `0x24`, `0x28`, `0x2C`.
//! * Sector (96): lowest and highest corner (as vectors with a fourth number), the same as six i16 in quarters of
//!   a metre `0x20`, what lies in it `0x2C`, four smaller sectors `0x34`. What lies in it (32): first point,
//!   polygons `0x08` (u16 each, count `0x18`), points `0x10` (count `0x1A`).
//! * Point (8): position like a vertex, angle, type. Portal (28): type, angle, flags (u16), two positions, four
//!   polygons (u16), areas (u32).
//!
//! Values can be changed, but nothing can be added or removed: how the game sorts new polygons into the sectors
//! is not known well enough. So a changed file has its lists where they were, and all else is as before.

use std::ops::Range;

use rage_core::bytes::LeRead;
use rage_resource::{Resource, ResourceError};
use roxmltree::Node as Xml;

use super::path_xml::{Coverage, Fields, bad, child, items};
use crate::xml::Writer;

mod edit;

pub use edit::{check, from_xml};

const ROOT: u64 = Resource::ROOT;
const ROOT_SIZE: usize = 368;
const VERTEX: usize = 6;
const EDGE: usize = 8;
const POLYGON: usize = 48;
const POINT: usize = 8;
const PORTAL: usize = 28;
/// Most areas a mesh leads to: their place in the list has five bits.
const MAX_AREAS: usize = 32;
/// Sectors inside sectors at most; the game's meshes have a few levels.
const MAX_DEPTH: usize = 16;

/// Where the items of a list are: the start of each part in the system segment, and how many items it has.
#[derive(Debug, Clone, Default)]
struct Places {
    size: usize,
    parts: Vec<(usize, usize)>,
}

impl Places {
    fn count(&self) -> usize {
        self.parts.iter().map(|(_, n)| n).sum()
    }

    /// The bytes of every item, in order.
    fn ranges(&self) -> impl Iterator<Item = Range<usize>> + '_ {
        let size = self.size;
        self.parts.iter().flat_map(move |&(at, n)| (0..n).map(move |i| at + i * size..at + (i + 1) * size))
    }
}

/// A sector without smaller ones: its box in quarters of a metre and its points.
#[derive(Debug, Clone)]
struct Leaf {
    cell: [i16; 6],
    points: Range<usize>,
}

/// A mesh: where each part of it lies in the file, which holds nothing else.
#[derive(Debug, Clone)]
struct Mesh {
    min: [f32; 3],
    size: [f32; 3],
    areas: usize,
    vertices: Places,
    corners: Places,
    edges: Places,
    polygons: Places,
    points: Places,
    portals: Places,
    portal_links: Places,
    leaves: Vec<Leaf>,
}

fn vec3(res: &Resource, at: u64) -> Result<[f32; 3], ResourceError> {
    Ok([f32::from_bits(res.u32(at)?), f32::from_bits(res.u32(at + 4)?), f32::from_bits(res.u32(at + 8)?)])
}

/// The place of an address in the system segment.
fn place(at: u64) -> usize {
    (at - ROOT) as usize
}

/// One of the lists in parts, which has to have `count` items.
fn paged(seen: &mut Coverage, at: u64, count: u32, size: usize) -> Result<Places, ResourceError> {
    let head = seen.take(at, 48)?;
    let number = |at: usize| head.u32_at(at).unwrap_or(0);
    let address = |at: usize| u64::from(number(at)) | u64::from(number(at + 4)) << 32;
    let parts = number(0x20) as usize;
    if number(0x08) != count {
        return Err(bad("a list has another number of items than the mesh says"));
    }
    let table = seen.list(address(0x10), parts, 16)?;
    let firsts = seen.list(address(0x18), parts, 4)?;
    let mut out = Places { size, parts: Vec::with_capacity(parts) };
    let mut total = 0;
    for (part, first) in table.as_chunks::<16>().0.iter().zip(firsts.as_chunks::<4>().0) {
        let (at, items) = (u64::from_le_bytes(part[..8].try_into().unwrap_or_default()), part.u32_at(8).unwrap_or(0));
        if u32::from_le_bytes(*first) != total {
            return Err(bad("the parts of a list are not in order"));
        }
        seen.list(at, items as usize, size)?;
        if items > 0 {
            out.parts.push((place(at), items as usize));
        }
        total += items;
    }
    if total != count {
        return Err(bad("the parts of a list do not add up"));
    }
    Ok(out)
}

/// A list in one piece.
fn plain(seen: &mut Coverage, at: u64, count: u32, size: usize) -> Result<Places, ResourceError> {
    seen.list(at, count as usize, size)?;
    let parts = if count == 0 { Vec::new() } else { vec![(place(at), count as usize)] };
    Ok(Places { size, parts })
}

impl Mesh {
    /// Finds everything. A file that holds anything this module does not know is an error.
    fn read(res: &Resource) -> Result<Self, ResourceError> {
        let mut seen = Coverage::new(res);
        seen.take(ROOT, ROOT_SIZE)?;
        seen.pages_info(ROOT)?;
        let count = |at: u64| res.u32(ROOT + at);
        let list = |at: u64| res.u64(ROOT + at);
        let mut mesh = Self {
            min: vec3(res, list(0x120)?)?,
            size: vec3(res, ROOT + 0x60)?,
            areas: count(0x94)? as usize,
            vertices: paged(&mut seen, list(0x70)?, count(0x138)?, VERTEX)?,
            corners: paged(&mut seen, list(0x80)?, count(0x90)?, 2)?,
            edges: paged(&mut seen, list(0x88)?, count(0x90)?, EDGE)?,
            polygons: paged(&mut seen, list(0x118)?, count(0x13C)?, POLYGON)?,
            points: Places { size: POINT, parts: Vec::new() },
            portals: plain(&mut seen, list(0x128)?, count(0x14C)?, PORTAL)?,
            portal_links: plain(&mut seen, list(0x130)?, count(0x150)?, 2)?,
            leaves: Vec::new(),
        };
        if mesh.areas > MAX_AREAS {
            return Err(bad("the mesh leads to more areas than there is room for"));
        }
        mesh.read_sector(res, &mut seen, list(0x120)?, 0)?;
        if mesh.points.count() != count(0x148)? as usize {
            return Err(bad("the points of the sectors do not add up"));
        }
        seen.finish()?;
        mesh.check_corners(res)?;
        Ok(mesh)
    }

    fn read_sector(&mut self, res: &Resource, seen: &mut Coverage, at: u64, depth: usize) -> Result<(), ResourceError> {
        if depth > MAX_DEPTH {
            return Err(bad("sectors nest too deep"));
        }
        let sector = seen.take(at, 96)?;
        if sector[84..].iter().any(|b| *b != 0) {
            return Err(bad("a sector holds something unknown"));
        }
        let inside = res.u64(at + 0x2C)?;
        if inside != 0 {
            let first = self.points.count();
            self.read_contents(res, seen, inside)?;
            let cell = std::array::from_fn(|i| sector.u16_at(0x20 + i * 2).unwrap_or(0).cast_signed());
            self.leaves.push(Leaf { cell, points: first..self.points.count() });
        }
        for i in 0..4 {
            let smaller = res.u64(at + 0x34 + i * 8)?;
            if smaller != 0 {
                self.read_sector(res, seen, smaller, depth + 1)?;
            }
        }
        Ok(())
    }

    /// What lies in a sector.
    fn read_contents(&mut self, res: &Resource, seen: &mut Coverage, at: u64) -> Result<(), ResourceError> {
        seen.take(at, 32)?;
        if res.u32(at + 4)? != 0 || res.u32(at + 0x1C)? != 0 {
            return Err(bad("a sector holds something unknown"));
        }
        if res.u32(at)? as usize != self.points.count() {
            return Err(bad("the points of the sectors are not in order"));
        }
        seen.list(res.u64(at + 0x08)?, res.u16(at + 0x18)?.into(), 2)?;
        let (points, count) = (res.u64(at + 0x10)?, usize::from(res.u16(at + 0x1A)?));
        seen.list(points, count, POINT)?;
        if count > 0 {
            self.points.parts.push((place(points), count));
        }
        Ok(())
    }

    /// Whether the polygons have their corners one after the other, all of them existing vertices.
    fn check_corners(&self, res: &Resource) -> Result<(), ResourceError> {
        let mut first = 0;
        for p in self.polygons.ranges() {
            let p = &res.system[p];
            // The first corner has 16 bits: larger meshes would start over.
            if p.u16_at(4) != Some(first as u16) || p[2] & 31 != 0 || p[8..24].iter().any(|b| *b != 0) {
                return Err(bad("a polygon holds something unknown"));
            }
            first += corner_count(p);
        }
        let vertices = self.vertices.count();
        let exists = |r: Range<usize>| res.system.u16_at(r.start).is_some_and(|v| usize::from(v) < vertices);
        if first != self.corners.count() || !self.corners.ranges().all(exists) {
            return Err(bad("corners that belong to no polygon, or name no vertex"));
        }
        Ok(())
    }

    /// The position whose three u16 are at `at`.
    fn position(&self, data: &[u8], at: usize) -> [f64; 3] {
        std::array::from_fn(|i| {
            let step = f64::from(data.u16_at(at + i * 2).unwrap_or(0));
            f64::from(self.min[i]) + step / 65535.0 * f64::from(self.size[i])
        })
    }

    /// `x="…" y="…" z="…"`, with as many digits as tell the steps of the axis apart.
    fn position_text(&self, data: &[u8], at: usize) -> [String; 3] {
        let position = self.position(data, at);
        std::array::from_fn(|i| {
            let step = f64::from(self.size[i]) / 65535.0;
            let digits = if step > 0.0 { (1.0 - step.log10().floor()).clamp(0.0, 12.0) as usize } else { 3 };
            format!("{:.digits$}", position[i])
        })
    }

    fn to_xml(&self, res: &Resource) -> Result<String, ResourceError> {
        let data = &res.system;
        let mut w = Writer::with_limit(usize::MAX);
        w.open(0, &format!("NavMesh area=\"{}\" flags=\"{}\"", res.u32(ROOT + 0x140)?, res.u32(ROOT + 0x10)?));
        let areas = (0..self.areas as u64).map(|i| Ok(res.u32(ROOT + 0x98 + i * 4)?.to_string()));
        w.text(1, "Areas", &areas.collect::<Result<Vec<_>, ResourceError>>()?.join(" "));
        w.open(1, "Vertices");
        for r in self.vertices.ranges() {
            let [x, y, z] = self.position_text(data, r.start);
            w.empty(2, &format!("Vertex x=\"{x}\" y=\"{y}\" z=\"{z}\""));
        }
        w.close(1, "Vertices");
        self.write_polygons(data, &mut w);
        w.open(1, "Points");
        for r in self.points.ranges() {
            let ([x, y, z], p) = (self.position_text(data, r.start), &data[r]);
            w.empty(2, &format!("Point x=\"{x}\" y=\"{y}\" z=\"{z}\" angle=\"{}\" type=\"{}\"", p[6], p[7]));
        }
        w.close(1, "Points");
        self.write_portals(data, &mut w);
        w.close(0, "NavMesh");
        Ok(w.finish().0)
    }

    fn write_polygons(&self, data: &[u8], w: &mut Writer) {
        let (mut corners, mut edges) = (self.corners.ranges(), self.edges.ranges());
        w.open(1, "Polygons");
        for r in self.polygons.ranges() {
            let p = &data[r];
            let flags = [0x24, 0x28, 0x2C].map(|at| format!("0x{:X}", p.u32_at(at).unwrap_or(0))).join(" ");
            w.open(2, &format!("Polygon flags=\"0x{:X} {flags}\"", p.u16_at(0).unwrap_or(0)));
            for (corner, edge) in corners.by_ref().zip(edges.by_ref()).take(corner_count(p)) {
                let vertex = data.u16_at(corner.start).unwrap_or(0);
                let [a, b] = [0, 4].map(|at| Link::unpack(data.u32_at(edge.start + at).unwrap_or(0)).text());
                w.empty(3, &format!("Corner vertex=\"{vertex}\" to=\"{a}\" also=\"{b}\""));
            }
            w.close(2, "Polygon");
        }
        w.close(1, "Polygons");
    }

    fn write_portals(&self, data: &[u8], w: &mut Writer) {
        w.open(1, "Portals");
        for r in self.portals.ranges() {
            let ([x, y, z], [x2, y2, z2]) =
                (self.position_text(data, r.start + 4), self.position_text(data, r.start + 10));
            let p = &data[r];
            let word = |at: usize| p.u16_at(at).unwrap_or(0);
            let polygons = [16, 18, 20, 22].map(|at| word(at).to_string()).join(" ");
            w.empty(
                2,
                &format!(
                    "Portal type=\"{}\" angle=\"{}\" flags=\"{}\" x=\"{x}\" y=\"{y}\" z=\"{z}\" x2=\"{x2}\" \
                     y2=\"{y2}\" z2=\"{z2}\" polygons=\"{polygons}\" areas=\"0x{:X}\"",
                    p[0],
                    p[1],
                    word(2),
                    p.u32_at(24).unwrap_or(0)
                ),
            );
        }
        w.close(1, "Portals");
        let links: Vec<String> =
            self.portal_links.ranges().map(|r| data.u16_at(r.start).unwrap_or(0).to_string()).collect();
        w.text(1, "PortalLinks", &links.join(" "));
    }
}

fn corner_count(polygon: &[u8]) -> usize {
    usize::from(polygon.u16_at(2).unwrap_or(0) >> 5)
}

/// Where an edge leads: a place in the mesh's list of areas, a polygon there, and flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Link {
    area: u32,
    polygon: u32,
    flags: u32,
}

impl Link {
    fn unpack(v: u32) -> Self {
        Self { area: v & 0x1F, polygon: v >> 5 & 0x3FFF, flags: v >> 19 }
    }

    /// The packed form; `None` if a number is too large.
    fn pack(self) -> Option<u32> {
        let fits = self.area < 1 << 5 && self.polygon < 1 << 14 && self.flags < 1 << 13;
        fits.then_some(self.area | self.polygon << 5 | self.flags << 19)
    }

    fn text(self) -> String {
        format!("{} {} {}", self.area, self.polygon, self.flags)
    }
}

/// The file as XML, and how many polygons it has.
pub fn to_xml(res: &Resource) -> Result<(String, usize), ResourceError> {
    let mesh = Mesh::read(res)?;
    Ok((mesh.to_xml(res)?, mesh.polygons.count()))
}

#[cfg(test)]
mod tests;
