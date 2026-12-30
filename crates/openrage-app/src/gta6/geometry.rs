//! The models of GTA VI as OBJ files, and back.
//!
//! The OBJ holds the vertices of the most detailed level in their order, one
//! object per geometry, named `geometry_<drawable>_<number>`. Read back, the
//! vertices may be elsewhere and have other texture coordinates; their number
//! and the triangles must be the same (see [`rage_formats::drawable6::edit`]).
//! Coordinates are the game's: Z is up.

use std::collections::HashMap;
use std::fmt::Write;

use anyhow::{Context, Result, bail};
use rage_formats::drawable6::edit::{self, Geometry};
use rage_rpf::Rpf9;
use rage_rpf::rpf9::loose;

const NAME: &str = "geometry_";

/// Whether `vpath` names a model whose vertices can be changed.
pub fn is_model(vpath: &str) -> bool {
    let lower = vpath.to_ascii_lowercase();
    [".#dr", ".#dd", ".#ft"].iter().any(|ext| lower.ends_with(ext))
}

/// The model at entry `index` as an OBJ file.
pub fn to_obj(rpf: &Rpf9, index: usize) -> Result<String> {
    let (system, graphics) = super::rpf9::resource(rpf, index)?;
    Ok(obj_of(&edit::geometries(&system, &graphics)?))
}

fn obj_of(geometries: &[Geometry]) -> String {
    let mut out = String::from("# GTA VI model. Z is up. Move vertices, but keep their number and order.\n");
    let (mut first, mut first_uv) = (1, 1);
    for g in geometries {
        // (Writing to a string cannot fail.)
        let _ = writeln!(out, "o {NAME}{}_{}\nusemtl shader_{}", g.drawable, g.number, g.shader);
        for [x, y, z] in &g.positions {
            let _ = writeln!(out, "v {x} {y} {z}");
        }
        for [u, v] in &g.uvs {
            let _ = writeln!(out, "vt {u} {}", 1.0 - v);
        }
        for t in g.indices.as_chunks::<3>().0 {
            let corner = |i: u32| match g.uvs.is_empty() {
                true => format!("{}", first + i),
                false => format!("{}/{}", first + i, first_uv + i),
            };
            let _ = writeln!(out, "f {} {} {}", corner(t[0]), corner(t[1]), corner(t[2]));
        }
        first += g.positions.len() as u32;
        first_uv += g.uvs.len() as u32;
    }
    out
}

/// The model file `file` (as Extract saves it) with the vertices of an OBJ
/// file, and how many of them changed.
pub fn with_obj(file: &[u8], obj: &str) -> Result<(Vec<u8>, usize)> {
    let (_, facts) = loose::split(file).context("not a resource as Extract saves it")?;
    let mut out = file.to_vec();
    let (system, rest) = out.split_at_mut(facts.parts().0 as usize);
    let graphics = rest.get_mut(..facts.parts().1 as usize).context("the file is cut off")?;
    let mut geometries = edit::geometries(system, graphics)?;
    read_obj(obj, &mut geometries)?;
    let changed = edit::put(system, graphics, &geometries)?;
    Ok((out, changed))
}

/// What an object of an OBJ file holds.
#[derive(Default)]
struct Object {
    /// The number of its first vertex in the file, and its vertices.
    first: usize,
    positions: Vec<[f32; 3]>,
    /// Its triangles: vertex and texture coordinate numbers.
    corners: Vec<(usize, Option<usize>)>,
}

/// Puts the vertices of the OBJ file into the geometries its objects name.
fn read_obj(text: &str, geometries: &mut [Geometry]) -> Result<()> {
    let (objects, uvs) = objects_of(text)?;
    if objects.is_empty() {
        bail!("the OBJ file has no objects named {NAME}…: export the model as OBJ first and change that file");
    }
    for ((drawable, number), object) in objects {
        let name = format!("{NAME}{drawable}_{number}");
        let found = geometries.iter_mut().find(|g| (g.drawable, g.number) == (drawable, number));
        put_object(found.with_context(|| format!("{name}: the model has no such geometry"))?, &object, &uvs)
            .with_context(|| name)?;
    }
    Ok(())
}

