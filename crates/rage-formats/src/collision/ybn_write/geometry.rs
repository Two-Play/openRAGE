//! The geometry of a new collision: quantized vertices shared between
//! polygons, the polygons with their neighbours and materials, and the
//! bounding volume hierarchy that orders them.

use std::collections::HashMap;

use rage_resource::ResourceError;

use super::layers::Primitive;
use super::{CollisionMesh, LEAF_ITEMS, MAX_TRIANGLES, SUBTREE_NODES, bad};

/// Vertices, polygons and hierarchy of a mesh, in the bound's order.
pub(in crate::collision) struct Built {
    pub(in crate::collision) min: [f32; 3],
    pub(in crate::collision) max: [f32; 3],
    pub(in crate::collision) quantum: [f32; 3],
    pub(in crate::collision) centre: [f32; 3],
    pub(in crate::collision) vertices: Vec<[i16; 3]>,
    /// (corners, area, neighbours, material index)
    pub(in crate::collision) polygons: Vec<Polygon>,
    /// For each polygon that is no triangle, what it is (its vertices as indices into `vertices`); empty when
    /// all are triangles.
    pub(in crate::collision) primitives: Vec<Option<Primitive>>,
    /// Which polygon each was: the triangles as they were given, then the primitives.
    pub(in crate::collision) order: Vec<usize>,
    pub(in crate::collision) materials: Vec<u8>,
    pub(in crate::collision) nodes: Vec<Node>,
    pub(in crate::collision) subtrees: Vec<(usize, usize)>,
    pub(in crate::collision) bvh_quantum: [f32; 3],
}

impl Built {
    /// Grows every box by `margin`.
    pub(in crate::collision) fn pad(&mut self, margin: f32) {
        for n in &mut self.nodes {
            n.min = n.min.map(|x| x - margin);
            n.max = n.max.map(|x| x + margin);
        }
        self.min = self.min.map(|x| x - margin);
        self.max = self.max.map(|x| x + margin);
        self.bvh_quantum = std::array::from_fn(|k| (self.max[k] - self.min[k]) / 65534.0);
    }

    /// The box and hierarchy of a composite over its children's boxes (no polygons of its own).
    pub(in crate::collision) fn envelope(min: [f32; 3], max: [f32; 3], nodes: Vec<Node>) -> Built {
        let quantum = std::array::from_fn(|k| (max[k] - min[k]) / 65534.0);
        let centre = std::array::from_fn(|k| (min[k] + max[k]) / 2.0);
        Built {
            min,
            max,
            quantum,
            centre,
            vertices: Vec::new(),
            polygons: Vec::new(),
            primitives: Vec::new(),
            order: Vec::new(),
            materials: Vec::new(),
            nodes,
            subtrees: Vec::new(),
            bvh_quantum: quantum,
        }
    }
}

/// A polygon: corners, area, neighbours, material index.
type Polygon = ([u16; 3], f32, [i16; 3], u8);

#[derive(Debug, Clone, Copy)]
pub(in crate::collision) struct Node {
    pub(in crate::collision) min: [f32; 3],
    pub(in crate::collision) max: [f32; 3],
    /// Leaf: first polygon and count; inner: subtree size and 0.
    pub(in crate::collision) item: usize,
    pub(in crate::collision) count: usize,
}

pub(in crate::collision) fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub(in crate::collision) fn build_geometry(mesh: &CollisionMesh, default_material: u8) -> Result<Built, ResourceError> {
    build_shapes(mesh, &[], default_material)
}

