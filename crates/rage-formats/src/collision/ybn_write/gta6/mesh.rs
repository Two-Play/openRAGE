//! Triangles of a model file as the triangles of a GTA VI collision.
//!
//! A model file says nothing of a polygon but where it is and the name of its material. The rest (the other values of
//! the material, the group) comes from the collision as it is: a triangle that is still there keeps its own, a new or
//! moved one takes that of the nearest triangle of the same bound. Bounds no triangles are given for, the simple
//! shapes among the polygons, flags and transforms stay.

use std::collections::{BTreeMap, HashMap};

use rage_resource::{Resource, ResourceError};

use super::{Composite, Groups, Item, bad, items, to_xml, write};
use crate::geometry::{cross, normalize, sub};
use crate::math::{self, Mat4};
use crate::ybn::child_transform;
use crate::ybn_write::{BoundMaterial, Layer};

/// A triangle where it is in the whole collision.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Triangle {
    pub corners: [[f32; 3]; 3],
    /// The hash of its material; `None`: that of the nearest triangle.
    pub material: Option<u16>,
}

/// A collision with other triangles.
pub struct Replaced {
    /// `None` if nothing changed.
    pub file: Option<Resource>,
    /// How many triangles are as before, new or moved, and no longer there.
    pub kept: usize,
    pub new: usize,
    pub gone: usize,
}

/// Points to search for the nearest one, sorted along x.
struct Near(Vec<([f32; 3], usize)>);

impl Near {
    fn new(points: impl Iterator<Item = [f32; 3]>) -> Self {
        let mut sorted: Vec<_> = points.zip(0..).collect();
        sorted.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]));
        Self(sorted)
    }

    /// The nearest point that `takes` accepts, no farther away than `reach`.
    fn find(&self, p: [f32; 3], reach: f32, takes: impl Fn(usize) -> bool) -> Option<usize> {
        let start = self.0.partition_point(|(q, _)| q[0] < p[0]);
        let (before, after) = self.0.split_at(start);
        let mut best = (reach, None);
        search(before.iter().rev(), p, &takes, &mut best);
        search(after.iter(), p, &takes, &mut best);
        best.1
    }
}

/// Goes through points ever farther away along x until none can be nearer than the best one.
fn search<'a>(
    points: impl Iterator<Item = &'a ([f32; 3], usize)>,
    p: [f32; 3],
    takes: &impl Fn(usize) -> bool,
    best: &mut (f32, Option<usize>),
) {
    for (q, i) in points {
        if (q[0] - p[0]).abs() > best.0 {
            break;
        }
        let far = distance(*q, p);
        if (far < best.0 || best.1.is_none() && far <= best.0) && takes(*i) {
            *best = (far, Some(*i));
        }
    }
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    sub(a, b).iter().map(|d| d * d).sum::<f32>().sqrt()
}

fn centre(t: &[[f32; 3]; 3]) -> [f32; 3] {
    std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0)
}

/// Whether a triangle has no area, so that no model file holds it.
fn is_flat(t: &[[f32; 3]; 3]) -> bool {
    !normalize(cross(sub(t[1], t[0]), sub(t[2], t[0]))).iter().all(|c| c.is_finite())
}

/// Whether the corners are the same, whichever of them comes first.
fn same_corners(a: &[[f32; 3]; 3], b: &[[f32; 3]; 3], reach: f32) -> bool {
    (0..3).any(|first| (0..3).all(|k| distance(a[k], b[(k + first) % 3]) <= reach))
}

/// A mesh as it is, in the place it has in the whole collision.
struct Old<'a> {
    layer: &'a Layer,
    groups: &'a Groups,
    vertices: Near,
    triangles: Vec<[[f32; 3]; 3]>,
    centres: Near,
    /// How far apart two places are at most that the file cannot tell apart.
    reach: f32,
}

