//! Collision layers from XML: the text a Red Dead Redemption 2 modelling tool exports for a collision file
//! (`<RDR2Bounds type="Composite">` with an `<Item type="GeometryBVH">` per layer).
//!
//! An item has its box (`BoxMin`, `BoxMax`), `TypeFlags` and `IncludeFlags`, `Materials` (a name, room, procedural
//! id, ped density, flags per entry), `Vertices` (one `x, y, z` line each, relative to the centre of the box) and
//! `Polygons` (one line each: `Tri material a b c`, `Sph material centre radius`, `Cap material a b radius`,
//! `Cyl material a b radius`, `Box material a b c d`). `Margin` is kept too.

use rage_resource::ResourceError;
use roxmltree::{Document, Node};

use super::layers::{BoundMaterial, FlagSet, Layer, Primitive, PrimitiveKind, material_hash, parse_flags};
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
    items
        .into_iter()
        .enumerate()
        .map(|(i, item)| unmoved(item).and_then(layer).map_err(|e| bad(format!("bound {i}: {e}"))))
        .collect()
}

/// The layers of a collision file are not moved: a transform would be lost.
fn unmoved<'a, 'b>(item: Node<'a, 'b>) -> Result<Node<'a, 'b>, String> {
    match transform(item)? {
        None => Ok(item),
        Some(_) => Err("a layer with a Transform cannot be written into a collision file".into()),
    }
}

/// The `<Transform>` of a bound (four rows of four, the last the translation; the fourth column is not used),
/// `None` without one or if it moves nothing.
pub(super) fn transform(item: Node) -> Result<Option<[[f32; 3]; 4]>, String> {
    if children_named(item, "Transform").next().is_none() {
        return Ok(None);
    }
    let text = child_text(item, "Transform");
    let values: Option<Vec<f32>> =
        text.split_whitespace().map(|w| w.parse::<f32>().ok().filter(|v| v.is_finite())).collect();
    let values = values.filter(|v| v.len() == 16).ok_or("Transform is not 16 numbers")?;
    let rows: [[f32; 3]; 4] = std::array::from_fn(|r| std::array::from_fn(|k| values[r * 4 + k]));
    let identity = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0; 3]];
    Ok((rows != identity).then_some(rows))
}

pub(super) fn children_named<'a, 'b>(n: Node<'a, 'b>, name: &'static str) -> impl Iterator<Item = Node<'a, 'b>> {
    n.children().filter(move |c| c.is_element() && c.tag_name().name() == name)
}

pub(super) fn child_text<'a>(n: Node<'a, '_>, name: &'static str) -> &'a str {
    children_named(n, name).next().and_then(|c| c.text()).unwrap_or("").trim()
}

/// The number in the `value` attribute of a child (0 without it).
fn child_value(n: Node, name: &'static str) -> Result<u32, String> {
    let Some(c) = children_named(n, name).next() else { return Ok(0) };
    let v = c.attribute("value").unwrap_or("0");
    v.trim().parse::<u32>().map_err(|_| format!("{name} {v} is not a number"))
}

pub(crate) fn layer(item: Node) -> Result<Layer, String> {
    let kind = item.attribute("type").unwrap_or("GeometryBVH");
    if kind != "GeometryBVH" {
        return Err(format!("it is a {kind}; only meshes (GeometryBVH) can be written"));
    }
    let type_flags = parse_flags(child_text(item, "TypeFlags"), FlagSet::Type)?;
    let include_flags = parse_flags(child_text(item, "IncludeFlags"), FlagSet::Include)?;
    let materials = children_named(item, "Materials")
        .flat_map(|m| children_named(m, "Item"))
        .map(material)
        .collect::<Result<Vec<_>, _>>()?;
    let centre = centre(item)?;
    let positions = vertices(child_text(item, "Vertices"), centre)?;
    let (indices, tri_materials, primitives) =
        polygons(child_text(item, "Polygons"), positions.len(), materials.len())?;
    let mesh = CollisionMesh { positions, indices, materials: tri_materials };
    let margin = match children_named(item, "Margin").next().and_then(|c| c.attribute("value")) {
        Some(v) => v.trim().parse::<f32>().ok().filter(|m| m.is_finite()).ok_or(format!("Margin {v} is no number"))?,
        None => 0.0,
    };
    Ok(Layer { type_flags, include_flags, mesh, materials, primitives, margin })
}

pub(super) fn point(n: Node, name: &'static str) -> Result<[f32; 3], String> {
    let c = children_named(n, name).next().ok_or_else(|| format!("no {name}"))?;
    let at =
        |a: &str| c.attribute(a).and_then(|v| v.trim().parse::<f32>().ok()).ok_or_else(|| format!("{name} has no {a}"));
    Ok([at("x")?, at("y")?, at("z")?])
}

/// The centre of the box: what the vertices are relative to.
pub(super) fn centre(item: Node) -> Result<[f32; 3], String> {
    let (min, max) = (point(item, "BoxMin")?, point(item, "BoxMax")?);
    Ok(std::array::from_fn(|k| (min[k] + max[k]) / 2.0))
}

