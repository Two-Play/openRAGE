//! GTA V collisions from XML, in the form other tools for the game use for a `.ybn.xml`: `<BoundsFile>` with a
//! `<Bounds type="Composite">`, whose `<Children>` are an `<Item type="GeometryBVH">` each.
//!
//! An item has `Margin`, `Volume`, `Inertia`, its flags in the composite (`CompositeFlags1`: what it is,
//! `CompositeFlags2`: what it collides with), `Materials`, `Vertices` (from `GeometryCenter`), their
//! `VertexColours` and `Polygons`. Boxes, spheres and hierarchies follow from these and are not read.

use rage_resource::ResourceError;
use roxmltree::{Document, Node};

use super::super::layers::{Primitive, PrimitiveKind};
use super::super::xml::{child_text, children_named, point};
use super::super::{CollisionMesh, bad};
use super::{CollisionBound, CollisionMaterial, check};

/// The flags of a bound in a composite, by bit.
pub(super) const TYPE_FLAGS: [&str; 32] = [
    "UNKNOWN",
    "MAP_WEAPON",
    "MAP_DYNAMIC",
    "MAP_ANIMAL",
    "MAP_COVER",
    "MAP_VEHICLE",
    "VEHICLE_NOT_BVH",
    "VEHICLE_BVH",
    "VEHICLE_BOX",
    "PED",
    "RAGDOLL",
    "ANIMAL",
    "ANIMAL_RAGDOLL",
    "OBJECT",
    "OBJECT_ENV_CLOTH",
    "PLANT",
    "PROJECTILE",
    "EXPLOSION",
    "PICKUP",
    "FOLIAGE",
    "FORKLIFT_FORKS",
    "TEST_WEAPON",
    "TEST_CAMERA",
    "TEST_AI",
    "TEST_SCRIPT",
    "TEST_VEHICLE_WHEEL",
    "GLASS",
    "MAP_RIVER",
    "SMOKE",
    "UNSMASHED",
    "MAP_STAIRS",
    "MAP_DEEP_SURFACE",
];

/// The flags of a material, by bit.
pub(super) const MATERIAL_FLAGS: [&str; 16] = [
    "FLAG_STAIRS",
    "FLAG_NOT_CLIMBABLE",
    "FLAG_SEE_THROUGH",
    "FLAG_SHOOT_THROUGH",
    "FLAG_NOT_COVER",
    "FLAG_WALKABLE_PATH",
    "FLAG_NO_CAM_COLLISION",
    "FLAG_SHOOT_THROUGH_FX",
    "FLAG_NO_DECAL",
    "FLAG_NO_NAVMESH",
    "FLAG_NO_RAGDOLL",
    "FLAG_VEHICLE_WHEEL",
    "FLAG_NO_PTFX",
    "FLAG_TOO_STEEP_FOR_PLAYER",
    "FLAG_NO_NETWORK_SPAWN",
    "FLAG_NO_CAM_COLLISION_ALLOW_CLIPPING",
];

/// The bounds of a `.ybn.xml`.
pub fn bounds_from_xml(text: &str) -> Result<Vec<CollisionBound>, ResourceError> {
    let doc = Document::parse(text.trim_start_matches('\u{feff}'))
        .map_err(|e| bad(format!("the XML does not parse: {e}")))?;
    let root = doc.root_element();
    if root.tag_name().name() != "BoundsFile" {
        return Err(bad(format!("the XML is a <{}>, not a <BoundsFile> collision", root.tag_name().name())));
    }
    let bounds = children_named(root, "Bounds").next().ok_or_else(|| bad("the XML has no <Bounds>"))?;
    if bounds.attribute("type") != Some("Composite") {
        let kind = bounds.attribute("type").unwrap_or("?");
        return Err(bad(format!("a collision of type {kind} cannot be read (Composite can)")));
    }
    let items = children_named(bounds, "Children").flat_map(|c| children_named(c, "Item"));
    let out: Vec<CollisionBound> = items
        .enumerate()
        .map(|(i, item)| {
            let read = bound(item).and_then(|b| check(&b).map_err(|e| e.to_string()).map(|()| b));
            read.map_err(|e| bad(format!("bound {i}: {e}")))
        })
        .collect::<Result<_, _>>()?;
    if out.is_empty() {
        return Err(bad("the XML has no bounds"));
    }
    Ok(out)
}

fn bound(item: Node) -> Result<CollisionBound, String> {
    let kind = item.attribute("type").unwrap_or("?");
    if kind != "GeometryBVH" {
        return Err(format!(
            "it is a {kind}; only meshes (GeometryBVH) can be written, with boxes, spheres, capsules and cylinders among their polygons"
        ));
    }
    if is_moved(item)? {
        return Err("it is moved by its CompositeTransform; move its vertices instead".into());
    }
    let mut out = CollisionBound {
        type_flags: flags(child_text(item, "CompositeFlags1"), &TYPE_FLAGS)?,
        include_flags: flags(child_text(item, "CompositeFlags2"), &TYPE_FLAGS)?,
        materials: children_named(item, "Materials")
            .flat_map(|m| children_named(m, "Item"))
            .map(material)
            .collect::<Result<_, _>>()?,
        vertex_colours: colours(item, "VertexColours")?,
        material_colours: colours(item, "MaterialColours")?,
        margin: child_number(item, "Margin", 0.0)?,
        volume: child_number(item, "Volume", 1.0)?,
        inertia: if children_named(item, "Inertia").next().is_some() { point(item, "Inertia")? } else { [1.0; 3] },
        ..Default::default()
    };
    let centre = point(item, "GeometryCenter")?;
    out.mesh = CollisionMesh { positions: vertices(child_text(item, "Vertices"), centre)?, ..Default::default() };
    let polygons = children_named(item, "Polygons").flat_map(|p| p.children().filter(Node::is_element));
    for (i, p) in polygons.enumerate() {
        polygon(p, &mut out).map_err(|e| format!("polygon {i}: {e}"))?;
    }
    Ok(out)
}

