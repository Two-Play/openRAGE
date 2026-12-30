//! Dictionaries of collision bounds (`.ybd`) of GTA V: their shapes, and as XML in which the materials of simple
//! shapes can be changed.
//!
//! The dictionary: hashes of the names `0x20`, addresses of the bounds `0x30`, each with its count behind. The bounds
//! are those of a `.ybn` ([`super::ybn`]). GTA V has one such file it still uses ([`VERSION`]) and three that were
//! left in an archive in older versions. One of them ([`OLDER`]) has a shorter geometry; it is read only if every
//! triangle has the area the file says, which it would not at other places.

use rage_resource::{Resource, ResourceError};

use super::ybn::{self, GeometryHeader, Shape, Stats, kind};
use crate::drawable::Drawable;
use crate::geometry::{cross, sub};
use crate::math;
use crate::sheet::{Number, Sheet, Table};
use crate::world::path_xml::bad;

/// Resource version of the file the game uses.
pub const VERSION: u32 = 43;
/// The version before, of two of the files left over.
pub const OLDER: u32 = 42;
/// Most bounds in each other.
const DEPTH: usize = 8;

/// The hash of the name and the address of every bound.
fn entries(res: &Resource) -> Result<Vec<(u32, u64)>, ResourceError> {
    if !matches!(res.version, VERSION | OLDER) {
        return Err(bad(format!("a collision dictionary of version {} is not known", res.version)));
    }
    let root = Resource::ROOT;
    let list = |at: u64| Ok::<_, ResourceError>((res.u64(root + at)?, u64::from(res.u16(root + at + 8)?)));
    let ((names, count), (bounds, others)) = (list(0x20)?, list(0x30)?);
    if count != others {
        return Err(bad("the collisions and their names differ in number"));
    }
    (0..count).map(|i| Ok((res.u32(names + i * 4)?, res.u64(bounds + i * 8)?))).collect()
}

/// The addresses of the bounds in the composite at `at`.
fn children(res: &Resource, at: u64) -> Result<Vec<u64>, ResourceError> {
    let list = res.u64(at + 0x70)?;
    let all: Result<Vec<u64>, _> = (0..u64::from(res.u16(at + 0xA0)?)).map(|i| res.u64(list + i * 8)).collect();
    Ok(all?.into_iter().filter(|child| *child != 0).collect())
}

fn vertex(p: &[u8; 16], at: usize) -> u16 {
    u16::from_le_bytes([p[at], p[at + 1]]) & 0x7FFF
}

/// Checks that the geometries in the bound at `at` are laid out as in [`OLDER`]: every triangle has to have its
/// vertices, and the area that is stored with it.
fn check_older(res: &Resource, at: u64, depth: usize) -> Result<(), ResourceError> {
    if depth > DEPTH {
        return Err(bad("bounds nested too deeply"));
    }
    match res.u8(at + 0x10)? {
        kind::COMPOSITE => children(res, at)?.into_iter().try_for_each(|child| check_older(res, child, depth + 1)),
        kind::GEOMETRY | kind::BVH => {
            let header = GeometryHeader::read(res, at, true)?.checked()?;
            let verts = header.vertices(res)?;
            let (polygons, _) = header.polygons(res)?;
            let shape = Shape { verts: &verts, m: &math::IDENTITY };
            let fits = |p: &[u8; 16]| {
                let [Some(a), Some(b), Some(c)] = [4, 6, 8].map(|o| shape.vert_at(p, o)) else { return false };
                let normal = cross(sub(b, a), sub(c, a));
                let area = normal.iter().map(|v| v * v).sum::<f32>().sqrt() / 2.0;
                (area - ybn::f32_in(p, 0)).abs() <= 0.02 * area + 0.001
            };
            let all = polygons.as_chunks::<16>().0.iter().all(|p| p[0] & 7 != 0 || fits(p));
            if all && !verts.is_empty() { Ok(()) } else { Err(bad("a geometry of another, unknown layout")) }
        }
        _ => Ok(()),
    }
}

