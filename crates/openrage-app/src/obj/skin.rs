//! What the vertices of a model file move with: the bone weights it brings (glTF), put on the template's
//! bones by name, and the rigid pieces of models whose meshes stand on bones.

use std::collections::{BTreeSet, HashMap};

use rage_formats::drawable::Skeleton;
use rage_formats::math::{self, Mat4};
use rage_formats::ydr_write::{Blend, BoneSlots, MeshModel, NewMesh};

use super::{ObjMesh, Target, Weights};

/// The bone weights of a mesh's vertices.
#[derive(Debug, Clone, Default)]
pub struct Skin {
    /// The names of the joints the vertices are bound to.
    pub joints: Vec<String>,
    /// Per vertex up to four of them with their weights (all 0: the vertex is bound to none), or empty.
    pub vertices: Vec<Blend>,
}

impl Skin {
    pub(super) fn without_vertices(&self) -> Self {
        Self { joints: self.joints.clone(), vertices: Vec::new() }
    }

    pub(super) fn copy_vertex(&mut self, from: &Self, vertex: usize) {
        self.vertices.extend(from.vertices.get(vertex));
    }
}

/// What a place's vertices can be bound to.
#[derive(Debug, Clone)]
pub(super) struct Rig {
    pub(super) skeleton: Skeleton,
    /// For vertices the file does not bind: the original's nearest one, as skeleton bones.
    pub(super) nearest: Option<Weights>,
    /// RDR2: what the blend indices of each shader's meshes stand for; without it they are skeleton bones.
    pub(super) slots: Option<HashMap<u16, BoneSlots>>,
    /// RDR2: the shaders of cloth the game simulates. What their vertices hold are no bone weights, so those of a
    /// file (an export has some that fit the body) do not take their place.
    pub(super) cloth: Vec<u16>,
}

/// The shaders of a place whose meshes bend with several bones, though its others are fixed.
#[derive(Debug, Clone)]
pub(super) struct Bending {
    pub(super) shaders: Vec<u16>,
    /// The original's weights, for vertices the file does not bind.
    pub(super) nearest: Option<Weights>,
}

/// A bone a rigid piece of the model stands on.
#[derive(Debug, Clone)]
pub(super) struct Piece {
    pub(super) bone: u16,
    /// From model space to the bone's.
    pub(super) to_bone: Mat4,
}

/// The pieces on `bones` of `skeleton`.
pub(super) fn pieces(bones: &[u16], skeleton: &Skeleton) -> Vec<Piece> {
    let world = skeleton.world_transforms();
    let at = |b: u16| world.get(usize::from(b)).copied().filter(|_| b != 0).unwrap_or(math::IDENTITY);
    bones.iter().map(|&bone| Piece { bone, to_bone: math::inverse_affine(&at(bone)) }).collect()
}

/// The bones of a mesh's vertices: one each, or a blend.
#[derive(Default)]
pub(super) struct Bound {
    pub(super) bones: Vec<u16>,
    pub(super) blend: Vec<Blend>,
}

/// What follows a dirt texture's name in a GLB export.
pub(super) const DIRT: &str = "_dirt_";

/// Weights below this are none.
const NO_WEIGHT: f32 = 1e-3;

/// A vertex bound to one bone, whose weight the game's vehicles keep in the third place.
fn single(bone: u16) -> Blend {
    Blend { bones: [bone; 4], weights: [0.0, 0.0, 1.0, 0.0] }
}

fn strongest(b: &Blend) -> usize {
    (0..4).max_by(|&x, &y| b.weights[x].total_cmp(&b.weights[y])).unwrap_or(0)
}

/// The weights scaled so that they add up to one.
fn whole(mut b: Blend) -> Blend {
    let sum: f32 = b.weights.iter().sum();
    if sum > NO_WEIGHT {
        b.weights.iter_mut().for_each(|w| *w /= sum);
    }
    b
}

