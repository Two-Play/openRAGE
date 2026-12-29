use super::super::*;
use super::support::*;

#[test]
fn the_slot_is_the_blue_of_the_vertex_colour_as_a_byte() {
    let mesh = Mesh {
        colors: vec![
            [0.0, 0.0, 0.0, 1.0],
            slot_colour(5),
            [0.0, 0.0, 2.0, 1.0],
            [0.0, 0.0, -1.0, 1.0],
            [0.0, 0.0, 0.5, 1.0],
        ],
        ..Default::default()
    };
    let slots: Vec<u8> = (0..5).map(|v| slot_of(&mesh, v)).collect();
    assert_eq!(slots, [0, 5, 255, 0, 128]);
    assert_eq!(slot_of(&mesh, 99), 0, "a vertex without a colour is in slot 0");
}

#[test]
fn a_submesh_keeps_only_the_vertices_its_triangles_use_in_their_order() {
    let mesh = Mesh {
        shader: 4,
        bone_tags: vec![7],
        positions: (0..5).map(|i| [i as f32, 0.0, 0.0]).collect(),
        normals: (0..5).map(|i| [0.0, i as f32, 0.0]).collect(),
        uvs: (0..5).map(|i| [i as f32, 1.0]).collect(),
        uvs1: (0..5).map(|i| [i as f32, 2.0]).collect(),
        uvs2: (0..5).map(|i| [i as f32, 3.0]).collect(),
        tints: (0..5).map(|i| [i, 0, 0, 255]).collect(),
        shading: (0..5).map(|i| [0, 0, 0, i]).collect(),
        colors: (0..5).map(|i| [i as f32; 4]).collect(),
        bone_indices: (0..5).map(|i| [i as u16, 0, 0, 0]).collect(),
        bone_weights: vec![[1.0, 0.0, 0.0, 0.0]; 5],
        indices: vec![0, 1, 2, 2, 3, 4],
        ..Default::default()
    };
    let sub = submesh(&mesh, &[4, 2, 3, 3, 2, 4]);
    assert_eq!(sub.indices, [0, 1, 2, 2, 1, 0]);
    assert_eq!(sub.positions, [[4.0, 0.0, 0.0], [2.0, 0.0, 0.0], [3.0, 0.0, 0.0]]);
    assert_eq!(sub.normals[2], [0.0, 3.0, 0.0]);
    assert_eq!(sub.uvs[0], [4.0, 1.0]);
    assert_eq!(sub.uvs1[1], [2.0, 2.0]);
    assert_eq!((sub.uvs2[1], sub.tints[1], sub.shading[1]), ([2.0, 3.0], [2, 0, 0, 255], [0, 0, 0, 2]));
    assert_eq!(sub.colors[2], [3.0; 4]);
    assert_eq!(sub.bone_indices[0], [4, 0, 0, 0]);
    assert_eq!(sub.bone_weights.len(), 3);
    assert_eq!((sub.shader, sub.bone_tags), (4, vec![7]));
}

#[test]
fn an_attribute_that_does_not_cover_every_vertex_is_left_out_of_a_submesh() {
    let mesh = Mesh {
        positions: vec![[0.0; 3]; 3],
        uvs: vec![[0.0; 2]; 2],
        colors: vec![[0.0; 4]; 3],
        indices: vec![0, 1, 2],
        ..Default::default()
    };
    let sub = submesh(&mesh, &[0, 1, 2]);
    assert!(sub.uvs.is_empty() && sub.normals.is_empty());
    assert_eq!((sub.positions.len(), sub.colors.len()), (3, 3));
}

fn used(d: &Drawable) -> Vec<u16> {
    d.meshes.iter().map(|m| m.shader).collect()
}

#[test]
fn replaced_shaders_go_and_the_meshes_follow_the_new_numbers() {
    let plain = shader(&[(param::DIFFUSE_TEX, "plain")]);
    let mut d = Drawable {
        shaders: vec![plain.clone(), vehicle_shader(), plain.clone(), vehicle_shader()],
        meshes: vec![Mesh { shader: 2, ..Default::default() }, Mesh { shader: 3, ..Default::default() }],
        ..Default::default()
    };
    drop_replaced(&mut d, &[false, true, false, true]);
    assert_eq!(d.shaders.len(), 3, "the unused palette shader 1 is gone");
    assert_eq!(used(&d), [1, 2]);
}

#[test]
fn when_nothing_is_replaced_nothing_changes() {
    let mut d = Drawable { shaders: vec![vehicle_shader()], meshes: vec![Mesh::default()], ..Default::default() };
    drop_replaced(&mut d, &[true]);
    assert_eq!((d.shaders.len(), used(&d)), (1, vec![0]));
}