impl<'a> Old<'a> {
    fn new((layer, groups): &'a (Layer, Groups), place: &Mat4) -> Result<Self, ResourceError> {
        let vertices: Vec<_> = layer.mesh.positions.iter().map(|&p| math::transform_point(place, p)).collect();
        let corner = |i: u32| vertices.get(i as usize).copied().ok_or_else(|| bad("a triangle names no vertex"));
        let triangles = layer
            .mesh
            .indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| Ok([corner(t[0])?, corner(t[1])?, corner(t[2])?]))
            .collect::<Result<Vec<_>, ResourceError>>()?;
        let reach = (0..3).map(|k| step(vertices.iter().map(|v| v[k]))).fold(0.0, f32::max);
        let centres = Near::new(triangles.iter().map(centre));
        Ok(Self { layer, groups, vertices: Near::new(vertices.into_iter()), triangles, centres, reach })
    }

    fn material(&self, triangle: usize) -> u8 {
        self.layer.mesh.materials.get(triangle).copied().flatten().unwrap_or(0)
    }

    fn is_of(&self, triangle: usize, material: Option<u16>) -> bool {
        let own = self.layer.materials.get(usize::from(self.material(triangle)));
        material.is_none_or(|hash| own.is_some_and(|m| m.hash == hash))
    }

    /// The triangle that `t` is, if it is there and not one of `taken`.
    fn same(&self, t: &Triangle, taken: &[bool]) -> Option<usize> {
        self.centres.find(centre(&t.corners), self.reach, |i| {
            !taken[i] && self.is_of(i, t.material) && same_corners(&t.corners, &self.triangles[i], self.reach)
        })
    }

    /// The nearest triangle, of the same material if there is one.
    fn nearest(&self, t: &Triangle) -> Option<usize> {
        let at = centre(&t.corners);
        let of_material = self.centres.find(at, f32::INFINITY, |i| self.is_of(i, t.material));
        of_material.or_else(|| self.centres.find(at, f32::INFINITY, |_| true))
    }
}

/// The step between two places the file can tell apart along an axis, or that numbers of that size can.
fn step(values: impl Iterator<Item = f32>) -> f32 {
    let (low, high) = values.fold((f32::MAX, f32::MIN), |(low, high), v| (low.min(v), high.max(v)));
    ((high - low) / 65534.0).max(low.abs().max(high.abs()) * f32::EPSILON * 2.0)
}

/// A mesh being put together from the old one and new triangles.
struct Mesh<'a> {
    old: &'a Old<'a>,
    /// From the whole collision back to the bound.
    back: Mat4,
    layer: Layer,
    groups: Vec<u16>,
    added: HashMap<[u32; 3], u32>,
}

impl Mesh<'_> {
    fn push(&mut self, indices: [u32; 3], material: u8, like: Option<usize>) {
        self.layer.mesh.indices.extend(indices);
        self.layer.mesh.materials.push(Some(material));
        if !self.old.groups.of.is_empty() {
            self.groups.push(like.map_or(0, |i| self.old.groups.of[i]));
        }
    }

    fn keep(&mut self, i: usize) {
        let t = self.old.layer.mesh.indices.as_chunks::<3>().0[i];
        self.push(t, self.old.material(i), Some(i));
    }

    /// The vertex at `p`: the old one there, else a new one.
    fn vertex(&mut self, p: [f32; 3]) -> u32 {
        if let Some(i) = self.old.vertices.find(p, self.old.reach, |_| true) {
            return i as u32;
        }
        let positions = &mut self.layer.mesh.positions;
        *self.added.entry(p.map(f32::to_bits)).or_insert_with(|| {
            positions.push(math::transform_point(&self.back, p));
            positions.len() as u32 - 1
        })
    }

    /// The number of the material `hash`: the one of the triangle `like` if it is that, else one of the bound, else a
    /// new one with the values it has in another bound.
    fn material(&mut self, hash: Option<u16>, like: Option<usize>, all: &[BoundMaterial]) -> Result<u8, ResourceError> {
        if let Some(i) = like.filter(|&i| self.old.is_of(i, hash)) {
            return Ok(self.old.material(i));
        }
        let hash = hash.unwrap_or(BoundMaterial::default().hash);
        let materials = &mut self.layer.materials;
        let at = materials.iter().position(|m| m.hash == hash).unwrap_or_else(|| {
            let known = all.iter().find(|m| m.hash == hash).copied();
            materials.push(known.unwrap_or(BoundMaterial { hash, ..BoundMaterial::default() }));
            materials.len() - 1
        });
        u8::try_from(at).ok().filter(|&i| i < u8::MAX).ok_or_else(|| bad("a mesh has at most 255 materials"))
    }

    fn add(&mut self, t: &Triangle, all: &[BoundMaterial]) -> Result<(), ResourceError> {
        let like = self.old.nearest(t);
        let material = self.material(t.material, like, all)?;
        let corners = t.corners.map(|p| self.vertex(p));
        self.push(corners, material, like);
        Ok(())
    }

    /// The mesh without the vertices nothing uses any more.
    fn done(mut self) -> (Layer, Groups) {
        let triangles = self.old.triangles.len();
        self.groups.extend(self.old.groups.of.iter().skip(triangles));
        let positions = std::mem::take(&mut self.layer.mesh.positions);
        let mut moved: HashMap<u32, u32> = HashMap::new();
        let mut place = |v: &mut u32, out: &mut Vec<[f32; 3]>| {
            *v = *moved.entry(*v).or_insert_with(|| {
                out.push(positions[*v as usize]);
                out.len() as u32 - 1
            });
        };
        let mesh = &mut self.layer.mesh;
        mesh.indices.iter_mut().for_each(|v| place(v, &mut mesh.positions));
        for primitive in &mut self.layer.primitives {
            let count = primitive.points().len();
            primitive.vertices[..count].iter_mut().for_each(|v| place(v, &mut mesh.positions));
        }
        (self.layer, Groups { names: self.old.groups.names.clone(), of: self.groups })
    }
}