/// Whether two vertices are bound alike, as exactly as the game stores it.
fn alike(a: &Blend, b: &Blend) -> bool {
    let weight = |of: &Blend, bone| -> f32 { (0..4).filter(|&k| of.bones[k] == bone).map(|k| of.weights[k]).sum() };
    a.bones.iter().chain(&b.bones).all(|&bone| (weight(a, bone) - weight(b, bone)).abs() < 0.02)
}

/// The vertex's joints as bones of the skeleton; `None` if it is bound to none, or to one the skeleton lacks.
fn on_skeleton(vertex: &Blend, bones: &[Option<u16>]) -> Option<Blend> {
    let mut out = Blend::default();
    for k in 0..4 {
        if vertex.weights[k] > 0.0 {
            out.bones[k] = bones.get(usize::from(vertex.bones[k])).copied().flatten()?;
            out.weights[k] = vertex.weights[k];
        }
    }
    let first = out.bones[strongest(&out)];
    // Unused places hold a bone the mesh needs anyway, not the root.
    (0..4).filter(|&k| out.weights[k] <= 0.0).for_each(|k| out.bones[k] = first);
    (vertex.weights.iter().sum::<f32>() > NO_WEIGHT).then_some(out)
}

/// `blend` in the indices of an RDR2 geometry. A bone its meshes cannot be bound to gives way to its nearest
/// parent they can; `missing` gets its tag.
fn in_slots(blend: &Blend, slots: &BoneSlots, skeleton: &Skeleton, missing: &mut BTreeSet<u16>) -> Blend {
    let mut index = |mut bone: usize| -> u16 {
        if let Some(b) = skeleton.bones.get(bone).filter(|b| slots.by_tag && !slots.bones.contains(&b.tag)) {
            missing.insert(b.tag);
        }
        for _ in 0..skeleton.bones.len().max(1) {
            let Some(b) = skeleton.bones.get(bone) else { break };
            let id = if slots.by_tag { b.tag } else { bone as u16 };
            if let Some(k) = slots.bones.iter().position(|s| *s == id) {
                return k as u16;
            }
            let Ok(parent) = usize::try_from(b.parent) else { break };
            bone = parent;
        }
        0
    };
    let mut out = Blend { bones: [0; 4], weights: blend.weights };
    (0..4).filter(|&k| blend.weights[k] > 0.0).for_each(|k| out.bones[k] = index(usize::from(blend.bones[k])));
    out
}

impl Target {
    /// Gives a place without bones of its own the skeleton it is worn on.
    pub(super) fn wear(&mut self, skeleton: &Skeleton) {
        // Bones said by number are not those of the skeleton it is worn on.
        let by_number = |r: &Rig| r.slots.as_ref().is_some_and(|s| s.values().any(|s| !s.by_tag));
        if let Some(rig) = self.rig.as_mut().filter(|r| r.skeleton.bones.is_empty() && !by_number(r)) {
            rig.skeleton = skeleton.clone();
        }
    }

    /// Whether shader `shader` of the template shows the picture `name`.
    pub(super) fn shows(&self, shader: u16, name: &str) -> bool {
        let name = super::texture_name(name);
        // The export makes a picture of its own of dirt, for every mask.
        let same = |t: &str| {
            let rest = name.strip_prefix(&super::texture_name(t));
            rest.is_some_and(|r| r.is_empty() || r.starts_with(DIRT))
        };
        self.infos.iter().any(|i| i.index == shader && i.texture.as_deref().is_some_and(same))
            || self.labels_of(shader).any(same)
    }

    /// Whether the place's vertices are bound to bones.
    pub fn is_skinned(&self) -> bool {
        self.has_weights() || self.rig.as_ref().is_some_and(|r| r.slots.is_some())
    }

    /// The shaders meshes here can use, with the names an export gives their materials.
    pub fn usable(&self) -> impl Iterator<Item = (u16, String)> {
        self.shaders.iter().map(|&s| (s, self.shader_names.get(usize::from(s)).cloned().unwrap_or(format!("#{s}"))))
    }

    /// Whether vertices of the file kept the bones it binds them to.
    pub fn uses_own_weights(&self) -> bool {
        self.own_weights
    }

