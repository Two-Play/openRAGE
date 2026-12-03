//! GTA VI spatial swaps of the navigation meshes (`.#sp`): a sparse octree
//! over a cube of the world, one per cell of the navmesh grid.
//!
//! The root:
//!
//! * `0x10` a hash table of the nodes (groups, entries, pointer; laid out as
//!   in [`crate::anim::secondary6`]) with slots of 16 bytes: the node's code
//!   and its place in the list of values (64 bits each);
//! * `0x20` the values, 4 bytes per node; `0x50` their number once more;
//! * `0x28` the cube's size along the three axes in metres (32 bits each;
//!   128 to 2048, always the same three times);
//! * `0x34` the cell of the grid, `y << 9 | x` (the `navmesh[x][y]` of the
//!   file's name; a cell is 128 metres wide and cell 256 starts at 0);
//! * `0x40` the corner of the cube with the lowest coordinates (three
//!   floats): `x` and `y` are those of the cell.
//!
//! A node's code is that of its parent, shifted left by three bits, plus its
//! octant; the root has code 1. A node without children is a leaf.
//!
//! Found by looking at the files. Not known: what the values say (nodes with
//! children all have `00 FF 00 00`, as do the leaves of files of the smallest
//! kind; other leaves start with 1 or 3), which bit of an octant belongs to
//! which axis, and what is swapped. So a tree is listed, not drawn.

use std::collections::{BTreeMap, HashSet};

use rage_resource::{Resource, ResourceError};

use crate::anim::secondary6::table_slots;
use crate::clip::bad;

/// Most nodes a tree may have (the game's largest have some ten thousands).
const MAX_NODES: usize = 1 << 22;
/// The deepest level a code of 64 bits has room for.
const MAX_DEPTH: u32 = 21;

/// A node of the tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Node {
    /// 1 for the root; three more bits per level.
    pub code: u64,
    pub value: [u8; 4],
    /// Whether the node has no children.
    pub leaf: bool,
}