/// [`build_geometry`] with primitives among the polygons: their vertices are those of `mesh`, their `material`
/// is of the same kind as the triangles'.
pub(in crate::collision) fn build_shapes(
    mesh: &CollisionMesh,
    primitives: &[Primitive],
    default_material: u8,
) -> Result<Built, ResourceError> {
    let tris: Vec<[usize; 3]> =
        mesh.indices.as_chunks::<3>().0.iter().map(|t| [t[0] as usize, t[1] as usize, t[2] as usize]).collect();
    let count = tris.len() + primitives.len();
    if count > MAX_TRIANGLES {
        return Err(bad(format!("the collision has {count} triangles; at most {MAX_TRIANGLES}")));
    }
    let (mut min, mut max) = triangle_bounds(mesh, &tris);
    for p in primitives {
        let (lo, hi) = p.extent(&mesh.positions);
        min = std::array::from_fn(|k| min[k].min(lo[k]));
        max = std::array::from_fn(|k| max[k].max(hi[k]));
    }
    let grid = Grid::new(min, max);
    let (mut corners, mut polys) = share_corners(mesh, &tris, grid)?;
    let quantized = quantize_primitives(&mut corners, mesh, primitives)?;
    let vertices = corners.vertices;
    let of_triangle = (0..tris.len()).map(|i| mesh.materials.get(i).copied().flatten());
    let of_primitive = primitives.iter().map(|p| Some(p.material));
    let (materials, poly_material) = material_indices(of_triangle.chain(of_primitive), default_material);
    if materials.len() > 255 {
        return Err(bad("the collision uses more than 255 materials"));
    }
    // The hierarchy over polygon boxes; it gives the polygons' order.
    let mut boxes = polygon_boxes(&polys, &vertices, grid);
    let places: Vec<[f32; 3]> = vertices.iter().map(|&v| grid.dequantize(v)).collect();
    boxes.extend(quantized.iter().map(|p| p.extent(&places)));
    polys.resize(count, [0; 3]);
    let Hierarchy { order, nodes, subtrees } = hierarchy(&boxes, LEAF_ITEMS)?;
    // Polygons in leaf order, with their neighbours.
    let polygons = polygons_in_order(&polys, (&order, tris.len()), &vertices, grid, &poly_material);
    let in_order = |&i: &usize| i.checked_sub(tris.len()).map(|k| quantized[k]);
    let primitives = if quantized.is_empty() { Vec::new() } else { order.iter().map(in_order).collect() };
    let (quantum, centre) = (grid.quantum, grid.centre);
    Ok(Built {
        min,
        max,
        quantum,
        centre,
        vertices,
        polygons,
        primitives,
        order,
        materials,
        nodes,
        subtrees,
        bvh_quantum: quantum,
    })
}

/// The bounds of the polygons of `mesh` and of `primitives`.
fn polygon_bounds(mesh: &CollisionMesh, tris: &[[usize; 3]], primitives: &[Primitive]) -> ([f32; 3], [f32; 3]) {
    primitives.iter().map(|p| p.extent(&mesh.positions)).fold(triangle_bounds(mesh, tris), |(min, max), (lo, hi)| {
        (std::array::from_fn(|k| min[k].min(lo[k])), std::array::from_fn(|k| max[k].max(hi[k])))
    })
}

/// [`build_shapes`] that merges and renumbers nothing: the vertices are those of `mesh`, one to one (they may
/// have colours of their own), the materials stay the numbers they are (`Built::materials` is empty).
pub(in crate::collision) fn build_as_given(
    mesh: &CollisionMesh,
    primitives: &[Primitive],
    margin: f32,
) -> Result<Built, ResourceError> {
    let tris: Vec<[usize; 3]> = mesh.indices.as_chunks::<3>().0.iter().map(|t| t.map(|i| i as usize)).collect();
    let count = tris.len() + primitives.len();
    if count > MAX_TRIANGLES || mesh.positions.len() > MAX_TRIANGLES {
        let vertices = mesh.positions.len();
        return Err(bad(format!("a bound has {count} polygons and {vertices} vertices; at most {MAX_TRIANGLES} each")));
    }
    let (min, max) = polygon_bounds(mesh, &tris, primitives);
    let grid = Grid::new(min.map(|x| x - margin), max.map(|x| x + margin));
    let vertices: Vec<[i16; 3]> = mesh.positions.iter().map(|&p| grid.quantize(p)).collect();
    let places: Vec<[f32; 3]> = vertices.iter().map(|&v| grid.dequantize(v)).collect();
    let mut polys: Vec<[u16; 3]> = tris.iter().map(|t| t.map(|i| i as u16)).collect();
    let mut boxes = polygon_boxes(&polys, &vertices, grid);
    boxes.extend(primitives.iter().map(|p| p.extent(&places)));
    polys.resize(count, [0; 3]);
    let materials: Vec<u8> = (0..tris.len())
        .map(|i| mesh.materials.get(i).copied().flatten().unwrap_or(0))
        .chain(primitives.iter().map(|p| p.material))
        .collect();
    let Hierarchy { order, nodes, subtrees } = hierarchy(&boxes, LEAF_ITEMS)?;
    let polygons = polygons_in_order(&polys, (&order, tris.len()), &vertices, grid, &materials);
    let primitives = order.iter().map(|&i| i.checked_sub(tris.len()).map(|k| primitives[k])).collect();
    let (quantum, centre) = (grid.quantum, grid.centre);
    let mut built = Built {
        min,
        max,
        quantum,
        centre,
        vertices,
        polygons,
        primitives,
        order,
        materials: Vec::new(),
        nodes,
        subtrees,
        bvh_quantum: quantum,
    };
    built.pad(margin);
    Ok(built)
}

