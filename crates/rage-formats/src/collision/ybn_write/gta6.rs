//! GTA VI collisions (`.#bn`) as XML, and back.
//!
//! The bounds are laid out as in Red Dead Redemption 2 (see [`super::rdr2`]), with one thing more: every polygon of a
//! triangle mesh belongs to one of the bound's groups, which have a 64-bit hash as their name (of what is not known).
//! `0x138` leads to the hashes, `0x140` is their count (u16), `0x144` the count of u16 at `0x148`: pairs of a group
//! and how many polygons in a row are of it. Some meshes have no groups. In a few files the pairs are for a few more
//! polygons than there are, so it is not sure which polygon is of which group; such a mesh stays as it is unless the
//! XML gives it groups that fit.
//!
//! The XML is the one of Red Dead Redemption 2 with the root `GTA6Bounds`, the flags as numbers (their names were
//! only measured there), and in each mesh `Groups` (the hashes) and `PolygonGroups` (a group and a count per line, in
//! the order of `Polygons`; the attribute `fits="false"` where they do not fit the polygons).
//!
//! A mesh that changed gets a new bound at the end of the file, with a hierarchy built anew over its polygons; the
//! others and everything else in the file stay as they are, but for the boxes of the composite around them.

use std::fmt::Write;

use rage_resource::{Resource, ResourceError};
use roxmltree::{Document, Node as XmlNode};

use super::geometry::{Built, Node};
use super::rdr2::{
    Appender, BVH_BOUND, COMPOSITE, build_layer, copy_structure, finish_pages, padded, read_layer, replace_root,
    write_bound, write_hierarchy,
};
use super::xml::{child_text, children_named, layer, transform};
use super::xml_export::bounds_xml_gta6;
use super::{BVH_SIZE, Layer, SYS, bad, check_bvh_rdr2, node_bytes, put_bound_box, put_u16};
use crate::math::{self, Mat4};
use crate::ybn::child_transform;

mod mesh;

pub use mesh::{Replaced, Triangle, mesh_bounds, with_triangles};

/// The root element of the XML.
const TAG: &str = "GTA6Bounds";

/// Where a mesh keeps its groups.
const NAMES: usize = 0x138;
const NAME_COUNT: usize = 0x140;
const RUN_WORDS: usize = 0x144;
const RUNS: usize = 0x148;

/// The groups of a mesh's polygons.
#[derive(Debug, Clone, Default, PartialEq)]
struct Groups {
    names: Vec<u64>,
    /// Of each polygon: its group. Empty if there are no groups or they do not fit the polygons.
    of: Vec<u16>,
}

impl Groups {
    /// Whether it is known of which group each polygon is.
    fn fit(&self) -> bool {
        self.names.is_empty() || !self.of.is_empty()
    }

    /// The groups of the polygons in another order.
    fn ordered(&self, order: &[usize]) -> Vec<u16> {
        if self.of.is_empty() { Vec::new() } else { order.iter().map(|&i| self.of[i]).collect() }
    }
}

/// Pairs of a group and how many in a row are of it.
fn runs(of: &[u16]) -> Vec<(u16, u16)> {
    let mut out: Vec<(u16, u16)> = Vec::new();
    for &group in of {
        match out.last_mut() {
            Some((last, count)) if *last == group && *count < u16::MAX => *count += 1,
            _ => out.push((group, 1)),
        }
    }
    out
}

/// The groups of the mesh at `at`, for its polygons in the order of the file.
fn read_groups(res: &Resource, at: u64) -> Result<Groups, ResourceError> {
    let count = u64::from(res.u16(at + NAME_COUNT as u64)?);
    let polygons = res.u32(at + 0xD4)? as usize;
    let names_at = res.u64(at + NAMES as u64)?;
    let names = (0..count).map(|i| res.u64(names_at + i * 8)).collect::<Result<Vec<_>, _>>()?;
    let runs_at = res.u64(at + RUNS as u64)?;
    let mut of = Vec::new();
    for i in 0..u64::from(res.u16(at + RUN_WORDS as u64)? / 2) {
        let (group, length) = (res.u16(runs_at + i * 4)?, res.u16(runs_at + i * 4 + 2)?);
        if u64::from(group) >= count {
            return Err(bad("a polygon is of a group that is not there"));
        }
        of.resize(of.len() + usize::from(length), group);
    }
    if of.len() != polygons {
        of.clear();
    }
    Ok(Groups { names, of })
}

