//! Checks of what a plugin returns, before the host or the GUI use it.

use anyhow::{Result, bail};

use super::{ImageView, Mesh, Model, OutputFile, Preview, Table, TreeNode, View};
use crate::manifest;

/// Rejects previews the GUI could not show safely.
pub(super) fn check_preview(p: &Preview) -> Result<()> {
    match &p.view {
        Some(View::Image(img)) => check_image(img),
        Some(View::Tree(nodes)) => check_tree(nodes),
        Some(View::Table(t)) => check_table(t),
        Some(View::Model(model)) => check_model(model),
        Some(View::Text(_)) | None => Ok(()),
    }
}

fn check_table(t: &Table) -> Result<()> {
    if t.rows.iter().any(|r| r.len() != t.columns.len()) {
        bail!("the plugin returned a table with rows of the wrong length");
    }
    Ok(())
}

fn check_image(img: &ImageView) -> Result<()> {
    if img.width == 0 || img.height == 0 || img.width > 16384 || img.height > 16384 {
        bail!("the plugin returned an image of {}×{} pixels", img.width, img.height);
    }
    if img.rgba.len() as u64 != u64::from(img.width) * u64::from(img.height) * 4 {
        bail!("the plugin returned an image whose size does not match its pixels");
    }
    Ok(())
}

/// Each node's parent must come before it, so the tree has no cycles.
fn check_tree(nodes: &[TreeNode]) -> Result<()> {
    for (i, n) in nodes.iter().enumerate() {
        if n.parent.is_some_and(|p| p as usize >= i) {
            bail!("the plugin returned a tree whose node {i} comes before its parent");
        }
    }
    Ok(())
}

/// Most vertices a plugin's model may have.
const MAX_VERTICES: usize = 20_000_000;

/// Rejects models the viewer could not show safely.
pub(super) fn check_model(model: &Model) -> Result<()> {
    let mut vertices = 0usize;
    for (i, m) in model.meshes.iter().enumerate() {
        let n = m.positions.len() / 3;
        vertices += n;
        if mesh_is_bad(m, n, model.materials.len()) {
            bail!("the plugin returned a model whose mesh {i} does not fit together");
        }
    }
    if vertices > MAX_VERTICES {
        bail!("the plugin returned a model with more than {MAX_VERTICES} vertices");
    }
    for m in &model.materials {
        if let Some(img) = &m.image
            && texture_is_bad(img)
        {
            bail!("the plugin returned a texture whose size does not match its pixels");
        }
    }
    Ok(())
}

/// Whether a mesh of `n` vertices has arrays of the wrong length, indices
/// past its vertices or a material that does not exist.
fn mesh_is_bad(m: &Mesh, n: usize, materials: usize) -> bool {
    !m.positions.len().is_multiple_of(3)
        || attributes_are_bad(m, n)
        || !m.indices.len().is_multiple_of(3)
        || m.indices.iter().any(|&k| k as usize >= n)
        || m.material as usize >= materials
}

/// Normals and UVs are optional, but when there, one per vertex.
fn attributes_are_bad(m: &Mesh, n: usize) -> bool {
    (!m.normals.is_empty() && m.normals.len() != n * 3) || (!m.uvs.is_empty() && m.uvs.len() != n * 2)
}

fn texture_is_bad(img: &ImageView) -> bool {
    img.width == 0
        || img.height == 0
        || img.width > 16384
        || img.height > 16384
        || img.rgba.len() as u64 != u64::from(img.width) * u64::from(img.height) * 4
}

/// Output names must stay inside the folder the user saves them to.
pub(super) fn check_outputs(outputs: &[OutputFile]) -> Result<()> {
    for (i, o) in outputs.iter().enumerate() {
        if manifest::safe_relative(&o.name).is_none() {
            bail!("the plugin returned a file named {:?}, which is not allowed", o.name);
        }
        if outputs[..i].iter().any(|p| p.name.eq_ignore_ascii_case(&o.name)) {
            bail!("the plugin returned {:?} twice", o.name);
        }
    }
    Ok(())
}