/// The hierarchy over the boxes of a GTA V composite's children, whose leaves name the children by number.
pub(in crate::collision) fn children_tree(boxes: &[([f32; 3], [f32; 3])]) -> Result<Built, ResourceError> {
    let Hierarchy { order, mut nodes, subtrees } = hierarchy(boxes, 1)?;
    for n in nodes.iter_mut().filter(|n| n.count > 0) {
        n.item = order[n.item];
    }
    let (min, max) = nodes.first().map(|n| (n.min, n.max)).ok_or_else(|| bad("the collision has no bounds"))?;
    Ok(Built { subtrees, ..Built::envelope(min, max, nodes) })
}

/// The bounds of the corners of the triangles.
fn triangle_bounds(mesh: &CollisionMesh, tris: &[[usize; 3]]) -> ([f32; 3], [f32; 3]) {
    let (mut min, mut max) = ([f32::MAX; 3], [f32::MIN; 3]);
    for t in tris {
        for &i in t {
            for k in 0..3 {
                min[k] = min[k].min(mesh.positions[i][k]);
                max[k] = max[k].max(mesh.positions[i][k]);
            }
        }
    }
    (min, max)
}

/// The grid vertices are quantized to: 65534 steps across the bounds,
/// around their centre.
#[derive(Clone, Copy)]
struct Grid {
    centre: [f32; 3],
    quantum: [f32; 3],
}

impl Grid {
    fn new(min: [f32; 3], max: [f32; 3]) -> Grid {
        Grid {
            centre: std::array::from_fn(|k| (min[k] + max[k]) / 2.0),
            quantum: std::array::from_fn(|k| ((max[k] - min[k]) / 65534.0).max(1e-6)),
        }
    }

    fn quantize(&self, p: [f32; 3]) -> [i16; 3] {
        std::array::from_fn(|k| ((p[k] - self.centre[k]) / self.quantum[k]).round().clamp(-32767.0, 32767.0) as i16)
    }

    fn dequantize(&self, v: [i16; 3]) -> [f32; 3] {
        std::array::from_fn(|k| v[k] as f32 * self.quantum[k] + self.centre[k])
    }
}

/// Vertices once per quantized place, so neighbours share them.
struct Corners {
    grid: Grid,
    vertices: Vec<[i16; 3]>,
    seen: HashMap<[i16; 3], u16>,
}

impl Corners {
    /// The vertex of the place `p` is quantized to, added if it is new.
    fn corner(&mut self, p: [f32; 3]) -> Result<u16, ResourceError> {
        let q = self.grid.quantize(p);
        if let Some(&i) = self.seen.get(&q) {
            return Ok(i);
        }
        if self.vertices.len() >= MAX_TRIANGLES {
            return Err(bad(format!("the collision has more than {MAX_TRIANGLES} vertices")));
        }
        self.vertices.push(q);
        self.seen.insert(q, self.vertices.len() as u16 - 1);
        Ok(self.vertices.len() as u16 - 1)
    }
}