    /// Whether meshes of `shader` bend with bones, unlike the others here.
    pub(super) fn bends(&self, shader: u16) -> bool {
        self.bending.as_ref().is_some_and(|b| b.shaders.contains(&shader))
    }

    /// The bones of the vertices of `m`, which bend: the file's own, else the original's nearest ones.
    fn bend(&self, m: &ObjMesh, own: &[Option<Blend>]) -> Bound {
        let nearest = self.bending.as_ref().and_then(|b| b.nearest.as_ref());
        let at = |i: usize, p: &[f32; 3]| own.get(i).copied().flatten().or_else(|| nearest.map(|w| w.nearest(*p)));
        let blend: Option<Vec<Blend>> = m.positions.iter().enumerate().map(|(i, p)| at(i, p)).collect();
        Bound { bones: Vec::new(), blend: blend.unwrap_or_default() }
    }

    /// What the vertices of `m` move with. `here`: which of its parts have vertices.
    pub(super) fn bind(&mut self, m: &ObjMesh, here: &[bool], shader: u16) -> Bound {
        let own = self.own_blends(m, shader);
        let bends = self.bends(shader);
        let fixed = self.bending.is_some() && self.bones.is_none() && !bends;
        self.own_weights |= !fixed && own.iter().any(Option::is_some);
        if bends {
            return self.bend(m, &own);
        }
        if fixed {
            return Bound::default();
        }
        if self.bones.is_some() {
            return self.bind_to_bones(m, here, &own);
        }
        if own.iter().all(Option::is_none) {
            let blend = self.weights.as_ref().map(|w| m.positions.iter().map(|p| w.nearest(*p)).collect());
            return Bound { bones: Vec::new(), blend: blend.unwrap_or_default() };
        }
        let Some(rig) = &self.rig else { return Bound::default() };
        let nearest = |i: usize| rig.nearest.as_ref().map_or_else(Blend::default, |w| w.nearest(m.positions[i]));
        let blend = own.into_iter().enumerate().map(|(i, b)| b.unwrap_or_else(|| nearest(i)));
        let slots = rig.slots.as_ref().map(|s| s.get(&shader));
        let missing = &mut self.missing_bones;
        let blend = match slots {
            Some(Some(slots)) => blend.map(|b| in_slots(&b, slots, &rig.skeleton, missing)).collect(),
            Some(None) => Vec::new(),
            None => blend.collect(),
        };
        Bound { bones: Vec::new(), blend }
    }

    /// Per vertex the bones of the skeleton the file binds it to, where it does.
    fn own_blends(&mut self, m: &ObjMesh, shader: u16) -> Vec<Option<Blend>> {
        let Some(rig) = &self.rig else { return Vec::new() };
        if m.skin.vertices.len() != m.positions.len() || rig.skeleton.bones.is_empty() || rig.cloth.contains(&shader) {
            return Vec::new();
        }
        let bones: Vec<Option<u16>> =
            m.skin.joints.iter().map(|j| find_bone(&rig.skeleton, j).map(|b| b as u16)).collect();
        let own: Vec<_> = m.skin.vertices.iter().map(|v| on_skeleton(v, &bones)).collect();
        if rig.slots.as_ref().is_none_or(|s| !s.contains_key(&shader)) {
            return own;
        }
        let used =
            m.skin.vertices.iter().flat_map(|v| (0..4).filter(|&k| v.weights[k] > NO_WEIGHT).map(|k| v.bones[k]));
        let unknown = used.map(usize::from).filter(|&j| bones.get(j).is_some_and(Option::is_none));
        self.unknown_joints.extend(unknown.map(|j| m.skin.joints[j].clone()));
        // RDR2: a file says four of up to eight weights, and has bones that only the part knows (of its hair) on
        // the ped's nearest one: the original's stay unless the file has others.
        let own: Vec<_> = own.into_iter().map(|b| b.map(whole)).collect();
        let kept = |(b, p): (&Option<Blend>, &[f32; 3])| {
            let original = |b| rig.nearest.as_ref().is_some_and(|w| w.at(*p).any(|o| alike(b, &whole(o))));
            b.as_ref().is_none_or(original)
        };
        if own.iter().zip(&m.positions).all(kept) { Vec::new() } else { own }
    }

