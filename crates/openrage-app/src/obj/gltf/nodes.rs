//! The nodes of a glTF scene and where they stand.

use anyhow::{Context, Result, bail, ensure};
use rage_formats::math::{self, Mat4};
use serde_json::Value;

use super::{index, list};

/// Most nodes a scene may have.
const MAX_NODES: usize = 1 << 18;

pub(super) struct Nodes {
    /// Every node's place in the scene, in glTF's axes.
    pub(super) world: Vec<Mat4>,
    /// The nodes the file's scene shows, parents first and in the file's order.
    pub(super) shown: Vec<usize>,
}

impl Nodes {
    pub(super) fn new(doc: &Value) -> Result<Self> {
        let nodes = list(doc, "nodes");
        ensure!(nodes.len() <= MAX_NODES, "the scene has more than {MAX_NODES} nodes");
        let mut children: Vec<Vec<usize>> = Vec::with_capacity(nodes.len());
        let mut has_parent = vec![false; nodes.len()];
        for node in nodes {
            let mut own = Vec::new();
            for child in list(node, "children") {
                let c = index(child)?.filter(|&c| c < nodes.len()).context("a node has a child the file lacks")?;
                ensure!(!std::mem::replace(&mut has_parent[c], true), "a node has two parents");
                own.push(c);
            }
            children.push(own);
        }
        let mut world = vec![math::IDENTITY; nodes.len()];
        // Every node has one parent at most, so none is reached twice; those in a ring are never reached.
        let mut walk = |roots: Vec<usize>| -> Result<Vec<usize>> {
            let mut order = Vec::new();
            let mut open: Vec<(usize, Mat4)> = roots.into_iter().rev().map(|r| (r, math::IDENTITY)).collect();
            while let Some((n, parent)) = open.pop() {
                world[n] = math::mul(&parent, &local(&nodes[n])?);
                order.push(n);
                open.extend(children[n].iter().rev().map(|&c| (c, world[n])));
            }
            Ok(order)
        };
        let roots: Vec<usize> = (0..nodes.len()).filter(|&n| !has_parent[n]).collect();
        let mut shown = walk(roots.clone())?;
        if let Some(scene) = list(doc, "scenes").get(index(&doc["scene"])?.unwrap_or(0)) {
            let mut wanted = Vec::new();
            for root in list(scene, "nodes") {
                let n = index(root)?.filter(|&n| n < nodes.len()).context("the scene has a node the file lacks")?;
                ensure!(!wanted.contains(&n), "the scene has a node twice");
                ensure!(!has_parent[n], "the scene starts with a node that has a parent");
                wanted.push(n);
            }
            shown = walk(wanted)?;
        }
        Ok(Self { world, shown })
    }
}

/// `N` numbers of the file, `None` if it has none there.
fn numbers<const N: usize>(value: &Value) -> Result<Option<[f32; N]>> {
    let Some(all) = value.as_array() else { return Ok(None) };
    let numbers: Vec<f32> = all.iter().filter_map(Value::as_f64).map(|v| v as f32).filter(|v| v.is_finite()).collect();
    match numbers.try_into() {
        Ok(numbers) => Ok(Some(numbers)),
        Err(_) => bail!("a node's place is not {N} numbers"),
    }
}

/// A node's place in its parent.
fn local(node: &Value) -> Result<Mat4> {
    if let Some(m) = numbers::<16>(&node["matrix"])? {
        ensure!(m[3] == 0.0 && m[7] == 0.0 && m[11] == 0.0 && m[15] == 1.0, "a node's matrix is no placement");
        return Ok(m);
    }
    Ok(math::from_trs(
        numbers(&node["translation"])?.unwrap_or([0.0; 3]),
        numbers(&node["rotation"])?.unwrap_or([0.0, 0.0, 0.0, 1.0]),
        numbers(&node["scale"])?.unwrap_or([1.0; 3]),
    ))
}