/// The bounds with the hashes of their names, as drawables.
pub fn parse(res: &Resource) -> Result<Vec<(u32, Drawable, Stats)>, ResourceError> {
    let older = res.version == OLDER;
    let mut out = Vec::new();
    for (name, at) in entries(res)? {
        if older {
            check_older(res, at, 0)?;
        }
        let (drawable, stats) = ybn::parse_layout(res, at, older)?;
        out.push((name, drawable, stats));
    }
    Ok(out)
}

/// The name of a type of bound.
fn type_name(raw: u8) -> String {
    match raw {
        kind::SPHERE => "Sphere",
        kind::CAPSULE => "Capsule",
        kind::BOX => "Box",
        kind::GEOMETRY => "Geometry",
        kind::BVH => "GeometryBVH",
        kind::COMPOSITE => "Composite",
        kind::DISC => "Disc",
        kind::CYLINDER => "Cylinder",
        other => return format!("Unknown{other}"),
    }
    .to_owned()
}

/// Adds what is in the bound at `at` to the element that is open; gives how many shapes that are.
fn describe(res: &Resource, sheet: &mut Sheet, at: u64, depth: usize) -> Result<usize, ResourceError> {
    if depth > DEPTH {
        return Err(bad("bounds nested too deeply"));
    }
    let raw = res.u8(at + 0x10)?;
    let numbers = Number::F32;
    sheet.item("Size").shown("min", numbers, at + 0x30, 3)?.shown("max", numbers, at + 0x20, 3)?.shown(
        "margin",
        numbers,
        at + 0x2C,
        1,
    )?;
    sheet.item("Sphere").shown("centre", numbers, at + 0x50, 3)?.shown("radius", numbers, at + 0x14, 1)?;
    sheet.item("Mass").shown("centre", numbers, at + 0x40, 3)?.shown("volume", numbers, at + 0x6C, 1)?.shown(
        "inertia",
        numbers,
        at + 0x60,
        3,
    )?;
    match raw {
        kind::COMPOSITE => {
            let (list, transforms) = (res.u64(at + 0x70)?, res.u64(at + 0x78)?);
            let mut shapes = 0;
            for i in 0..u64::from(res.u16(at + 0xA0)?) {
                let child = res.u64(list + i * 8)?;
                if child == 0 {
                    continue;
                }
                let m = ybn::child_transform(res, transforms, i)?;
                let mut item = sheet.item("Bound");
                item.fixed("type", type_name(res.u8(child + 0x10)?)).fixed("transform", words(m.iter()));
                shapes += sheet.inside(|sheet| describe(res, sheet, child, depth + 1))?;
            }
            Ok(shapes)
        }
        kind::GEOMETRY | kind::BVH => geometry(res, sheet, at),
        _ => {
            sheet
                .item("Material")
                .number("type", Number::U8, at + 0x4C)?
                .number("procedural", Number::U8, at + 0x4D)?
                .number("roomAndPeds", Number::U8, at + 0x4E)?
                .number("flags", Number::U8, at + 0x4F)?
                .number("polygonFlags", Number::U8, at + 0x5C)?
                .number("colour", Number::U8, at + 0x5D)?;
            Ok(1)
        }
    }
}

fn words<T: ToString>(values: impl Iterator<Item = T>) -> String {
    values.map(|v| v.to_string()).collect::<Vec<_>>().join(" ")
}