fn put_object(geometry: &mut Geometry, object: &Object, uvs: &[[f32; 2]]) -> Result<()> {
    let (now, was) = (object.positions.len(), geometry.positions.len());
    if now != was {
        bail!("it has {now} vertices, the model's {was}: only moving vertices is possible, not adding or removing");
    }
    let local =
        |v: usize| v.checked_sub(object.first).filter(|v| *v < now).context("a triangle uses another object's vertex");
    let triangles = object.corners.iter().map(|(v, _)| Ok(local(*v)? as u32)).collect::<Result<Vec<u32>>>()?;
    if sorted(&triangles) != sorted(&geometry.indices) {
        bail!("its triangles are not the model's: only moving vertices is possible, not connecting them otherwise");
    }
    geometry.positions.clone_from(&object.positions);
    if geometry.uvs.is_empty() {
        return Ok(());
    }
    let mut seen: HashMap<usize, [f32; 2]> = HashMap::new();
    for (v, uv) in &object.corners {
        let Some(uv) = uv else { continue };
        let [u, v_up] = *uvs.get(*uv).context("a texture coordinate that does not exist")?;
        let (vertex, uv) = (local(*v)?, [u, 1.0 - v_up]);
        let before = seen.insert(vertex, uv);
        if before.is_some_and(|b| (0..2).any(|k| (b[k] - uv[k]).abs() > 1e-4)) {
            bail!("vertex {vertex} has several texture coordinates: a seam needs vertices the model does not have");
        }
        geometry.uvs[vertex] = uv;
    }
    Ok(())
}

/// Triangles in an order that does not depend on how they were listed. The
/// side they look to counts.
fn sorted(indices: &[u32]) -> Vec<[u32; 3]> {
    let turned = |t: &[u32; 3]| match t.iter().enumerate().min_by_key(|(_, v)| **v) {
        Some((k, _)) => [t[k], t[(k + 1) % 3], t[(k + 2) % 3]],
        None => *t,
    };
    let mut out: Vec<[u32; 3]> = indices.as_chunks::<3>().0.iter().map(turned).collect();
    out.sort_unstable();
    out
}

type Objects = Vec<((usize, usize), Object)>;

/// The objects that stand for geometries, and all texture coordinates.
fn objects_of(text: &str) -> Result<(Objects, Vec<[f32; 2]>)> {
    let (mut objects, mut uvs): (Objects, Vec<[f32; 2]>) = Default::default();
    let mut vertices = 0;
    let mut open = false;
    for (n, line) in text.lines().enumerate() {
        let mut words = line.split_whitespace();
        let at = || format!("line {}", n + 1);
        match words.next() {
            Some("o") => {
                let id = words.next().and_then(geometry_id);
                open = id.is_some();
                if let Some(id) = id {
                    objects.push((id, Object { first: vertices, ..Object::default() }));
                }
            }
            Some("v") => {
                let position = numbers::<3>(words).with_context(at)?;
                vertices += 1;
                if let Some((_, object)) = objects.last_mut().filter(|_| open) {
                    object.positions.push(position);
                }
            }
            Some("vt") => uvs.push(numbers::<2>(words).with_context(at)?),
            Some("f") => {
                let corners: Vec<_> =
                    words.map(|w| corner(w, vertices, uvs.len())).collect::<Option<_>>().with_context(at)?;
                if corners.len() != 3 {
                    bail!("{}: a face that is no triangle: keep the triangles as they were exported", at());
                }
                if let Some((_, object)) = objects.last_mut().filter(|_| open) {
                    object.corners.extend(corners);
                }
            }
            _ => {}
        }
    }
    Ok((objects, uvs))
}

/// The geometry an object's name stands for. Editors add to names
/// (`geometry_0_1_geometry_0_1`, `geometry_0_1.001`).
fn geometry_id(name: &str) -> Option<(usize, usize)> {
    let mut parts = name.strip_prefix(NAME)?.split(|c: char| !c.is_ascii_digit());
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

fn numbers<'a, const N: usize>(words: impl Iterator<Item = &'a str>) -> Result<[f32; N]> {
    let read = words.take(N).map(str::parse).collect::<Result<Vec<f32>, _>>()?;
    let read: Option<[f32; N]> = read.try_into().ok();
    read.filter(|v| v.iter().all(|v| v.is_finite())).context("numbers are missing")
}

/// A corner of a face, `vertex/texture coordinate/normal`, counted from 0.
fn corner(word: &str, vertices: usize, uvs: usize) -> Option<(usize, Option<usize>)> {
    let place = |text: &str, count: usize| match text.parse::<i64>().ok()? {
        0 => None,
        n if n > 0 => usize::try_from(n - 1).ok(),
        // Counted back from the last one.
        n => count.checked_sub(usize::try_from(-n).ok()?),
    };
    let mut parts = word.split('/');
    let vertex = place(parts.next()?, vertices)?;
    let uv = match parts.next() {
        None | Some("") => None,
        Some(text) => Some(place(text, uvs)?),
    };
    Some((vertex, uv))
}

#[cfg(test)]
mod tests;
