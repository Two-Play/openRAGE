use std::collections::HashMap;

use rage_formats::drawable::{Bone, Shader};
use rage_formats::ydr_write::Place;

use super::*;
use crate::obj::{self, Fitter, Target};

fn mesh(shader: u16, bone: Option<u16>) -> Mesh {
    Mesh {
        positions: vec![[0.1, -0.2, 0.3], [1.0 / 3.0, 0.0, 7e-5], [0.0, 1234.567, 0.9]],
        normals: vec![[0.0, 0.6, 0.8], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
        uvs: vec![[0.25, 0.75], [1.5, -0.5], [0.0, 1.0]],
        colors: vec![[1.0, 0.5, 0.25, 0.125]; 3],
        indices: vec![0, 1, 2],
        shader,
        bone_indices: bone.map(|b| vec![[b; 4]; 3]).unwrap_or_default(),
        bone_weights: bone.map(|_| vec![[0.0, 0.0, 1.0, 0.0]; 3]).unwrap_or_default(),
        ..Default::default()
    }
}

/// Two shaders with the same picture, used in the other order.
fn drawable() -> Drawable {
    let shader = Shader {
        textures: vec!["wood".to_owned()],
        samplers: vec![(rage_formats::drawable::param::DIFFUSE_TEX, "wood".to_owned())],
        ..Default::default()
    };
    Drawable {
        meshes: vec![mesh(1, Some(1)), mesh(0, Some(0))],
        shaders: vec![shader.clone(), shader],
        ..Default::default()
    }
}

fn text(by_bone: Option<&Skeleton>) -> String {
    let d = drawable();
    let mut text = ObjText::new("x");
    text.object(&Object { name: "body".to_owned(), drawable: &d, transform: math::IDENTITY, by_bone });
    assert_eq!((text.positions, text.triangles), (6, 2));
    text.text
}

#[test]
fn an_export_is_read_back_as_it_was() {
    let read = obj::read(&text(None)).unwrap();
    let d = drawable();
    assert_eq!(read.iter().map(|m| m.material.as_str()).collect::<Vec<_>>(), ["wood#1", "wood#0"]);
    for (m, own) in read.iter().zip(&d.meshes) {
        assert_eq!((&m.positions, &m.normals, &m.indices), (&own.positions, &own.normals, &own.indices));
        assert_eq!((&m.colors, m.part_names.last().map(String::as_str)), (&own.colors, Some("body")));
        assert!(m.uvs.iter().zip(&own.uvs).all(|(a, b)| (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6));
    }
}

#[test]
fn its_materials_find_their_shaders_whatever_the_order() {
    let d = drawable();
    let none = HashMap::new();
    let target = Target::new(Place::Main, Vec::new(), vec![0, 1]).with_shaders(&d.shaders);
    let mut fit = Fitter::with_targets(vec![target], Some(0), None, &none).unwrap();
    let fitted = fit.level(obj::read(&text(None)).unwrap()).swap_remove(0);
    assert_eq!(fitted.len(), 2);
    assert_eq!(fit.materials().iter().map(|(_, m)| m.shader).collect::<Vec<_>>(), [1, 0]);
}

#[test]
fn the_parts_of_a_vehicle_are_named_after_their_bones() {
    let bone = |name: &str| Bone { name: name.to_owned(), parent: -1, ..Default::default() };
    let skeleton = Skeleton { bones: vec![bone("chassis"), bone("bonnet")], ..Default::default() };
    let read = obj::read(&text(Some(&skeleton))).unwrap();
    let part = |m: &obj::ObjMesh| m.part_names[usize::from(m.parts[0])].clone();
    assert_eq!(read.iter().map(part).collect::<Vec<_>>(), ["bonnet", "chassis"]);
}

#[test]
fn models_and_collisions_can_be_exported_and_nothing_else() {
    assert!(can_export("a/B.YDR") && can_export("x.wbd") && can_export("x.ybn"));
    assert!(!can_export("x.ytd") && !can_export("x.#dr") && !can_export("ydr"));
}