/// The materials, vertices and polygons of a geometry, to be read only: a tree over them is stored with them.
fn geometry(res: &Resource, sheet: &mut Sheet, at: u64) -> Result<usize, ResourceError> {
    let header = GeometryHeader::read(res, at, res.version == OLDER)?.checked()?;
    let (polygons, materials) = header.polygons(res)?;
    for kind in header.material_types(res) {
        sheet.item("PolygonMaterial").fixed("type", kind);
    }
    for [x, y, z] in header.vertices(res)? {
        sheet.item("Vertex").fixed("x", x).fixed("y", y).fixed("z", z);
    }
    let polygons = polygons.as_chunks::<16>().0;
    for (i, p) in polygons.iter().enumerate() {
        let (name, vertices, radius): (_, &[usize], _) = match p[0] & 7 {
            0 => ("Triangle", &[4, 6, 8], false),
            1 => ("SphereAt", &[2], true),
            2 => ("Capsule", &[2, 8], true),
            3 => ("Box", &[4, 6, 8, 10], false),
            4 => ("Cylinder", &[2, 8], true),
            other => return Err(bad(format!("a polygon of the unknown type {other}"))),
        };
        let mut item = sheet.item(name);
        item.fixed("material", materials.get(i).copied().unwrap_or(0))
            .fixed("vertices", words(vertices.iter().map(|o| vertex(p, *o))));
        if radius {
            item.fixed("radius", ybn::f32_in(p, 4));
        }
    }
    Ok(polygons.len())
}

/// A dictionary as XML.
pub struct Collisions;

impl Table for Collisions {
    const ELEMENT: &'static str = "CollisionDictionary";