/// The groups of the mesh at `at` as elements, for its polygons in the order of the XML: the triangles first.
pub(super) fn groups_xml(out: &mut String, res: &Resource, at: u64) -> Result<(), ResourceError> {
    let groups = read_groups(res, at)?;
    if groups.names.is_empty() {
        return Ok(());
    }
    let polygons = res.bytes(res.u64(at + 0x88)?, groups.of.len() * 16)?.as_chunks::<16>().0;
    let of_kind = |triangle: bool| {
        polygons.iter().zip(&groups.of).filter(move |(p, _)| (p[3] == 0) == triangle).map(|(_, group)| *group)
    };
    let of: Vec<u16> = of_kind(true).chain(of_kind(false)).collect();
    out.push_str("<Groups>\n");
    for name in &groups.names {
        let _ = writeln!(out, "<Item>{name:#018x}</Item>");
    }
    out.push_str("</Groups>\n");
    if !groups.fit() {
        out.push_str("<PolygonGroups fits=\"false\" />\n");
        return Ok(());
    }
    out.push_str("<PolygonGroups>\n");
    for (group, count) in runs(&of) {
        let _ = writeln!(out, "{group} {count}");
    }
    out.push_str("</PolygonGroups>\n");
    Ok(())
}

/// The groups of a mesh with `polygons` polygons, from its element.
fn groups_from_xml(item: XmlNode, polygons: usize) -> Result<Groups, String> {
    let name = |text: &str| {
        let digits = text.trim().strip_prefix("0x")?;
        u64::from_str_radix(digits, 16).ok()
    };
    let names = children_named(item, "Groups")
        .flat_map(|g| children_named(g, "Item"))
        .map(|i| name(i.text().unwrap_or("")).ok_or_else(|| "a group is no hash (0x and 16 digits)".to_owned()))
        .collect::<Result<Vec<_>, _>>()?;
    if names.is_empty() || children_named(item, "PolygonGroups").any(|g| g.attribute("fits") == Some("false")) {
        return Ok(Groups { names, of: Vec::new() });
    }
    let mut of = Vec::new();
    for line in child_text(item, "PolygonGroups").lines().filter(|l| !l.trim().is_empty()) {
        let wrong = || format!("PolygonGroups: `{}` is not a group and a number of polygons", line.trim());
        let words: Vec<Option<usize>> = line.split_whitespace().map(|w| w.parse().ok()).collect();
        let [Some(group), Some(count)] = words[..] else { return Err(wrong()) };
        if group >= names.len() || count > polygons {
            return Err(wrong());
        }
        of.resize(of.len() + count, group as u16);
    }
    // With one group there is nothing to say.
    if of.is_empty() && names.len() == 1 {
        of.resize(polygons, 0);
    }
    if of.len() != polygons {
        return Err(format!("PolygonGroups is for {} polygons, but there are {polygons}", of.len()));
    }
    Ok(Groups { names, of })
}

/// A bound of the XML.
#[derive(Debug, Clone, PartialEq)]
struct Item {
    /// What the XML says that is not written: it has to stay.
    fixed: String,
    flags: (u64, u64),
    /// The polygons of a triangle mesh.
    mesh: Option<(Layer, Groups)>,
}

/// What of a mesh is not written from its element, and what of the composite around them. (Boxes and spheres are
/// fitted to the polygons, whatever the XML says.)
const FIXED_OF_MESH: [&str; 3] = ["Mass", "Inertia", "Unknown_11h"];
const FIXED_OF_COMPOSITE: [&str; 5] = ["Mass", "Inertia", "Unknown_11h", "Margin", "NoBVH"];