    /// Vehicles and models of rigid pieces: every vertex on the bone the file binds it to, else on the one its
    /// part is named after.
    fn bind_to_bones(&mut self, m: &ObjMesh, here: &[bool], own: &[Option<Blend>]) -> Bound {
        let Some(bones) = &mut self.bones else { return Bound::default() };
        let mut needed = vec![own.is_empty(); m.part_names.len()];
        for (part, blend) in m.parts.iter().zip(own) {
            needed[usize::from(*part)] |= blend.is_none();
        }
        let names = m.part_names.iter().zip(here.iter().zip(&needed));
        let of: Vec<u16> = names.map(|(p, (&h, &n))| if h && n { bones.bone_of(p) } else { 0 }).collect();
        let by_name = |i: usize| of[usize::from(m.parts[i])];
        let blended = own.iter().flatten().any(|b| b.weights.iter().filter(|w| **w > NO_WEIGHT).count() > 1);
        let own_at = |i: usize| own.get(i).copied().flatten();
        let vertices = 0..m.positions.len();
        if blended && self.pieces.is_empty() {
            let blend = vertices.map(|i| own_at(i).unwrap_or_else(|| single(by_name(i)))).collect();
            return Bound { bones: Vec::new(), blend };
        }
        let bone = |i: usize| own_at(i).map_or_else(|| by_name(i), |b| b.bones[strongest(&b)]);
        Bound { bones: vertices.map(bone).collect(), blend: Vec::new() }
    }
}

/// The bone a joint is named after; tools add a number to names they have twice.
fn find_bone(skeleton: &Skeleton, joint: &str) -> Option<usize> {
    skeleton
        .find_name(joint)
        .or_else(|| skeleton.bones.iter().position(|b| b.name.eq_ignore_ascii_case(joint)))
        .or_else(|| skeleton.find_name(super::without_copy_number(joint)))
}

/// A mesh of a model whose pieces stand on bones: one per bone, in its space.
pub(super) fn on_pieces(mesh: NewMesh, pieces: &[Piece]) -> Vec<NewMesh> {
    let mut out = Vec::new();
    for (index, piece) in pieces.iter().enumerate() {
        // A triangle goes with its first corner; one on no piece with the first piece.
        let on = |t: &[u32; 3]| {
            let bone = mesh.bones.get(t[0] as usize).copied().unwrap_or(0);
            pieces.iter().position(|p| p.bone == bone).unwrap_or(0) == index
        };
        let triangles: Vec<[u32; 3]> = mesh.indices.as_chunks::<3>().0.iter().filter(|t| on(t)).copied().collect();
        if triangles.is_empty() {
            continue;
        }
        let mut part = pick(&mesh, &triangles);
        part.positions.iter_mut().for_each(|p| *p = math::transform_point(&piece.to_bone, *p));
        part.normals.iter_mut().for_each(|n| *n = math::transform_dir(&piece.to_bone, *n));
        part.model = Some(MeshModel {
            index: index as u16,
            skinned: false,
            bone: piece.bone.min(255) as u8,
            bone_count: 0,
            render_mask: None,
        });
        out.push(part);
    }
    out
}

/// The vertices some triangles use, in their order.
fn pick(m: &NewMesh, triangles: &[[u32; 3]]) -> NewMesh {
    let mut used: Vec<u32> = triangles.iter().flatten().copied().collect();
    used.sort_unstable();
    used.dedup();
    fn of<T: Copy>(list: &[T], used: &[u32]) -> Vec<T> {
        used.iter().filter_map(|&i| list.get(i as usize).copied()).collect()
    }
    NewMesh {
        shader: m.shader,
        positions: of(&m.positions, &used),
        normals: of(&m.normals, &used),
        uvs: of(&m.uvs, &used),
        colors: of(&m.colors, &used),
        indices: triangles.iter().flatten().filter_map(|i| used.binary_search(i).ok()).map(|i| i as u32).collect(),
        ..Default::default()
    }
}
