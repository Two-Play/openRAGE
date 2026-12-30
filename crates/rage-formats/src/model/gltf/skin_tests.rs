//! Skins: which meshes are bound and why the others are not, and skins shared between placements.

use super::tests::{bone, identity_node, shader, split, triangle_mesh};
use super::*;

fn weighted(joints: [u16; 4], weights: [f32; 4]) -> Mesh {
    Mesh { bone_indices: vec![joints; 3], bone_weights: vec![weights; 3], ..triangle_mesh(0) }
}

#[test]
fn the_reason_a_mesh_stays_rigid_is_named() {
    let ok = weighted([0, 1, 0, 0], [0.5, 0.5, 0.0, 0.0]);
    assert_eq!(rigid_reason(&ok, 2), None);
    assert_eq!(rigid_reason(&Mesh::default(), 2), Some(Rigid::NoVertices));
    assert_eq!(rigid_reason(&triangle_mesh(0), 2), Some(Rigid::NoWeights));
    assert_eq!(rigid_reason(&ok, 0), Some(Rigid::NoSkeleton));
    assert_eq!(rigid_reason(&Mesh { bone_hashes: vec![7], ..ok.clone() }, 2), Some(Rigid::UnresolvedBones));
    assert_eq!(rigid_reason(&Mesh { bone_tags: vec![7], ..ok.clone() }, 2), Some(Rigid::UnresolvedBones));
    assert_eq!(
        rigid_reason(&Mesh { bone_weights: vec![[1.0; 4]; 2], ..ok.clone() }, 2),
        Some(Rigid::IncompleteWeights)
    );
    assert_eq!(rigid_reason(&weighted([0, 1, 0, 0], [0.0; 4]), 2), Some(Rigid::BadWeights));
    assert_eq!(rigid_reason(&weighted([0, 1, 0, 0], [f32::NAN, 1.0, 0.0, 0.0]), 2), Some(Rigid::BadWeights));
    assert_eq!(rigid_reason(&weighted([0, 1, 0, 0], [1.5, -0.5, 0.0, 0.0]), 2), Some(Rigid::BadWeights));
    assert_eq!(rigid_reason(&weighted([0, 5, 0, 0], [0.5, 0.5, 0.0, 0.0]), 2), Some(Rigid::OutsideSkeleton));
    // One vertex is enough.
    let mut one = ok.clone();
    one.bone_indices[1] = [9, 0, 0, 0];
    one.bone_weights[1] = [1.0, 0.0, 0.0, 0.0];
    assert_eq!(rigid_reason(&one, 2), Some(Rigid::OutsideSkeleton));
    assert!(Rigid::OutsideSkeleton.describe().contains("skeleton lacks"));
}

fn rig() -> Skeleton {
    Skeleton { bones: vec![bone("root", -1, [0.0; 3]), bone("tip", 0, [1.0, 0.0, 0.0])] }
}

fn part() -> Drawable {
    Drawable {
        meshes: vec![weighted([0, 1, 0, 0], [0.5, 0.5, 0.0, 0.0])],
        shaders: vec![shader(&[])],
        ..Default::default()
    }
}

fn scene<'s>(
    drawables: &[(&str, &Drawable)],
    nodes: &[Node],
    skeleton: &dyn Fn(usize) -> Option<&'s Skeleton>,
) -> String {
    split(&write_glb_scene_with_skins("ped", drawables, nodes, &|_, _| None, &|_, _| Some([1.0; 4]), skeleton)).0
}

#[test]
fn drawables_on_one_skeleton_in_one_place_share_one_skin() {
    let (rig, parts) = (rig(), [part(), part(), part()]);
    let drawables = [("head", &parts[0]), ("body", &parts[1]), ("feet", &parts[2])];
    let nodes = [identity_node("head", 0), identity_node("body", 1), identity_node("feet", 2)];
    let json = scene(&drawables, &nodes, &|_| Some(&rig));
    assert_eq!(json.matches("\"inverseBindMatrices\"").count(), 1, "{json}");
    assert_eq!(json.matches("\"type\":\"MAT4\"").count(), 1, "{json}");
    assert_eq!(json.matches("\"name\":\"root\"").count(), 1, "one set of joints: {json}");
    assert_eq!(json.matches("\"skin\":0}").count(), 3, "{json}");
    assert!(json.contains("\"skins\":[{\"joints\":[3,4],"), "{json}");
    // The joints hang below the first placement; the others are only their meshes, without an empty node above.
    assert!(json.contains("\"children\":[1,5,6]") && json.contains("\"children\":[2,3]"), "{json}");
    assert_eq!(json.matches("\"name\":\"body\"").count(), 2, "its mesh and its node: {json}");
}

#[test]
fn placements_in_different_places_keep_their_own_joints() {
    let (rig, part) = (rig(), part());
    let moved = math::from_trs([3.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], [1.0; 3]);
    let nodes =
        [identity_node("here", 0), Node { name: "there".into(), mesh: 0, transform: moved }, identity_node("again", 0)];
    let json = scene(&[("ped", &part)], &nodes, &|_| Some(&rig));
    assert_eq!(json.matches("\"joints\"").count(), 2, "{json}");
    assert_eq!(json.matches("\"name\":\"root\"").count(), 2, "{json}");
    // Both skins use the one accessor of the skeleton's inverse bind matrices.
    assert_eq!(json.matches("\"type\":\"MAT4\"").count(), 1, "{json}");
    assert_eq!(json.matches("\"skin\":0}").count(), 2, "the third placement shares the first one's: {json}");
    assert_eq!(json.matches("\"skin\":1}").count(), 1, "{json}");
}

#[test]
fn drawables_with_skeletons_of_their_own_keep_their_own_skins() {
    let (a, b) = (Drawable { skeleton: Some(rig()), ..part() }, Drawable { skeleton: Some(rig()), ..part() });
    let drawables = [("a", &a), ("b", &b)];
    let own = |d: usize| drawables[d].1.skeleton.as_ref();
    let json = scene(&drawables, &[identity_node("a", 0), identity_node("b", 1)], &own);
    assert_eq!(json.matches("\"joints\"").count(), 2, "{json}");
    assert_eq!(json.matches("\"type\":\"MAT4\"").count(), 2, "{json}");
}