/// The mesh with the triangles `new`, and how many of them are as before, new, and no longer there. `None` for a mesh
/// that has these triangles already.
type Made = (Option<(Layer, Groups)>, [usize; 3]);

fn replaced(
    mesh: &(Layer, Groups),
    place: &Mat4,
    new: &[Triangle],
    all: &[BoundMaterial],
) -> Result<Made, ResourceError> {
    let old = Old::new(mesh, place)?;
    let mut taken = vec![false; old.triangles.len()];
    let mut added = Vec::new();
    for t in new {
        match old.same(t, &taken) {
            Some(i) => taken[i] = true,
            None => added.push(t),
        }
    }
    let kept = taken.iter().filter(|t| **t).count();
    // No model file holds these, so they are not gone.
    old.triangles.iter().zip(&mut taken).filter(|(t, _)| is_flat(t)).for_each(|(_, taken)| *taken = true);
    let gone = taken.iter().filter(|t| !**t).count();
    let counts = [kept, added.len(), gone];
    if added.is_empty() && gone == 0 {
        return Ok((None, counts));
    }
    if !old.groups.fit() {
        return Err(bad("it is not known of which group each of its polygons is, so its triangles have to stay"));
    }
    let mut layer = old.layer.clone();
    layer.mesh.indices.clear();
    layer.mesh.materials.clear();
    let back = math::inverse_affine(place);
    let mut made = Mesh { old: &old, back, layer, groups: Vec::new(), added: HashMap::new() };
    (0..taken.len()).filter(|&i| taken[i]).for_each(|i| made.keep(i));
    for t in added {
        made.add(t, all)?;
    }
    Ok((Some(made.done()), counts))
}

/// The bounds that are triangle meshes, by their number.
pub fn mesh_bounds(res: &Resource) -> Result<Vec<usize>, ResourceError> {
    let (items, _) = items(&to_xml(res)?)?;
    Ok(items.iter().enumerate().filter(|(_, i)| i.mesh.is_some()).map(|(i, _)| i).collect())
}

/// The materials of all meshes.
fn all_materials(items: &[Item]) -> Vec<BoundMaterial> {
    items.iter().filter_map(|i| i.mesh.as_ref()).flat_map(|(layer, _)| layer.materials.iter().copied()).collect()
}

/// Where each bound is in the whole collision.
fn places(res: &Resource, count: usize, composite: bool) -> Result<Vec<Mat4>, ResourceError> {
    if !composite {
        return Ok(vec![math::IDENTITY; count]);
    }
    let transforms = Composite::read(res)?.transforms;
    (0..count as u64).map(|i| child_transform(res, transforms, i)).collect()
}

/// Puts the triangles `new` into a bound; gives how many are as before, new, and no longer there.
fn put(item: &mut Item, place: &Mat4, new: &[Triangle], all: &[BoundMaterial]) -> Result<[usize; 3], ResourceError> {
    let mesh = item.mesh.as_mut().ok_or_else(|| bad("it is no triangle mesh"))?;
    let (made, counts) = replaced(mesh, place, new, all)?;
    if let Some(made) = made {
        *mesh = made;
    }
    Ok(counts)
}

/// The collision with the triangles `new` in the bounds of these numbers; the other bounds stay.
pub fn with_triangles(res: &Resource, new: &BTreeMap<usize, Vec<Triangle>>) -> Result<Replaced, ResourceError> {
    let (old, composite) = items(&to_xml(res)?)?;
    let (all, places) = (all_materials(&old), places(res, old.len(), composite.is_some())?);
    let mut changed = old.clone();
    let mut counts = [0; 3];
    for (&i, triangles) in new {
        let item = changed.get_mut(i).ok_or_else(|| bad(format!("the collision has no bound {i}")))?;
        let of = put(item, &places[i], triangles, &all).map_err(|e| bad(format!("bound {i}: {e}")))?;
        counts = std::array::from_fn(|k| counts[k] + of[k]);
    }
    let [kept, added, gone] = counts;
    let file = (changed != old).then(|| write(res, &old, &changed, composite.is_some())).transpose()?;
    Ok(Replaced { file, kept, new: added, gone })
}

#[cfg(test)]
mod tests;