/// Whether the bound's transform (four rows of four) is another than the identity.
fn is_moved(item: Node) -> Result<bool, String> {
    let text = child_text(item, "CompositeTransform");
    if text.is_empty() {
        return Ok(false);
    }
    let values: Option<Vec<f32>> = split(text).map(|w| w.parse().ok()).collect();
    let values = values.filter(|v| v.len() == 16).ok_or("CompositeTransform is not 16 numbers")?;
    // The fourth column holds other data.
    Ok((0..16).filter(|k| k % 4 != 3).any(|k| values[k] != f32::from(k % 5 == 0)))
}

fn split(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| c == ',' || c.is_whitespace()).filter(|w| !w.is_empty())
}

/// A list of flag names, numbers or both; `names` are the bits from the lowest.
fn flags(text: &str, names: &[&str]) -> Result<u32, String> {
    let max = u32::MAX >> (32 - names.len());
    split(text).filter(|w| *w != "NONE").try_fold(0, |all, word| {
        let bit = names.iter().position(|n| *n == word).map(|bit| 1 << bit);
        let value = bit.or_else(|| word.parse().ok()).filter(|v| *v <= max);
        value.map(|v| all | v).ok_or_else(|| format!("unknown flag {word}"))
    })
}

/// The number in the `value` of a child (`missing` without it).
fn child_number<T: std::str::FromStr>(n: Node, name: &'static str, missing: T) -> Result<T, String> {
    match children_named(n, name).next().and_then(|c| c.attribute("value")) {
        Some(v) => v.trim().parse().map_err(|_| format!("{name} {v} is not a number it can have")),
        None => Ok(missing),
    }
}

fn material(m: Node) -> Result<CollisionMaterial, String> {
    let (room, ped_density) = (child_number(m, "RoomID", 0)?, child_number(m, "PedDensity", 0)?);
    if room > 31 || ped_density > 7 {
        return Err(format!("a material has room {room} (0 to 31) and ped density {ped_density} (0 to 7)"));
    }
    Ok(CollisionMaterial {
        kind: child_number(m, "Type", 0)?,
        procedural: child_number(m, "ProceduralID", 0)?,
        room,
        ped_density,
        flags: flags(child_text(m, "Flags"), &MATERIAL_FLAGS)? as u16,
        colour: child_number(m, "MaterialColourIndex", 0)?,
        unknown: child_number(m, "Unk", 0)?,
    })
}

/// The numbers of each line of `text`, `N` in each.
fn rows<T: std::str::FromStr + Copy, const N: usize>(text: &str, what: &str) -> Result<Vec<[T; N]>, String> {
    let lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    lines
        .enumerate()
        .map(|(i, l)| {
            let numbers: Option<Vec<T>> = split(l).map(|w| w.parse().ok()).collect();
            let row = numbers.and_then(|n| <[T; N]>::try_from(n).ok());
            row.ok_or_else(|| format!("{what} {i} (`{l}`) is not {N} numbers"))
        })
        .collect()
}

fn vertices(text: &str, centre: [f32; 3]) -> Result<Vec<[f32; 3]>, String> {
    let rows = rows::<f32, 3>(text, "vertex")?;
    Ok(rows.into_iter().map(|v| std::array::from_fn(|k| v[k] + centre[k])).collect())
}

fn colours(item: Node, name: &'static str) -> Result<Vec<[u8; 4]>, String> {
    rows(child_text(item, name), name)
}

/// The number in an attribute of a polygon.
fn attribute<T: std::str::FromStr>(p: Node, name: &str) -> Result<T, String> {
    let text = p.attribute(name).ok_or_else(|| format!("it has no {name}"))?;
    text.trim().parse().map_err(|_| format!("{name} {text} is not a number it can have"))
}

fn polygon(p: Node, out: &mut CollisionBound) -> Result<(), String> {
    let name = p.tag_name().name();
    let material = attribute(p, "m")?;
    if name == "Triangle" {
        for corner in ["v1", "v2", "v3"] {
            out.mesh.indices.push(attribute(p, corner)?);
        }
        let flag = |f: &str| p.attribute(f).is_some_and(|v| v.trim() != "0");
        out.corner_flags.push([flag("f1"), flag("f2"), flag("f3")]);
        out.mesh.materials.push(Some(material));
        return Ok(());
    }
    let kind = PrimitiveKind::ALL.into_iter().find(|k| format!("{k:?}") == name);
    let kind = kind.ok_or_else(|| format!("{name} is not Triangle, Sphere, Capsule, Box or Cylinder"))?;
    let names: &[&str] = match kind {
        PrimitiveKind::Sphere => &["v"],
        PrimitiveKind::Box => &["v1", "v2", "v3", "v4"],
        _ => &["v1", "v2"],
    };
    let mut vertices = [0; 4];
    for (v, name) in vertices.iter_mut().zip(names) {
        *v = attribute(p, name)?;
    }
    let radius = if kind == PrimitiveKind::Box { 0.0 } else { attribute(p, "radius")? };
    if radius < 0.0 {
        return Err(format!("its radius is {radius}"));
    }
    out.primitives.push(Primitive { kind, vertices, radius, material });
    Ok(())
}
