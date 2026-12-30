//! Bone weights of a model file on the template's skeleton, and models of pieces that stand on bones.

use rage_formats::drawable::{Bone, Skeleton};
use rage_formats::ydr_write::{Blend, BoneSlots};

use super::super::skin::{Rig, on_pieces, pieces};
use super::super::*;

fn skeleton() -> Skeleton {
    let bone = |name: &str, parent, tag, x| Bone {
        name: name.to_owned(),
        parent,
        tag,
        translation: [x, 0.0, 0.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0; 3],
    };
    Skeleton { bones: vec![bone("root", -1, 0, 0.0), bone("arm", 0, 77, 2.0), bone("hand", 1, 88, 3.0)] }
}

/// Three vertices bound to the joints `arm.001` and `hand`; the last to a joint the skeleton lacks.
fn mesh() -> ObjMesh {
    let to = |a, b, w: f32| Blend { bones: [a, b, 0, 0], weights: [w, 1.0 - w, 0.0, 0.0] };
    ObjMesh {
        positions: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        indices: vec![0, 1, 2],
        part_names: vec![String::new()],
        parts: vec![0; 3],
        skin: Skin {
            joints: vec!["arm.001".into(), "hand".into(), "tail".into()],
            vertices: vec![to(0, 1, 0.75), to(1, 0, 1.0), to(2, 0, 1.0)],
        },
        ..Default::default()
    }
}

fn target(slots: Option<BoneSlots>) -> Target {
    let mut t = Target::new(Place::Main, Vec::new(), vec![0]);
    let slots = slots.map(|s| HashMap::from([(0, s)]));
    t.rig = Some(Rig { skeleton: skeleton(), nearest: None, slots, cloth: Vec::new() });
    t
}

#[test]
fn joints_named_like_bones_keep_their_weights() {
    let mut t = target(None);
    let blend = t.bind(&mesh(), &[true], 0).blend;
    assert_eq!((blend[0].bones, blend[0].weights), ([1, 2, 1, 1], [0.75, 0.25, 0.0, 0.0]));
    assert_eq!(blend[1].bones[0], 2);
    assert!(t.uses_own_weights());
    // A joint the skeleton lacks: the original's nearest vertex says it (here there is none).
    assert_eq!(blend[2].bones, Blend::default().bones);
}

#[test]
fn red_dead_redemption_2_bones_are_said_in_the_meshs_own_table() {
    let slots = |bones: &[u16], by_tag| Some(BoneSlots { bones: bones.to_vec(), by_tag });
    let bones = |s| target(s).bind(&mesh(), &[true], 0).blend.iter().map(|b| b.bones[0]).collect::<Vec<_>>();
    assert_eq!(bones(slots(&[0, 88, 77], true))[..2], [2, 1]);
    assert_eq!(bones(slots(&[2, 1], false))[..2], [1, 0]);
    // The mesh cannot be bound to the hand: its parent takes over.
    assert_eq!(bones(slots(&[0, 77], true))[..2], [1, 1]);
}

#[test]
fn the_originals_weights_stay_unless_the_file_has_others() {
    let mut t = target(Some(BoneSlots { bones: vec![0, 77, 88], by_tag: true }));
    let mut m = mesh();
    m.skin.vertices.truncate(2);
    m.positions.truncate(2);
    // The four strongest of the original's weights, which an export scales to a whole.
    let at = |bones, weights| Blend { bones, weights };
    t.rig.as_mut().unwrap().nearest = Weights::from_meshes(&[rage_formats::drawable::Mesh {
        positions: vec![m.positions[0], m.positions[0], m.positions[1]],
        bone_indices: vec![[0, 0, 0, 0], [2, 1, 0, 0], [2, 0, 0, 0]],
        bone_weights: vec![[1.0, 0.0, 0.0, 0.0], [0.2, 0.6, 0.0, 0.0], [0.9, 0.0, 0.0, 0.0]],
        ..Default::default()
    }]);
    assert!(t.bind(&m, &[true], 0).blend.is_empty());
    assert!(!t.uses_own_weights());
    m.skin.vertices[1] = at([0, 1, 0, 0], [0.2, 0.2, 0.0, 0.0]);
    let blend = t.bind(&m, &[true], 0).blend;
    assert_eq!((blend[1].bones[..2].to_vec(), blend[1].weights), (vec![1, 2], [0.5, 0.5, 0.0, 0.0]));
    assert!(t.uses_own_weights());
}

#[test]
fn rigid_pieces_go_into_the_space_of_their_bone() {
    let mut m = mesh();
    m.indices = vec![0, 1, 2, 1, 2, 0];
    let new = NewMesh { positions: m.positions, indices: m.indices, bones: vec![1, 2, 1], ..Default::default() };
    let out = on_pieces(new, &pieces(&[1, 2], &skeleton()));
    assert_eq!(out.iter().map(|p| p.model.as_ref().unwrap().bone).collect::<Vec<_>>(), [1, 2]);
    assert_eq!(out[0].positions[0], [-2.0, 0.0, 0.0]);
    assert_eq!(out[1].positions[0], [-5.0, 0.0, 0.0]);
    assert!(out.iter().all(|p| p.indices.len() == 3));
}

#[test]
fn bones_the_originals_meshes_do_not_use_and_unknown_joints_are_noted() {
    let mut t = target(Some(BoneSlots { bones: vec![0, 77], by_tag: true }));
    t.bind(&mesh(), &[true], 0);
    assert_eq!(t.missing_bones.iter().copied().collect::<Vec<_>>(), [88]);
    assert_eq!(t.unknown_joints.iter().map(String::as_str).collect::<Vec<_>>(), ["tail"]);
    // Numbers are not looked up by tag, so there is nothing to add.
    let mut t = target(Some(BoneSlots { bones: vec![0, 1], by_tag: false }));
    t.bind(&mesh(), &[true], 0);
    assert!(t.missing_bones.is_empty());
}

#[test]
fn simulated_cloth_keeps_what_the_original_has_in_place_of_weights() {
    let mut t = target(Some(BoneSlots { bones: vec![0, 77, 88], by_tag: true }));
    t.rig.as_mut().unwrap().cloth = vec![0];
    assert!(t.bind(&mesh(), &[true], 0).blend.is_empty());
    assert!(!t.uses_own_weights());
}

#[test]
fn a_part_that_numbers_its_bones_does_not_take_the_skeleton_it_is_worn_on() {
    let worn = |by_tag| {
        let mut t = target(Some(BoneSlots { bones: vec![0, 1], by_tag }));
        t.rig.as_mut().unwrap().skeleton = Skeleton::default();
        t.wear(&skeleton());
        t.rig.unwrap().skeleton.bones.len()
    };
    assert_eq!((worn(true), worn(false)), (3, 0));
}