    fn describe<'a>(res: &'a Resource, sheet: &mut Sheet<'a>) -> Result<usize, ResourceError> {
        let entries = entries(res)?;
        sheet.item(Self::ELEMENT).fixed("version", res.version);
        sheet.inside(|sheet| {
            let mut shapes = 0;
            for (name, at) in entries {
                if res.version == OLDER {
                    check_older(res, at, 0)?;
                }
                sheet.item("Bound").fixed("name", format!("0x{name:08X}")).fixed("type", type_name(res.u8(at + 0x10)?));
                shapes += sheet.inside(|sheet| describe(res, sheet, at, 0))?;
            }
            Ok(shapes)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::{Change, Kind, plain};

    /// A dictionary of a box, a composite of a sphere and a geometry of two triangles in the layout of `version`.
    pub fn file(version: u32) -> Resource {
        let mut system = vec![0; 0x1000];
        let mut put = |at: usize, bytes: &[u8]| system[at..at + bytes.len()].copy_from_slice(bytes);
        let floats = |values: &[f32]| values.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
        let address = |at: usize| (Resource::ROOT + at as u64).to_le_bytes();
        let (cube, group, ball, mesh) = (0x100, 0x200, 0x300, 0x400);
        for (at, to) in [(0x20, 0x80), (0x30, 0x90), (0x90, cube), (0x98, group), (0xA0, mesh)] {
            put(at, &address(to));
        }
        put(0x28, &[3]);
        put(0x38, &[3]);
        put(0x80, &[7, 0, 0, 0, 8, 0, 0, 0, 9, 0, 0, 0]);
        put(cube + 0x10, &[kind::BOX]);
        put(cube + 0x20, &floats(&[1.0, 2.0, 3.0, 0.04, -1.0, -2.0, -3.0]));
        put(cube + 0x4C, &[56]);
        put(group + 0x10, &[kind::COMPOSITE]);
        put(group + 0x70, &address(0x2C0));
        put(group + 0xA0, &[1]);
        put(0x2C0, &address(ball));
        put(ball + 0x10, &[kind::SPHERE]);
        put(ball + 0x14, &floats(&[0.5]));
        let older = usize::from(version == OLDER);
        put(mesh + 0x10, &[kind::BVH]);
        put(mesh + 0x88, &address(0x600));
        put(mesh + 0x90, &floats(&[0.5; 3]));
        put(mesh + 0xB0, &address(0x700));
        put(mesh + 0xD0 - 8 * older, &[4, 0, 0, 0, 2]);
        put(mesh + 0xF0 - 16 * older, &address(0x740));
        put(mesh + 0x118 - 16 * older, &address(0x760));
        put(mesh + 0x120 - 16 * older, &[2]);
        // A square of 2 m: two triangles of 2 m².
        for (i, corners) in [[0u16, 1, 2], [0, 2, 3]].iter().enumerate() {
            put(0x600 + i * 16, &floats(&[2.0]));
            put(0x604 + i * 16, &corners.iter().flat_map(|c| c.to_le_bytes()).collect::<Vec<u8>>());
        }
        let square = [[0i16, 0, 0], [4, 0, 0], [4, 4, 0], [0, 4, 0]];
        put(0x700, &square.iter().flatten().flat_map(|c| c.to_le_bytes()).collect::<Vec<u8>>());
        put(0x740, &[11, 0, 0, 0, 0, 0, 0, 0, 12]);
        put(0x760, &[0, 1]);
        Resource { version, system, graphics: Vec::new() }
    }

    #[test]
    fn shapes_of_both_layouts_are_read() {
        for version in [VERSION, OLDER] {
            let bounds = parse(&file(version)).unwrap();
            assert_eq!(bounds.iter().map(|b| b.0).collect::<Vec<_>>(), [7, 8, 9]);
            assert_eq!((bounds[0].1.bounds_min, bounds[0].1.bounds_max), ([-1.0, -2.0, -3.0], [1.0, 2.0, 3.0]));
            assert_eq!((bounds[0].2.materials.as_slice(), bounds[1].2.bounds), (&[56][..], 2));
            assert_eq!((bounds[2].2.triangles, bounds[2].2.materials.as_slice()), (2, &[11, 12][..]));
            assert_eq!(bounds[2].1.bounds_max, [2.0, 2.0, 0.0]);
        }
    }

    #[test]
    fn only_a_layout_that_is_proven_is_read() {
        let mut other = file(VERSION);
        other.version = OLDER;
        assert!(parse(&other).is_err() && Kind::Collisions.to_xml(&other).is_err());
        let mut area = file(OLDER);
        area.system[0x600..0x604].copy_from_slice(&3.0f32.to_le_bytes());
        assert!(parse(&area).unwrap_err().to_string().contains("unknown layout"));
        other.version = 40;
        assert!(parse(&other).unwrap_err().to_string().contains("version 40"));
        let mut endless = file(VERSION);
        endless.system[0x2C0..0x2C8].copy_from_slice(&(Resource::ROOT + 0x200).to_le_bytes());
        assert!(parse(&endless).is_err() && Kind::Collisions.to_xml(&endless).is_err());
    }

    #[test]
    fn materials_of_simple_shapes_change_and_all_else_is_refused() {
        for version in [VERSION, OLDER] {
            let res = file(version);
            assert_eq!(Kind::Collisions.check(&res, plain).unwrap(), 4);
            let (xml, _) = Kind::Collisions.to_xml(&res).unwrap();
            assert!(xml.contains("<Triangle material=\"1\" vertices=\"0 2 3\" />"), "{xml}");
            let new = Kind::Collisions.from_xml(&res, &xml.replacen("type=\"56\"", "type=\"57\"", 1)).unwrap();
            let Some(Change::Numbers(new)) = new else { panic!("{xml}") };
            let changed: Vec<usize> = (0..res.system.len()).filter(|i| new.system[*i] != res.system[*i]).collect();
            assert_eq!((changed, new.system[0x14C]), (vec![0x14C], 57));
            for (old, other) in [
                ("max=\"1 2 3\"", "max=\"1 2 4\""),
                ("vertices=\"0 2 3\"", "vertices=\"0 2 1\""),
                ("0x00000007", "0x00000006"),
            ] {
                assert!(xml.contains(old), "{old} in {xml}");
                assert!(Kind::Collisions.from_xml(&res, &xml.replacen(old, other, 1)).is_err(), "{old}");
            }
        }
    }
}
