//! Whether two embedded collisions are the same. The writer builds hierarchies of its own, so the bounds of a
//! composite, the polygons of a mesh and its materials may come back in another order, and vertices move by their
//! 16-bit quantisation: all of that is compared by what it holds.

use roxmltree::{Document, Node};

use crate::collision::ybn_write::{Layer, layer_from_xml};

/// A polygon by what it holds: its type, corners, radius and material.
type Polygon = (u8, [usize; 4], u32, [u8; 8]);

fn elements<'a>(node: Node<'a, 'a>) -> impl Iterator<Item = Node<'a, 'a>> {
    node.children().filter(Node::is_element)
}

/// The text of a bound's elements, without what a mesh and a composite hold.
fn header<'a>(bound: Node<'a, 'a>) -> String {
    let held = ["Materials", "Vertices", "Polygons", "Bounds"];
    let kept = elements(bound).filter(|e| !held.contains(&e.tag_name().name()));
    let text = bound.document().input_text();
    let mut out = bound.attribute("type").unwrap_or_default().to_owned();
    kept.for_each(|e| out.push_str(&text[e.range()]));
    out
}

/// The bounds a composite holds, or the bound itself, each with its header.
fn parts<'a>(bound: Node<'a, 'a>) -> Vec<(String, Node<'a, 'a>)> {
    let lists = elements(bound).filter(|e| e.has_tag_name("Bounds"));
    let mut parts: Vec<_> = lists.flat_map(elements).map(|p| (header(p), p)).collect();
    if parts.is_empty() {
        parts.push((header(bound), bound));
    }
    parts
}

/// The vertices of a mesh in the order of x, to find the one a moved vertex was.
struct Vertices {
    sorted: Vec<([f32; 3], usize)>,
    within: f32,
}

/// How far quantisation can move a vertex: two of the steps of 16 bits over the mesh's box, which its polygons'
/// radii make larger than its vertices.
fn within(mesh: Node) -> f32 {
    let corner = |name: &str| {
        let at = elements(mesh).find(|e| e.has_tag_name(name));
        ["x", "y", "z"].map(|a| at.and_then(|c| c.attribute(a)?.parse::<f32>().ok()).unwrap_or_default())
    };
    let (min, max) = (corner("BoxMin"), corner("BoxMax"));
    (0..3).map(|k| max[k] - min[k]).fold(0.0, f32::max) / 32000.0 + 1e-5
}

impl Vertices {
    fn new(positions: &[[f32; 3]], within: f32) -> Self {
        let mut sorted: Vec<_> = positions.iter().copied().zip(0..).collect();
        sorted.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]));
        Self { sorted, within }
    }

    /// The nearest vertex to `p`, if one is as near as quantisation leaves it.
    fn find(&self, p: [f32; 3]) -> Option<usize> {
        let from = self.sorted.partition_point(|v| v.0[0] < p[0] - self.within);
        let near = self.sorted[from..].iter().take_while(|v| v.0[0] <= p[0] + self.within);
        let distance = |v: [f32; 3]| (0..3).map(|k| (v[k] - p[k]).abs()).fold(0.0, f32::max);
        let best = near.map(|&(v, i)| (distance(v), i)).min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        best.filter(|b| b.0 <= self.within).map(|b| b.1)
    }
}

/// The polygons of `layer` with their corners as vertices of `of`, sorted.
fn polygons(layer: &Layer, of: &Vertices) -> Option<Vec<Polygon>> {
    let corner = |i: u32| of.find(*layer.mesh.positions.get(i as usize)?);
    let material = |m: usize| layer.materials.get(m).map(|m| m.to_bytes()).unwrap_or_default();
    let mut out = Vec::new();
    for (t, m) in layer.mesh.indices.as_chunks::<3>().0.iter().zip(&layer.mesh.materials) {
        let corners = [corner(t[0])?, corner(t[1])?, corner(t[2])?, 0];
        out.push((0, corners, 0, material(usize::from(m.unwrap_or(0)))));
    }
    for p in &layer.primitives {
        let mut corners = [0; 4];
        for (to, from) in corners.iter_mut().zip(p.points()) {
            *to = corner(*from)?;
        }
        out.push((p.kind as u8, corners, p.radius.to_bits(), material(usize::from(p.material))));
    }
    out.sort_unstable();
    Some(out)
}

