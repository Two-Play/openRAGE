//! Which meshes the export binds to a skeleton, and why the others stay rigid.

use crate::drawable::Mesh;

/// Why a mesh is exported without its skin weights. A mesh is bound only
/// as a whole: one vertex that cannot be makes all of it rigid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rigid {
    NoVertices,
    NoWeights,
    NoSkeleton,
    /// Its bones are named (by tag or hash) rather than numbered in the skeleton.
    UnresolvedBones,
    /// Not every vertex has bones and weights.
    IncompleteWeights,
    /// A vertex's weights do not add up to a usable sum, or one is negative.
    BadWeights,
    /// A vertex has weight on a bone the skeleton lacks.
    OutsideSkeleton,
}

impl Rigid {
    pub fn describe(self) -> &'static str {
        match self {
            Rigid::NoVertices => "it has no vertices",
            Rigid::NoWeights => "it has no skin weights",
            Rigid::NoSkeleton => "there is no skeleton",
            Rigid::UnresolvedBones => "its bones are not resolved to the skeleton",
            Rigid::IncompleteWeights => "not every vertex has skin weights",
            Rigid::BadWeights => "a vertex's weights add up to zero or are not numbers",
            Rigid::OutsideSkeleton => "a vertex has weight on a bone the skeleton lacks",
        }
    }
}

/// A mesh can be bound when all its vertices have usable, resolved influences.
pub fn has_skin_weights(mesh: &Mesh, bones: usize) -> bool {
    rigid_reason(mesh, bones).is_none()
}

/// Why the export leaves a mesh rigid with a skeleton of `bones` bones;
/// `None` if it is bound.
pub fn rigid_reason(mesh: &Mesh, bones: usize) -> Option<Rigid> {
    let n = mesh.positions.len();
    let checks = [
        (n == 0, Rigid::NoVertices),
        (mesh.bone_indices.is_empty() && mesh.bone_weights.is_empty(), Rigid::NoWeights),
        (bones == 0, Rigid::NoSkeleton),
        (!mesh.bone_tags.is_empty() || !mesh.bone_hashes.is_empty(), Rigid::UnresolvedBones),
        (mesh.bone_indices.len() != n || mesh.bone_weights.len() != n, Rigid::IncompleteWeights),
    ];
    if let Some((_, reason)) = checks.iter().find(|(fails, _)| *fails) {
        return Some(*reason);
    }
    let mut vertices = mesh.bone_indices.iter().zip(&mesh.bone_weights);
    vertices.find_map(|(joints, weights)| vertex_problem(joints, weights, bones))
}

/// What keeps a vertex's influences from being used: weights that do not
/// add up, or one on a bone the skeleton lacks.
fn vertex_problem(joints: &[u16; 4], weights: &[f32; 4], bones: usize) -> Option<Rigid> {
    let sum: f32 = weights.iter().sum();
    if !(sum.is_finite() && sum > 0.0) || weights.iter().any(|w| !w.is_finite() || *w < 0.0) {
        return Some(Rigid::BadWeights);
    }
    let outside = joints.iter().zip(weights).any(|(&joint, &weight)| weight > 0.0 && usize::from(joint) >= bones);
    outside.then_some(Rigid::OutsideSkeleton)
}
