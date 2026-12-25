//! Collision layers from XML: the text a Red Dead Redemption 2 modelling tool exports for a collision file
//! (`<RDR2Bounds type="Composite">` with an `<Item type="GeometryBVH">` per layer).
//!
//! An item has its box (`BoxMin`, `BoxMax`), `TypeFlags` and `IncludeFlags`, `Materials` (a name, room, procedural
//! id, ped density, flags per entry), `Vertices` (one `x, y, z` line each, relative to the centre of the box) and
//! `Polygons` (one `Tri material a b c` line each).

use rage_resource::ResourceError;
use roxmltree::{Document, Node};

use super::layers::{BoundMaterial, FlagSet, Layer, material_hash, parse_flags};
use super::{CollisionMesh, bad};

/// The layers of a collision XML file.
pub fn layers_from_xml(text: &str) -> Result<Vec<Layer>, ResourceError> {
    let doc = Document::parse(text.trim_start_matches('\u{feff}'))
        .map_err(|e| bad(format!("the XML does not parse: {e}")))?;
    let root = doc.root_element();
    if root.tag_name().name() != "RDR2Bounds" {
        return Err(bad(format!("the XML is a <{}>, not an <RDR2Bounds> collision", root.tag_name().name())));
    }
    let items: Vec<Node> = match root.attribute("type") {
        Some("Composite") => {
            children_named(root, "Bounds").flat_map(|b| b.children().filter(Node::is_element)).collect()
        }
        Some("GeometryBVH") => vec![root],
        other => {
            return Err(bad(format!(
                "a collision of type {} cannot be read (Composite or GeometryBVH can)",
                other.unwrap_or("?")
            )));
        }
    };
    if items.is_empty() {
        return Err(bad("the XML has no bounds"));
    }
    items.into_iter().enumerate().map(|(i, item)| layer(item).map_err(|e| bad(format!("bound {i}: {e}")))).collect()
}

fn children_named<'a, 'b>(n: Node<'a, 'b>, name: &'static str) -> impl Iterator<Item = Node<'a, 'b>> {
    n.children().filter(move |c| c.is_element() && c.tag_name().name() == name)
}

fn child_text<'a>(n: Node<'a, '_>, name: &'static str) -> &'a str {
    children_named(n, name).next().and_then(|c| c.text()).unwrap_or("").trim()
}

/// The number in the `value` attribute of a child (0 without it).
fn child_value(n: Node, name: &'static str) -> Result<u32, String> {
    let Some(c) = children_named(n, name).next() else { return Ok(0) };
    let v = c.attribute("value").unwrap_or("0");
    v.trim().parse::<u32>().map_err(|_| format!("{name} {v} is not a number"))
}

fn layer(item: Node) -> Result<Layer, String> {
    let kind = item.attribute("type").unwrap_or("GeometryBVH");
    if kind != "GeometryBVH" {
        return Err(format!("it is a {kind}; only triangle meshes (GeometryBVH) can be written"));
    }
    let type_flags = parse_flags(child_text(item, "TypeFlags"), FlagSet::Type)?;
    let include_flags = parse_flags(child_text(item, "IncludeFlags"), FlagSet::Include)?;
    let materials = children_named(item, "Materials")
        .flat_map(|m| children_named(m, "Item"))
        .map(material)
        .collect::<Result<Vec<_>, _>>()?;
    let centre = centre(item)?;
    let positions = vertices(child_text(item, "Vertices"), centre)?;
    let (indices, tri_materials) = polygons(child_text(item, "Polygons"), positions.len(), materials.len())?;
    let mesh = CollisionMesh { positions, indices, materials: tri_materials };
    Ok(Layer { type_flags, include_flags, mesh, materials })
}

fn point(n: Node, name: &'static str) -> Result<[f32; 3], String> {
    let c = children_named(n, name).next().ok_or_else(|| format!("no {name}"))?;
    let at =
        |a: &str| c.attribute(a).and_then(|v| v.trim().parse::<f32>().ok()).ok_or_else(|| format!("{name} has no {a}"));
    Ok([at("x")?, at("y")?, at("z")?])
}

/// The centre of the box: what the vertices are relative to.
fn centre(item: Node) -> Result<[f32; 3], String> {
    let (min, max) = (point(item, "BoxMin")?, point(item, "BoxMax")?);
    Ok(std::array::from_fn(|k| (min[k] + max[k]) / 2.0))
}

fn material(m: Node) -> Result<BoundMaterial, String> {
    let name = child_text(m, "Name");
    // A name the tool could not resolve is written as its hash, a number.
    let hash = match name.parse::<u16>() {
        Ok(h) if !name.is_empty() => h,
        _ => material_hash(name),
    };
    let byte = |n: &'static str, max: u32| {
        child_value(m, n).and_then(|v| {
            u8::try_from(v).ok().filter(|&b| u32::from(b) <= max).ok_or(format!("{n} {v} is out of range"))
        })
    };
    Ok(BoundMaterial {
        hash,
        procedural: byte("ProcID", 255)?,
        room: byte("RoomID", 31)?,
        ped_density: byte("PedDens", 7)?,
        flags: u16::try_from(parse_flags(child_text(m, "Flags"), FlagSet::Material)?)
            .map_err(|_| "Flags are more than 16 bits")?,
        unknown: u16::try_from(child_value(m, "Unk")?).map_err(|_| "Unk is more than 16 bits")?,
    })
}

/// The vertices (`x, y, z` per line), moved from the box's centre to where they are.
fn vertices(text: &str, centre: [f32; 3]) -> Result<Vec<[f32; 3]>, String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .enumerate()
        .map(|(i, l)| {
            let v: Option<Vec<f32>> = l.split([',', ' ']).filter(|w| !w.is_empty()).map(|w| w.parse().ok()).collect();
            let Some([x, y, z]) = v.as_deref().and_then(|v| <[f32; 3]>::try_from(v).ok()) else {
                return Err(format!("vertex {i} (`{l}`) is not three numbers"));
            };
            Ok([x + centre[0], y + centre[1], z + centre[2]])
        })
        .collect()
}

/// The numbers of a `Tri material a b c` line, or what is wrong with it.
fn triangle(line: &str, i: usize) -> Result<(u32, [u32; 3]), String> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let ["Tri", m, a, b, c] = words[..] else {
        let kind = words.first().copied().unwrap_or("");
        return Err(format!(
            "polygon {i} (`{line}`): only triangles (`Tri material a b c`) can be written, not {kind}"
        ));
    };
    let num = |w: &str| w.parse::<u32>().map_err(|_| format!("polygon {i} (`{line}`) has a number that is not one"));
    Ok((num(m)?, [num(a)?, num(b)?, num(c)?]))
}

/// The triangle corners and each triangle's material index.
fn polygons(text: &str, vertices: usize, materials: usize) -> Result<(Vec<u32>, Vec<Option<u8>>), String> {
    let (mut indices, mut mats) = (Vec::new(), Vec::new());
    for (i, line) in text.lines().map(str::trim).filter(|l| !l.is_empty()).enumerate() {
        let (m, corners) = triangle(line, i)?;
        let in_range = corners.iter().all(|&v| (v as usize) < vertices)
            && m <= 254
            && (materials == 0 || (m as usize) < materials);
        if !in_range {
            return Err(format!("polygon {i} (`{line}`) points at a vertex or a material the bound does not have"));
        }
        indices.extend(corners);
        mats.push(Some(m as u8));
    }
    Ok((indices, mats))
}

#[cfg(test)]
mod tests;