/// The quantized vertices and the triangles as polygons of them.
fn share_corners(
    mesh: &CollisionMesh,
    tris: &[[usize; 3]],
    grid: Grid,
) -> Result<(Corners, Vec<[u16; 3]>), ResourceError> {
    let mut corners = Corners { grid, vertices: Vec::new(), seen: HashMap::new() };
    let mut polys: Vec<[u16; 3]> = Vec::with_capacity(tris.len());
    for t in tris {
        let p = &mesh.positions;
        polys.push([corners.corner(p[t[0]])?, corners.corner(p[t[1]])?, corners.corner(p[t[2]])?]);
    }
    Ok((corners, polys))
}

/// The material types in use, each once, and each polygon's index among them (`of`: each polygon's type).
fn material_indices(of: impl Iterator<Item = Option<u8>>, default_material: u8) -> (Vec<u8>, Vec<u8>) {
    let mut materials: Vec<u8> = Vec::new();
    let poly_material = of
        .map(|m| {
            let m = m.unwrap_or(default_material);
            match materials.iter().position(|&x| x == m) {
                Some(k) => k as u8,
                None => {
                    materials.push(m);
                    (materials.len() - 1) as u8
                }
            }
        })
        .collect();
    (materials, poly_material)
}

/// The hierarchy over the boxes of a composite's children (one per leaf): the nodes, and the children in leaf
/// order (indices into `boxes`).
pub(in crate::collision) fn children_hierarchy(
    boxes: &[([f32; 3], [f32; 3])],
) -> Result<(Vec<usize>, Vec<Node>), ResourceError> {
    let h = hierarchy(boxes, 1)?;
    Ok((h.order, h.nodes))
}

/// The box around each polygon.
fn polygon_boxes(polys: &[[u16; 3]], vertices: &[[i16; 3]], grid: Grid) -> Vec<([f32; 3], [f32; 3])> {
    polys
        .iter()
        .map(|p| {
            let c = p.map(|i| grid.dequantize(vertices[i as usize]));
            (
                std::array::from_fn(|k| c[0][k].min(c[1][k]).min(c[2][k])),
                std::array::from_fn(|k| c[0][k].max(c[1][k]).max(c[2][k])),
            )
        })
        .collect()
}

/// A bounding volume hierarchy.
struct Hierarchy {
    /// The polygons in leaf order.
    order: Vec<usize>,
    nodes: Vec<Node>,
    subtrees: Vec<(usize, usize)>,
}

/// The hierarchy over the boxes, with at most `leaf` of them in a leaf.
fn hierarchy(boxes: &[([f32; 3], [f32; 3])], leaf: usize) -> Result<Hierarchy, ResourceError> {
    let mut order: Vec<usize> = (0..boxes.len()).collect();
    let mut nodes = Vec::new();
    let mut subtrees = Vec::new();
    build_nodes(boxes, &mut order, (0, leaf), &mut nodes, &mut subtrees);
    if nodes.len() <= SUBTREE_NODES {
        subtrees = vec![(0, nodes.len())];
    }
    if nodes.len() > 0x7FFF {
        return Err(bad("the collision's hierarchy is too large"));
    }
    Ok(Hierarchy { order, nodes, subtrees })
}

/// The primitives with their vertices added to the shared ones.
fn quantize_primitives(
    corners: &mut Corners,
    mesh: &CollisionMesh,
    primitives: &[Primitive],
) -> Result<Vec<Primitive>, ResourceError> {
    primitives
        .iter()
        .map(|p| {
            let mut q = *p;
            for v in q.vertices.iter_mut().take(p.kind.vertex_count()) {
                *v = u32::from(corners.corner(mesh.positions[*v as usize])?);
            }
            Ok(q)
        })
        .collect()
}

