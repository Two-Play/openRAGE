use rage_formats::drawable::{Drawable, Mesh};

use super::support::{bone, drawable, shader, skeleton, triangle};
use crate::models::{LoadedModel, extras, to_glb};
use crate::render;

/// A triangle at height `z` on one bone, whose weight is not in the first place.
fn on_bone(bone: u16, z: f32, shader: u16) -> Mesh {
    let mut mesh = triangle(shader);
    mesh.positions.iter_mut().for_each(|p| p[2] = z);
    mesh.bone_indices = vec![[0, bone, 0, 0]; 3];
    mesh.bone_weights = vec![[0.0, 1.0, 0.0, 0.0]; 3];
    mesh
}

/// Both meshes as one.
fn joined(mut a: Mesh, b: Mesh) -> Mesh {
    let first = a.positions.len() as u32;
    a.positions.extend(b.positions);
    a.normals.extend(b.normals);
    a.uvs.extend(b.uvs);
    a.bone_indices.extend(b.bone_indices);
    a.bone_weights.extend(b.bone_weights);
    a.indices.extend(b.indices.iter().map(|i| i + first));
    a
}

/// A truck: the body and a plain panel in one mesh, and two panels with a company's sign.
fn truck(kind: &str, flags: &str) -> LoadedModel {
    let names = ["chassis", "extra_1", "extra_2", "extra_3"];
    let bones = names.iter().enumerate().map(|(i, n)| bone(n, i as u16, if i == 0 { -1 } else { 0 }, [0.0; 3]));
    let meshes = vec![joined(on_bone(0, 0.0, 0), on_bone(1, 1.0, 0)), on_bone(2, 2.0, 1), on_bone(3, 3.0, 1)];
    let shaders = vec![shader(1, &["paint"]), shader(2, &["truck_signs"])];
    let body = Drawable { skeleton: Some(skeleton(bones.collect())), ..drawable(shaders, meshes) };
    let mut model = LoadedModel::from_drawables(vec![("truck".into(), body)]);
    model.extras = extras::add_parts(&model.drawables, &mut model.parts, kind, flags);
    model
}

fn shown(model: &LoadedModel) -> Vec<&str> {
    model.parts.iter().filter(|p| p.visible).map(|p| p.name.as_str()).collect()
}

#[test]
fn a_truck_shows_one_of_its_panels_and_lists_them_all() {
    let model = truck("car", "big+ext_requi");
    // One with a company's sign, though the plain one comes first.
    assert_eq!(shown(&model), ["truck", "extra_2"]);
    assert_eq!(
        model.parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
        ["truck", "extra_1", "extra_2", "extra_3"]
    );
    assert_eq!(model.triangle_count(&model.default_visibility()), 2);
    assert_eq!(model.triangle_count(&[true; 4]), 4);
}

#[test]
fn an_extra_is_drawn_when_it_is_switched_on() {
    let model = truck("car", "ext_requi");
    let top = |visible: [bool; 4]| render::bounds(&model, &visible).unwrap().1[2];
    assert_eq!([top([false, true, false, false]), top([false, false, false, true])], [1.0, 3.0]);
    let mut look = model.default_look();
    look.parts = vec![true, false, false, true];
    let drawn = render::posed_meshes(&model, &look, None);
    let heights: Vec<f32> = drawn.iter().flat_map(|m| m.indices.iter().map(|&i| m.positions[i as usize][2])).collect();
    assert_eq!(heights, [0.0, 0.0, 0.0, 3.0, 3.0, 3.0]);
}

#[test]
fn exports_keep_every_extra_in_the_body() {
    let model = truck("car", "ext_requi");
    let glb = to_glb(&model, "truck", &model.default_look()).unwrap();
    let plain = LoadedModel::from_drawables(model.drawables.clone());
    assert_eq!(glb.len(), to_glb(&plain, "truck", &plain.default_look()).unwrap().len());
    assert_eq!(model.shown_whole(&[true; 4]).count(), 1);
    assert_eq!(model.drawables[0].1.triangle_count(), 4);
}

#[test]
fn the_flags_and_the_type_decide_how_many_are_shown() {
    assert_eq!(shown(&truck("heli", "ext_requi")), ["truck", "extra_1", "extra_2", "extra_3"]);
    assert_eq!(shown(&truck("car", "ext_all")), ["truck", "extra_1", "extra_2", "extra_3"]);
    assert_eq!(shown(&truck("car", "ext_rare")), ["truck"]);
}