/// The values of the elements `names` of a bound, one per line.
fn fixed(item: XmlNode, names: &[&'static str]) -> String {
    let mut out = String::new();
    for &name in names {
        for child in children_named(item, name) {
            for a in child.attributes() {
                let _ = writeln!(out, "{name} {} {}", a.name(), a.value().trim());
            }
        }
    }
    out
}

fn item(node: XmlNode) -> Result<Item, String> {
    if node.attribute("type") != Some("GeometryBVH") {
        let words: Vec<&str> = node.document().input_text()[node.range()].split_whitespace().collect();
        return Ok(Item { fixed: words.join(" "), flags: (0, 0), mesh: None });
    }
    let moved = transform(node)?;
    let mut layer = layer(node)?;
    let groups = groups_from_xml(node, layer.mesh.indices.len() / 3 + layer.primitives.len())?;
    let flags = (std::mem::take(&mut layer.type_flags), std::mem::take(&mut layer.include_flags));
    Ok(Item {
        fixed: format!("{}Transform {moved:?}", fixed(node, &FIXED_OF_MESH)),
        flags,
        mesh: Some((layer, groups)),
    })
}

/// The bounds of the XML, and of a composite what it says of itself that is not written.
fn items(text: &str) -> Result<(Vec<Item>, Option<String>), ResourceError> {
    let doc = Document::parse(text.trim_start_matches('\u{feff}'))
        .map_err(|e| bad(format!("the XML does not parse: {e}")))?;
    let root = doc.root_element();
    if root.tag_name().name() != TAG {
        return Err(bad(format!("the XML is a <{}>, not a <{TAG}> collision", root.tag_name().name())));
    }
    let composite = (root.attribute("type") == Some("Composite")).then(|| fixed(root, &FIXED_OF_COMPOSITE));
    let nodes: Vec<XmlNode> = if composite.is_some() {
        children_named(root, "Bounds").flat_map(|b| b.children().filter(XmlNode::is_element)).collect()
    } else {
        vec![root]
    };
    let read = |(i, node): (usize, XmlNode)| item(node).map_err(|e| bad(format!("bound {i}: {e}")));
    Ok((nodes.into_iter().enumerate().map(read).collect::<Result<_, _>>()?, composite))
}

/// The collision as XML ([`from_xml`] reads it).
pub fn to_xml(res: &Resource) -> Result<String, ResourceError> {
    bounds_xml_gta6(res, TAG)
}

/// The mesh written as a new bound at the end of the file, with the structure and the constants of the one at `old`;
/// gives its address.
fn write_mesh(
    out: &mut Appender,
    res: &Resource,
    old: u64,
    (layer, groups): &(Layer, Groups),
) -> Result<u64, ResourceError> {
    let structure = copy_structure(res, old)?;
    let mut layer = layer.clone();
    if layer.materials.is_empty() {
        return Err(bad("a mesh needs at least one material"));
    }
    if layer.margin <= 0.0 {
        layer.margin = f32::from_bits(res.u32(old + 0x2C)?);
    }
    if !groups.fit() {
        return Err(bad(
            "the mesh counts more polygons in its groups than it has: PolygonGroups needs a list that fits",
        ));
    }
    let built = build_layer(&layer, &structure)?;
    let names: Vec<u8> = groups.names.iter().flat_map(|n| n.to_le_bytes()).collect();
    let runs: Vec<u8> =
        runs(&groups.ordered(&built.order)).iter().flat_map(|(g, n)| [*g, *n]).flat_map(u16::to_le_bytes).collect();
    let run_words = u16::try_from(runs.len() / 2).map_err(|_| bad("the groups of the polygons change too often"))?;
    let mut add = |list: Vec<u8>| if list.is_empty() { 0 } else { out.add(&padded(list)) };
    let (names, runs) = (add(names), add(runs));
    let bound = write_bound(out, &built, structure, Some(&layer.materials));
    out.put_u64(bound + NAMES as u64, names);
    out.put_u64(bound + RUNS as u64, runs);
    let at = (bound - SYS) as usize;
    put_u16(&mut out.system, at + NAME_COUNT, groups.names.len() as u16);
    put_u16(&mut out.system, at + RUN_WORDS, run_words);
    Ok(bound)
}

/// The box around a box moved by `m`.
fn moved_box((min, max): Box3, m: &Mat4) -> Box3 {
    let mut out = ([f32::MAX; 3], [f32::MIN; 3]);
    for corner in 0..8 {
        let p = math::transform_point(m, std::array::from_fn(|k| if corner >> k & 1 == 0 { min[k] } else { max[k] }));
        out = join(out, (p, p));
    }
    out
}

/// A lower and an upper corner.
type Box3 = ([f32; 3], [f32; 3]);

fn join(a: Box3, b: Box3) -> Box3 {
    (std::array::from_fn(|k| a.0[k].min(b.0[k])), std::array::from_fn(|k| a.1[k].max(b.1[k])))
}

fn box_of(res: &Resource, at: u64) -> Result<Box3, ResourceError> {
    let vec3 = |at: u64| Ok([res.u32(at)?, res.u32(at + 4)?, res.u32(at + 8)?].map(f32::from_bits));
    Ok((vec3(at + 0x30)?, vec3(at + 0x20)?))
}

/// The hierarchy at `at` of a composite with its boxes fitted to those of the children; its shape stays.
fn fitted_nodes(res: &Resource, at: u64, boxes: &[Box3]) -> Result<Vec<Node>, ResourceError> {
    let nodes_at = res.u64(at + 0x50)?;
    let broken = || bad("the hierarchy of the composite is not one that can be written");
    let mut nodes: Vec<Node> = (0..u64::from(res.u32(at + 0x58)?))
        .map(|i| {
            let word = |o: u64| res.u16(nodes_at + i * 16 + o).map(usize::from);
            Ok(Node { min: [f32::MAX; 3], max: [f32::MIN; 3], item: word(12)?, count: word(14)? })
        })
        .collect::<Result<_, ResourceError>>()?;
    // From the last on, so that what is below a node is done before it.
    for i in (0..nodes.len()).rev() {
        let Node { item, count, .. } = nodes[i];
        let below: Vec<Box3> = if count > 0 {
            boxes.get(item..item + count).ok_or_else(broken)?.to_vec()
        } else {
            let left = nodes.get(i + 1).ok_or_else(broken)?;
            let size = if left.count > 0 { 1 } else { left.item };
            let right = nodes.get(i + 1 + size).ok_or_else(broken)?;
            vec![(left.min, left.max), (right.min, right.max)]
        };
        (nodes[i].min, nodes[i].max) = below.into_iter().fold((nodes[i].min, nodes[i].max), join);
    }
    Ok(nodes)
}

/// Where a composite keeps what is written of it.
struct Composite {
    children: u64,
    flags: [u64; 2],
    transforms: u64,
    hierarchy: u64,
    count: u64,
}

impl Composite {
    fn read(res: &Resource) -> Result<Self, ResourceError> {
        Ok(Self {
            children: res.u64(SYS + 0x70)?,
            transforms: res.u64(SYS + 0x78)?,
            flags: [res.u64(SYS + 0x88)?, res.u64(SYS + 0x90)?],
            hierarchy: res.u64(SYS + 0xA0)?,
            count: u64::from(res.u16(SYS + 0x9A)?),
        })
    }

    fn put_flags(&self, out: &mut Appender, i: usize, flags: (u64, u64)) -> Result<(), ResourceError> {
        for list in self.flags {
            if list == 0 {
                return Err(bad("the collision has no flags that could be changed"));
            }
            out.put_u64(list + i as u64 * 16, flags.0);
            out.put_u64(list + i as u64 * 16 + 8, flags.1);
        }
        Ok(())
    }

    /// Fits the boxes of the composite and of its hierarchy to the children, as they are in `out` now.
    fn fit(&self, out: &mut Appender) -> Result<(), ResourceError> {
        let now = Resource { version: 0, system: std::mem::take(&mut out.system), graphics: Vec::new() };
        let boxes = (0..self.count)
            .map(|i| {
                let child = box_of(&now, now.u64(self.children + i * 8)?)?;
                Ok(moved_box(child, &child_transform(&now, self.transforms, i)?))
            })
            .collect::<Result<Vec<Box3>, ResourceError>>()?;
        let (min, max) = boxes.iter().copied().fold(([f32::MAX; 3], [f32::MIN; 3]), join);
        let nodes = if self.hierarchy == 0 { Vec::new() } else { fitted_nodes(&now, self.hierarchy, &boxes)? };
        let envelope = Built::envelope(min, max, nodes);
        let written = if self.hierarchy == 0 {
            None
        } else {
            let at = now.u64(self.hierarchy + 0x50)?;
            let header = now.bytes(self.hierarchy, BVH_SIZE - 0x10)?.to_vec();
            Some((at, node_bytes(&envelope), write_hierarchy(header, &envelope, at)))
        };
        out.system = now.system;
        put_bound_box(&mut out.system, 0, &envelope);
        if let Some((at, nodes, header)) = written {
            for (at, bytes) in [(at, nodes), (self.hierarchy, header)] {
                let at = (at - SYS) as usize;
                out.system[at..at + bytes.len()].copy_from_slice(&bytes);
            }
        }
        Ok(())
    }
}

/// The collision an edited XML of `res` stands for; `None` if it changes nothing.
pub fn from_xml(text: &str, res: &Resource) -> Result<Option<Resource>, ResourceError> {
    let ((old, old_composite), (new, composite)) = (items(&to_xml(res)?)?, items(text)?);
    if composite.is_some() != old_composite.is_some() || old.len() != new.len() {
        return Err(bad(format!(
            "bounds cannot be added or removed: the collision has {}, not {}",
            old.len(),
            new.len()
        )));
    }
    if composite != old_composite {
        return Err(bad("the mass, inertia and margin of the whole collision cannot be changed"));
    }
    for (i, (old, new)) in old.iter().zip(&new).enumerate() {
        if old.fixed != new.fixed || old.mesh.is_some() != new.mesh.is_some() {
            return Err(bad(format!(
                "bound {i}: only polygons, materials, groups, margin and flags of triangle meshes can be changed"
            )));
        }
        let has_groups = |item: &Item| item.mesh.as_ref().is_some_and(|(_, groups)| !groups.names.is_empty());
        if has_groups(old) != has_groups(new) {
            return Err(bad(format!("bound {i}: a mesh with groups needs some, and one without can have none")));
        }
    }
    if old == new {
        return Ok(None);
    }
    write(res, &old, &new, composite.is_some()).map(Some)
}

/// The collision with the bounds `new` in place of `old`.
fn write(res: &Resource, old: &[Item], new: &[Item], composite: bool) -> Result<Resource, ResourceError> {
    let mut out = Appender { system: res.system.clone() };
    if composite {
        write_children(&mut out, res, old, new)?;
    } else if let Some(mesh) = &new[0].mesh {
        if old[0].flags != new[0].flags {
            return Err(bad("a collision of a single bound has no flags"));
        }
        let bound = write_mesh(&mut out, res, SYS, mesh)?;
        replace_root(&mut out, bound);
    }
    if out.system.len() > res.system.len() {
        finish_pages(&mut out.system)?;
    }
    let written = Resource { version: res.version, system: out.system, graphics: res.graphics.clone() };
    check(&written, new)?;
    Ok(written)
}

/// Writes the bounds of the composite that changed.
fn write_children(out: &mut Appender, res: &Resource, old: &[Item], new: &[Item]) -> Result<(), ResourceError> {
    let composite = Composite::read(res)?;
    let mut boxes_changed = false;
    for (i, (old, new)) in old.iter().zip(new).enumerate() {
        if old.flags != new.flags {
            composite.put_flags(out, i, new.flags)?;
        }
        if let Some(mesh) = new.mesh.as_ref().filter(|_| old.mesh != new.mesh) {
            let entry = composite.children + i as u64 * 8;
            let bound = write_mesh(out, res, res.u64(entry)?, mesh)?;
            out.put_u64(entry, bound);
            boxes_changed = true;
        }
    }
    if boxes_changed { composite.fit(out) } else { Ok(()) }
}

/// Reads the written collision again: hierarchies that hold their polygons, and as many of everything as asked for.
fn check(res: &Resource, new: &[Item]) -> Result<(), ResourceError> {
    let is_composite = res.u8(SYS + 0x10)? == COMPOSITE;
    for (i, item) in new.iter().enumerate() {
        let Some((layer, groups)) = &item.mesh else { continue };
        let at = if is_composite { res.u64(res.u64(SYS + 0x70)? + i as u64 * 8)? } else { SYS };
        check_bvh_rdr2(res, at)?;
        let (back, back_groups) = (read_layer(res, at, (0, 0))?, read_groups(res, at)?);
        let count = |names: &Groups| {
            let mut counts = vec![0; names.names.len()];
            names.of.iter().for_each(|&g| counts[usize::from(g)] += 1);
            counts
        };
        let same = back.mesh.indices.len() == layer.mesh.indices.len()
            && back.primitives.len() == layer.primitives.len()
            && back_groups.names == groups.names
            && count(&back_groups) == count(groups);
        if !same {
            return Err(bad(format!("bound {i} reads back differently")));
        }
    }
    Ok(())
}

/// Checks the reading of a collision of the game on itself: the hierarchies of its meshes hold their polygons, and
/// every mesh, written anew, passes the checks of [`from_xml`]. Gives the number of meshes.
pub fn check_rewrite(res: &Resource) -> Result<usize, ResourceError> {
    let (items, composite) = items(&to_xml(res)?)?;
    let mut out = Appender { system: res.system.clone() };
    let mut meshes = 0;
    for (i, item) in items.iter().enumerate() {
        let Some(mesh) = &item.mesh else { continue };
        let entry = if composite.is_some() { Some(res.u64(SYS + 0x70)? + i as u64 * 8) } else { None };
        let at = entry.map_or(Ok(SYS), |entry| res.u64(entry))?;
        if res.u8(at + 0x10)? != BVH_BOUND {
            return Err(bad("a mesh of another type"));
        }
        check_bvh_rdr2(res, at)?;
        if !mesh.1.fit() {
            continue;
        }
        let bound = write_mesh(&mut out, res, at, mesh)?;
        match entry {
            Some(entry) => out.put_u64(entry, bound),
            None => replace_root(&mut out, bound),
        }
        meshes += 1;
    }
    if composite.is_some() {
        Composite::read(res)?.fit(&mut out)?;
    }
    check(&Resource { version: res.version, system: out.system, graphics: Vec::new() }, &items)?;
    Ok(meshes)
}

#[cfg(test)]
mod tests;