/// The polygons in leaf order, with their areas, neighbours and materials; those from `triangles` on are
/// primitives, which have no area and no neighbours.
fn polygons_in_order(
    polys: &[[u16; 3]],
    (order, triangles): (&[usize], usize),
    vertices: &[[i16; 3]],
    grid: Grid,
    poly_material: &[u8],
) -> Vec<Polygon> {
    let ordered: Vec<[u16; 3]> = order.iter().map(|&i| polys[i]).collect();
    let edges = edge_map(&ordered, |i| order[i] < triangles);
    ordered
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let (area, neighbours) =
                if order[i] < triangles { area_and_neighbours(i, p, &edges, vertices, grid) } else { (0.0, [-1; 3]) };
            (*p, area, neighbours, poly_material[order[i]])
        })
        .collect()
}

/// The polygons at each edge (by its lower and higher vertex), of those `is_triangle` says.
fn edge_map(ordered: &[[u16; 3]], is_triangle: impl Fn(usize) -> bool) -> HashMap<(u16, u16), Vec<usize>> {
    let mut edges: HashMap<(u16, u16), Vec<usize>> = HashMap::new();
    for (i, p) in ordered.iter().enumerate().filter(|&(i, _)| is_triangle(i)) {
        for k in 0..3 {
            let (a, b) = (p[k], p[(k + 1) % 3]);
            edges.entry((a.min(b), a.max(b))).or_default().push(i);
        }
    }
    edges
}

/// The area of polygon `i` and the polygon across each of its edges (-1:
/// none).
fn area_and_neighbours(
    i: usize,
    p: &[u16; 3],
    edges: &HashMap<(u16, u16), Vec<usize>>,
    vertices: &[[i16; 3]],
    grid: Grid,
) -> (f32, [i16; 3]) {
    let c = p.map(|v| grid.dequantize(vertices[v as usize]));
    let n = cross(sub(c[1], c[0]), sub(c[2], c[0]));
    let area = 0.5 * (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    let neighbours: [i16; 3] = std::array::from_fn(|k| {
        let (a, b) = (p[k], p[(k + 1) % 3]);
        edges[&(a.min(b), a.max(b))].iter().find(|&&j| j != i).map_or(-1, |&j| j as i16)
    });
    (area, neighbours)
}

/// Builds the nodes of `order` (polygon indices, reordered in place to leaf
/// order; `first` is where they start among all polygons), depth first.
/// Returns the index of the subtree's root.
fn build_nodes(
    boxes: &[([f32; 3], [f32; 3])],
    order: &mut [usize],
    (first, leaf): (usize, usize),
    nodes: &mut Vec<Node>,
    subtrees: &mut Vec<(usize, usize)>,
) -> usize {
    let (mut min, mut max) = ([f32::MAX; 3], [f32::MIN; 3]);
    for &i in order.iter() {
        for k in 0..3 {
            min[k] = min[k].min(boxes[i].0[k]);
            max[k] = max[k].max(boxes[i].1[k]);
        }
    }
    let at = nodes.len();
    if order.len() <= leaf {
        nodes.push(Node { min, max, item: first, count: order.len() });
        return at;
    }
    nodes.push(Node { min, max, item: 0, count: 0 });
    // Split at the middle along the longest axis of the centres.
    let centre = |i: usize, k: usize| (boxes[i].0[k] + boxes[i].1[k]) / 2.0;
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for &i in order.iter() {
        for k in 0..3 {
            lo[k] = lo[k].min(centre(i, k));
            hi[k] = hi[k].max(centre(i, k));
        }
    }
    let axis = (0..3).max_by(|&a, &b| (hi[a] - lo[a]).total_cmp(&(hi[b] - lo[b]))).unwrap_or(0);
    order.sort_by(|&a, &b| centre(a, axis).total_cmp(&centre(b, axis)));
    let half = order.len() / 2;
    let (left, right) = order.split_at_mut(half);
    let l = build_nodes(boxes, left, (first, leaf), nodes, subtrees);
    let r = build_nodes(boxes, right, (first + half, leaf), nodes, subtrees);
    let size = nodes.len() - at;
    nodes[at].item = size;
    // Subtrees small enough under a node too large get headers.
    if size > SUBTREE_NODES {
        for child in [l, r] {
            let child_size = if nodes[child].count > 0 { 1 } else { nodes[child].item };
            if child_size <= SUBTREE_NODES {
                subtrees.push((child, child + child_size));
            }
        }
    }
    at
}