impl Node {
    /// 0 for the root.
    pub fn depth(&self) -> u32 {
        (63 - self.code.leading_zeros()) / 3
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpatialTree {
    /// The cell of the navmesh grid, `x` and `y`.
    pub cell: (u32, u32),
    /// The corner of the cube with the lowest coordinates.
    pub origin: [f32; 3],
    /// The size of the cube along the axes, in metres.
    pub size: [u32; 3],
    /// Sorted by code.
    pub nodes: Vec<Node>,
}

impl SpatialTree {
    /// The level of the deepest node; 0 for a tree of the root alone.
    pub fn depth(&self) -> u32 {
        self.nodes.last().map_or(0, Node::depth)
    }

    pub fn leaf_count(&self) -> usize {
        self.nodes.iter().filter(|n| n.leaf).count()
    }

    /// The values of the leaves and how many leaves have each, sorted by value.
    pub fn leaf_values(&self) -> Vec<([u8; 4], usize)> {
        let mut counts = BTreeMap::new();
        for node in self.nodes.iter().filter(|n| n.leaf) {
            *counts.entry(node.value).or_insert(0) += 1;
        }
        counts.into_iter().collect()
    }
}

fn valid_code(code: u64) -> bool {
    let bits = 64 - code.leading_zeros();
    code != 0 && bits % 3 == 1 && bits <= MAX_DEPTH * 3 + 1
}

/// How many nodes the tree has.
fn node_count(res: &Resource) -> Result<usize, ResourceError> {
    let root = Resource::ROOT;
    let count = res.u32(root + 0x14)? as usize;
    if res.u64(root)? != 0 || count == 0 || res.u64(root + 0x50)? != count as u64 {
        return Err(bad("not a GTA VI spatial swap tree"));
    }
    Ok(count)
}

/// Three numbers of 32 bits in a row.
fn triple(res: &Resource, at: u64) -> Result<[u32; 3], ResourceError> {
    Ok([res.u32(at)?, res.u32(at + 4)?, res.u32(at + 8)?])
}

/// The size and the origin of the cube.
fn cube(res: &Resource) -> Result<([u32; 3], [f32; 3]), ResourceError> {
    let size = triple(res, Resource::ROOT + 0x28)?;
    let origin = triple(res, Resource::ROOT + 0x40)?.map(f32::from_bits);
    if size.contains(&0) || origin.iter().any(|v| !v.is_finite()) {
        return Err(bad("a spatial swap tree without a cube"));
    }
    Ok((size, origin))
}

/// The nodes as the table has them, each with its value; all count as leaves.
fn table_nodes(res: &Resource, count: usize) -> Result<Vec<Node>, ResourceError> {
    let root = Resource::ROOT;
    let slots = table_slots(res, root + 0x10, 16, MAX_NODES)?;
    let values = res.bytes(res.u64(root + 0x20)?, count * 4)?.as_chunks::<4>().0;
    let (mut nodes, mut used) = (Vec::with_capacity(count), vec![false; count]);
    for (slot, _) in slots {
        let (code, index) = (res.u64(slot)?, res.u64(slot + 8)?);
        let value = usize::try_from(index).ok().and_then(|i| values.get(i).filter(|_| !used[i]));
        let (Some(value), true) = (value, valid_code(code)) else {
            return Err(bad(format!("node {code:#x} with value {index} of {count}")));
        };
        used[index as usize] = true;
        nodes.push(Node { code, value: *value, leaf: true });
    }
    Ok(nodes)
}

/// Checks that every node is there once and has its parent, and marks the leaves.
fn link(nodes: &mut [Node]) -> Result<(), ResourceError> {
    let parents: HashSet<u64> = nodes.iter().map(|n| n.code >> 3).collect();
    let codes: HashSet<u64> = nodes.iter().map(|n| n.code).collect();
    if codes.len() != nodes.len() {
        return Err(bad("a node twice"));
    }
    for node in nodes {
        if node.code != 1 && !codes.contains(&(node.code >> 3)) {
            return Err(bad(format!("node {:#x} without a parent", node.code)));
        }
        node.leaf = !parents.contains(&node.code);
    }
    Ok(())
}

/// Parses a spatial swap tree.
pub fn parse(res: &Resource) -> Result<SpatialTree, ResourceError> {
    let count = node_count(res)?;
    let (size, origin) = cube(res)?;
    let cell = res.u32(Resource::ROOT + 0x34)?;
    let mut nodes = table_nodes(res, count)?;
    nodes.sort_by_key(|n| n.code);
    link(&mut nodes)?;
    Ok(SpatialTree { cell: (cell & 0x1FF, cell >> 9), origin, size, nodes })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: u64 = 0x5000_0000;

    fn put(d: &mut [u8], at: usize, bytes: &[u8]) {
        d[at..at + bytes.len()].copy_from_slice(bytes);
    }

    /// A tree of the nodes given (code, value), spread over two groups.
    fn tree(nodes: &[(u64, [u8; 4])]) -> Resource {
        let mut d = vec![0u8; 0x400];
        put(&mut d, 0x10, &2u32.to_le_bytes());
        put(&mut d, 0x14, &(nodes.len() as u32).to_le_bytes());
        put(&mut d, 0x18, &(BASE + 0x60).to_le_bytes());
        put(&mut d, 0x20, &(BASE + 0x300).to_le_bytes());
        for at in [0x28, 0x2C, 0x30] {
            put(&mut d, at, &256u32.to_le_bytes());
        }
        put(&mut d, 0x34, &(269u32 << 9 | 253).to_le_bytes());
        for (i, v) in [-384.0f32, 1664.0, -128.0].iter().enumerate() {
            put(&mut d, 0x40 + i * 4, &v.to_le_bytes());
        }
        put(&mut d, 0x50, &(nodes.len() as u64).to_le_bytes());
        d[0x60..0x70].fill(0x80);
        d[0x170..0x180].fill(0x80);
        for (i, (code, value)) in nodes.iter().enumerate() {
            // Alternating between the groups; the values in reverse order.
            let (group, slot, index) = (0x60 + (i % 2) * 0x110, i / 2 + 3, nodes.len() - 1 - i);
            d[group + slot] = 0x40 + i as u8;
            put(&mut d, group + 16 + slot * 16, &code.to_le_bytes());
            put(&mut d, group + 24 + slot * 16, &(index as u64).to_le_bytes());
            put(&mut d, 0x300 + index * 4, value);
        }
        Resource { version: 0, system: d, graphics: Vec::new() }
    }

    const INNER: [u8; 4] = [0, 0xFF, 0, 0];

    fn nodes() -> Vec<(u64, [u8; 4])> {
        vec![(0o17, [1, 0, 2, 0]), (1, INNER), (0o14, INNER), (0o143, [3, 0x78, 0, 0]), (0o146, [1, 0, 2, 0])]
    }

    #[test]
    fn a_tree_gives_its_cube_and_nodes() {
        let tree = parse(&tree(&nodes())).unwrap();
        assert_eq!((tree.cell, tree.size, tree.origin), ((253, 269), [256; 3], [-384.0, 1664.0, -128.0]));
        let node = |code, value, leaf| Node { code, value, leaf };
        assert_eq!(
            tree.nodes,
            [
                node(1, INNER, false),
                node(0o14, INNER, false),
                node(0o17, [1, 0, 2, 0], true),
                node(0o143, [3, 0x78, 0, 0], true),
                node(0o146, [1, 0, 2, 0], true),
            ]
        );
        assert_eq!(tree.nodes.iter().map(Node::depth).collect::<Vec<_>>(), [0, 1, 1, 2, 2]);
        assert_eq!((tree.depth(), tree.leaf_count()), (2, 3));
        assert_eq!(tree.leaf_values(), [([1, 0, 2, 0], 2), ([3, 0x78, 0, 0], 1)]);
    }

    #[test]
    fn damaged_trees_are_refused() {
        let message = |res: Resource| parse(&res).unwrap_err().to_string();
        let changed = |change: &dyn Fn(&mut Vec<u8>)| {
            let mut res = tree(&nodes());
            change(&mut res.system);
            message(res)
        };
        let format = |text: &str| bad(text).to_string();
        assert_eq!(message(tree(&[])), format("not a GTA VI spatial swap tree"));
        assert_eq!(changed(&|d| d[0x50] = 4), format("not a GTA VI spatial swap tree"));
        assert_eq!(changed(&|d| d[0x2C..0x30].fill(0)), format("a spatial swap tree without a cube"));
        assert_eq!(message(tree(&[(1, INNER), (0o143, INNER)])), format("node 0x63 without a parent"));
        assert_eq!(message(tree(&[(1, INNER), (2, INNER)])), format("node 0x2 with value 0 of 2"));
        assert_eq!(message(tree(&[(1, INNER), (1, INNER)])), format("a node twice"));
        // The first node's value is the last of the list: one further is none.
        assert_eq!(changed(&|d| d[0x60 + 24 + 3 * 16] = 5), format("node 0xf with value 5 of 5"));
        // A value belongs to one node: the second to name it is refused.
        assert_eq!(changed(&|d| d[0x60 + 24 + 3 * 16] = 3), format("node 0x1 with value 3 of 5"));
        assert!(changed(&|d| d[0x23] = 0x70).contains("outside the resource"));
    }
}
