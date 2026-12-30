//! The palette rows of Red Dead Redemption 2's models: the blue of the colour at a triangle's first vertex says which
//! row it is coloured from. The viewer, and so a glTF export, has a material with the finished colours for every row instead
//! and no vertex colours: here they come back, or every part would take the colours of the first row.

use rage_formats::drawable::Drawable;
use rage_formats::math;
use rage_resource::Resource;

use super::ObjMesh;
use super::near::Near;
use crate::{models, palette};

/// Gives the vertices on such materials the colours of the original's nearest ones. `shown`: the model as the viewer has it,
/// `original`: its file at `vpath`.
pub(super) fn restore(
    levels: &mut [Vec<ObjMesh>],
    shown: &[(String, Drawable)],
    original: &Resource,
    vpath: &str,
) -> anyhow::Result<()> {
    let rows = |material: &str| {
        let material = super::without_copy_number(material.trim());
        let shaders = shown.iter().flat_map(|(_, d)| d.shaders.iter().enumerate());
        let found = shaders.filter(|(i, s)| s.material_name(*i).eq_ignore_ascii_case(material));
        found.filter_map(|(_, s)| s.origin.clone()).find(|o| !o.slots.is_empty())
    };
    let mut own = None;
    for mesh in levels.iter_mut().flatten() {
        let Some(origin) = rows(&mesh.material) else { continue };
        if own.is_none() {
            own = Some(own_vertices(original, vpath)?);
        }
        let vertices = own.iter().flatten().filter(|(shader, _)| *shader == origin.number).map(|(_, v)| *v);
        colour(mesh, &origin.slots, vertices);
    }
    Ok(())
}

/// Gives vertices whose file has colours without alpha (most programs write `v x y z r g b`) the alpha of the
/// original's nearest ones: decals and glass fade by it.
pub(super) fn keep_alpha(levels: &mut [Vec<ObjMesh>], original: &Resource, vpath: &str) -> anyhow::Result<()> {
    if levels.iter().flatten().any(|m| m.no_alpha) {
        let near = Near::new(own_vertices(original, vpath)?.into_iter().map(|(_, vertex)| vertex));
        if let Some(near) = near {
            levels.iter_mut().flatten().filter(|m| m.no_alpha).for_each(|m| take_alpha(m, &near));
        }
    }
    Ok(())
}

fn take_alpha(mesh: &mut ObjMesh, original: &Near<Look>) {
    for i in 0..mesh.colors.len() {
        mesh.colors[i][3] = most_like(mesh, i, original).colour[3];
    }
}

/// Of the original's vertices at the place of vertex `i`, the one most like it; else the nearest.
fn most_like(mesh: &ObjMesh, i: usize, original: &Near<Look>) -> Look {
    let (position, normal, uv) = (mesh.positions[i], mesh.normals.get(i), mesh.uvs.get(i));
    let other = |l: &Look| normal.map_or(0.0, |n| apart(n, &l.normal)) + uv.map_or(0.0, |t| apart(t, &l.uv));
    let here = original.at(position).min_by(|a, b| other(a).total_cmp(&other(b)));
    here.unwrap_or_else(|| original.nearest(position))
}

/// The colour of a vertex of the original, and what tells it from the others at its place.
#[derive(Clone, Copy)]
struct Look {
    colour: [f32; 4],
    normal: [f32; 3],
    uv: [f32; 2],
}

/// How far apart two directions or texture places are.
fn apart(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(a, b)| (a - b).powi(2)).sum()
}

/// The first vertices of the triangles take a colour of one of `rows`, the others the one most like them. The alpha
/// of the file stays, if it has any: decals fade by it.
fn colour(mesh: &mut ObjMesh, rows: &[u8], original: impl Iterator<Item = ([f32; 3], Look)> + Clone) {
    let is_of = |l: &Look| rows.contains(&palette::slot_in(&l.colour));
    let (of_rows, all) = (Near::new(original.clone().filter(|(_, l)| is_of(l))), Near::new(original));
    let mut first = vec![false; mesh.positions.len()];
    for t in mesh.indices.chunks(3) {
        if let Some(f) = first.get_mut(t[0] as usize) {
            *f = true;
        }
    }
    let row = f32::from(rows.first().copied().unwrap_or(0)) / 255.0;
    let of = |i: usize| {
        let Some(near) = (if first[i] { &of_rows } else { &all }) else { return [1.0, 1.0, row, 1.0] };
        most_like(mesh, i, near).colour
    };
    let mut colours: Vec<[f32; 4]> = (0..mesh.positions.len()).map(of).collect();
    colours.iter_mut().zip(&mesh.colors).for_each(|(c, own)| c[3] = own[3]);
    mesh.colors = colours;
}

/// The vertices of the original: their shader, place and look.
type Vertex = (u16, ([f32; 3], Look));

fn own_vertices(original: &Resource, vpath: &str) -> anyhow::Result<Vec<Vertex>> {
    let name = vpath.rsplit('/').next().unwrap_or(vpath).to_ascii_lowercase();
    let (stem, ext) = name.rsplit_once('.').unwrap_or((&name, ""));
    let (drawables, parts) = models::own_parts(original, stem, ext)?;
    let mut out = Vec::new();
    for (i, (_, d)) in drawables.iter().enumerate() {
        let place = parts.iter().find(|p| p.drawable == i).map_or(math::IDENTITY, |p| p.transform);
        for m in d.meshes.iter().filter(|m| m.colors.len() == m.positions.len()) {
            let vertices = m.positions.iter().zip(&m.colors).enumerate();
            out.extend(vertices.map(|(v, (p, c))| {
                let normal = m.normals.get(v).map_or([0.0; 3], |n| math::transform_dir(&place, *n));
                let look = Look { colour: *c, normal, uv: m.uvs.get(v).copied().unwrap_or_default() };
                (m.shader, (math::transform_point(&place, *p), look))
            }));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
