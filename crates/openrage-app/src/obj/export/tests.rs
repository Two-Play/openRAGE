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
    let skeleton = Skeleton { bones: vec![bone("chassis"), bone("bonnet")] };
    let read = obj::read(&text(Some(&skeleton))).unwrap();
    let part = |m: &obj::ObjMesh| m.part_names[usize::from(m.parts[0])].clone();
    assert_eq!(read.iter().map(part).collect::<Vec<_>>(), ["bonnet", "chassis"]);
}

#[test]
fn models_and_collisions_can_be_exported_and_nothing_else() {
    assert!(can_export("a/B.YDR") && can_export("x.wbd") && can_export("x.ybn") && can_export("x.ybd"));
    assert!(can_export("n12_w14_31.#BN"));
    assert!(!can_export("x.ytd") && !can_export("x.#dr") && !can_export("ydr"));
}

/// A collision dictionary of two boxes.
fn dictionary() -> Vec<u8> {
    use rage_resource::builder::{Builder, Segment};
    let mut b = Builder::new();
    let mut data = vec![0; 0x300];
    (data[0x28], data[0x38]) = (2, 2);
    for (i, at) in [0x100, 0x200].into_iter().enumerate() {
        data[0x80 + i * 4] = 7 + i as u8;
        data[at + 0x10] = 3;
        for (k, v) in [1.0f32, 2.0, 3.0, 0.04, -1.0, -2.0, -3.0].iter().enumerate() {
            data[at + 0x20 + k * 4..][..4].copy_from_slice(&v.to_le_bytes());
        }
    }
    let root = b.add(Segment::System, data);
    b.add_pages_info(root, 8);
    for (at, to) in [(0x20, 0x80), (0x30, 0x90), (0x90, 0x100), (0x98, 0x200)] {
        b.pointer(root, at, root, to);
    }
    b.build(rage_formats::ybd::VERSION).unwrap()
}

#[test]
fn a_collision_dictionary_is_shown_exported_and_its_materials_changed() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/tmp/openrage-ybd")
        .join(std::process::id().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("props.ybd"), dictionary()).unwrap();
    let model = models::load(&dir, None, "props.ybd").unwrap();
    let exported = export(&dir, None, "props.ybd", "props").unwrap();
    let xml = crate::metadata::load(&dir, None, "props.ybd").unwrap().text;
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(model.drawables.iter().map(|d| d.0.as_str()).collect::<Vec<_>>(), ["props#00000007", "props#00000008"]);
    assert_ne!(model.parts[0].transform, model.parts[1].transform, "side by side");
    assert_eq!((exported.triangles, exported.files.len()), (24, 2));
    let file = crate::metadata::with_xml(&dictionary(), &xml.replacen("type=\"0\"", "type=\"5\"", 1)).unwrap();
    let bounds = rage_formats::ybd::parse(&rage_resource::Resource::from_rsc7(&file).unwrap()).unwrap();
    assert_eq!(bounds.iter().map(|b| b.2.materials[0]).collect::<Vec<_>>(), [5, 0]);
}

#[test]
fn an_export_beside_others_overwrites_nothing() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/tmp/openrage-obj-export")
        .join(std::process::id().to_string());
    let _ = std::fs::remove_dir_all(&dir);
    let made = |obj: &str, png: &str| Exported {
        files: vec![("a.obj".to_owned(), obj.into()), ("wood.png".to_owned(), png.into())],
        ..Default::default()
    };
    let model = made("model", "wood");
    assert_eq!(model.save_beside(&dir).unwrap(), dir.join("a.obj"));
    // The same again changes nothing; a collision of the same name, or an edited picture, is kept.
    assert_eq!(model.save_beside(&dir).unwrap(), dir.join("a.obj"));
    assert_eq!(made("collision", "wood").save_beside(&dir).unwrap(), dir.join("a/a.obj"));
    std::fs::write(dir.join("wood.png"), "edited").unwrap();
    // Where the place is fixed, all of them stay as they are.
    let refused = made("new", "wood").save_new(&dir).unwrap_err().to_string();
    assert!(refused.ends_with(": a.obj, wood.png"), "{refused}");
    assert_eq!(made("collision", "wood").save_new(&dir.join("a")).unwrap(), dir.join("a/a.obj"));
    assert_eq!(model.save_beside(&dir).unwrap(), dir.join("a_2/a.obj"));
    assert_eq!(std::fs::read(dir.join("a.obj")).unwrap(), b"model");
    assert_eq!(std::fs::read(dir.join("wood.png")).unwrap(), b"edited");
    std::fs::remove_dir_all(&dir).unwrap();
}