/// A name the tool could not resolve is written as its hash, a number.
fn named_hash(name: &str) -> u16 {
    name.parse().unwrap_or_else(|_| material_hash(name))
}

/// A material: an item of a mesh's `Materials` (`Name`, `ProcID`…), or the elements of a primitive bound itself
/// (`MaterialName`, `ProceduralID`…).
pub(super) fn material(m: Node) -> Result<BoundMaterial, String> {
    let own = children_named(m, "MaterialName").next().is_some();
    let [name, procedural, flags, unknown] = if own {
        ["MaterialName", "ProceduralID", "MaterialFlags", "MaterialUnk"]
    } else {
        ["Name", "ProcID", "Flags", "Unk"]
    };
    let hash = named_hash(child_text(m, name));
    let byte = |n: &'static str, max: u32| {
        child_value(m, n).and_then(|v| {
            u8::try_from(v).ok().filter(|&b| u32::from(b) <= max).ok_or(format!("{n} {v} is out of range"))
        })
    };
    Ok(BoundMaterial {
        hash,
        procedural: byte(procedural, 255)?,
        room: byte("RoomID", 31)?,
        ped_density: byte("PedDens", 7)?,
        flags: u16::try_from(parse_flags(child_text(m, flags), FlagSet::Material)?)
            .map_err(|_| "Flags are more than 16 bits")?,
        unknown: u16::try_from(child_value(m, unknown)?).map_err(|_| "Unk is more than 16 bits")?,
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

/// One line of `Polygons`: a triangle (its material and corners) or a primitive.
enum Polygon {
    Triangle(u32, [u32; 3]),
    Primitive(Primitive),
}

/// How many words the line of a `kind` has (`None`: a word that names no polygon).
fn words_of(kind: &str, shape: Option<PrimitiveKind>) -> Option<usize> {
    match shape {
        Some(PrimitiveKind::Box) => Some(6),
        Some(PrimitiveKind::Sphere) => Some(4),
        Some(_) => Some(5),
        None => (kind == "Tri").then_some(5),
    }
}

/// The radius that ends the line, but for a box.
fn radius_of(kind: PrimitiveKind, words: &[&str]) -> Option<f32> {
    if kind == PrimitiveKind::Box {
        return Some(0.0);
    }
    words.last()?.parse::<f32>().ok().filter(|r| r.is_finite() && *r >= 0.0)
}

/// The numbers of a line of the right length (`None`: one is not a number).
fn numbers(words: &[&str], shape: Option<PrimitiveKind>) -> Option<Polygon> {
    let num = |w: &str| w.parse::<u32>().ok();
    let material = num(words[1])?;
    let Some(kind) = shape else {
        return Some(Polygon::Triangle(material, [num(words[2])?, num(words[3])?, num(words[4])?]));
    };
    let mut vertices = [0; 4];
    for (v, w) in vertices.iter_mut().zip(&words[2..]).take(kind.vertex_count()) {
        *v = num(w)?;
    }
    let radius = radius_of(kind, words)?;
    let material = u8::try_from(material).ok()?;
    Some(Polygon::Primitive(Primitive { kind, vertices, radius, material }))
}

/// The numbers of a line of `Polygons`, or what is wrong with it.
fn polygon(line: &str, i: usize) -> Result<Polygon, String> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let kind = words.first().copied().unwrap_or("");
    let shape = PrimitiveKind::ALL.into_iter().find(|k| k.word() == kind);
    let Some(length) = words_of(kind, shape) else {
        return Err(format!("polygon {i} (`{line}`): {kind} is not Tri, Sph, Cap, Box or Cyl"));
    };
    if words.len() != length {
        return Err(format!("polygon {i} (`{line}`) has {} words, not {length}", words.len()));
    }
    numbers(&words, shape)
        .ok_or_else(|| format!("polygon {i} (`{line}`) has a number that is not one, or a negative radius"))
}

type Polygons = (Vec<u32>, Vec<Option<u8>>, Vec<Primitive>);

/// The triangle corners, each triangle's material index, and the primitives.
fn polygons(text: &str, vertices: usize, materials: usize) -> Result<Polygons, String> {
    let (mut indices, mut mats, mut primitives) = (Vec::new(), Vec::new(), Vec::new());
    for (i, line) in text.lines().map(str::trim).filter(|l| !l.is_empty()).enumerate() {
        let outside = || format!("polygon {i} (`{line}`) points at a vertex or a material the bound does not have");
        let known = |m: u32, corners: &[u32]| {
            corners.iter().all(|&v| (v as usize) < vertices) && m <= 254 && (materials == 0 || (m as usize) < materials)
        };
        match polygon(line, i)? {
            Polygon::Triangle(m, corners) => {
                if !known(m, &corners) {
                    return Err(outside());
                }
                indices.extend(corners);
                mats.push(Some(m as u8));
            }
            Polygon::Primitive(p) => {
                if !known(u32::from(p.material), p.points()) {
                    return Err(outside());
                }
                primitives.push(p);
            }
        }
    }
    Ok((indices, mats, primitives))
}

#[cfg(test)]
mod tests;