fn same_mesh(before: Node, after: Node) -> Result<(), String> {
    let tolerance = within(before);
    let (before, after) = (layer_from_xml(before)?, layer_from_xml(after)?);
    let of = Vertices::new(&before.mesh.positions, tolerance);
    let (old, new) = (polygons(&before, &of), polygons(&after, &of));
    if old.is_none() || old != new {
        return Err("the polygons of a mesh are not the same".into());
    }
    Ok(())
}

fn same_part(before: &(String, Node), after: &(String, Node)) -> Result<(), String> {
    if before.0 != after.0 {
        return Err("the values of a bound are not the same".into());
    }
    if before.1.attribute("type") == Some("GeometryBVH") {
        same_mesh(before.1, after.1)?;
    }
    Ok(())
}

/// Pairs each bound of `before` with one of `after` that is the same, in whatever order.
fn same_parts(before: &[(String, Node)], mut after: Vec<(String, Node)>) -> Result<(), String> {
    for part in before {
        let mut why = "a bound is missing".to_owned();
        let found = after.iter().position(|a| same_part(part, a).map_err(|e| why = e).is_ok());
        after.swap_remove(found.ok_or(why)?);
    }
    Ok(())
}

/// Compares the `<Bounds>` elements `before` and `after`.
pub(super) fn same_collision(before: &str, after: &str) -> Result<(), String> {
    let parse = |t| Document::parse(t).map_err(|e| e.to_string());
    let (before, after) = (parse(before)?, parse(after)?);
    let (before, after) = (before.root_element(), after.root_element());
    let (old, new) = (parts(before), parts(after));
    if header(before) != header(after) || old.len() != new.len() {
        return Err("the values of the composite are not the same".into());
    }
    same_parts(&old, new)
}

#[cfg(test)]
mod tests {
    use super::same_collision;

    fn mesh(vertices: &str, polygons: &str) -> String {
        format!(
            "<Item type=\"GeometryBVH\"><BoxMin x=\"0\" y=\"0\" z=\"0\" /><BoxMax x=\"2\" y=\"2\" z=\"0\" />\
             <Vertices>\n{vertices}\n</Vertices><Polygons>\n{polygons}\n</Polygons></Item>"
        )
    }

    fn composite(items: &[String]) -> String {
        format!("<Bounds type=\"Composite\"><Bounds>{}</Bounds></Bounds>", items.concat())
    }

    #[test]
    fn order_and_quantisation_do_not_count() {
        let a = mesh("0, 0, 0\n1, 0, 0\n0, 1, 0\n1, 1, 0", "Tri 0 0 1 2\nTri 0 1 3 2");
        let b = mesh("-1, -1, 0\n0, -1, 0\n-1, 0, 0", "Tri 0 0 1 2");
        let moved = mesh("1, 0, 0\n0, 0.00001, 0\n1, 1, 0\n0, 1, 0", "Tri 0 0 2 3\nTri 0 1 0 3");
        let before = composite(&[a.clone(), b.clone()]);
        assert_eq!(same_collision(&before, &composite(&[b.clone(), moved])), Ok(()));
        let other = mesh("0, 0, 0\n1, 0, 0\n0, 1, 0\n1, 1, 0", "Tri 0 0 1 2\nTri 0 1 2 3");
        assert!(same_collision(&before, &composite(&[other, b])).is_err());
        assert!(same_collision(&before, &composite(&[a])).is_err());
    }
}
