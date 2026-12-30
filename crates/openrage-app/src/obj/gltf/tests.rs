//! Made-up glTF files: what Blender writes, OpenRAGE's own export, and broken ones.

use rage_formats::drawable::{Bone, Drawable, Mesh, Shader, Skeleton};
use rage_formats::gltf::{Node, write_glb_scene_with_skins};
use serde_json::json;

use super::*;

fn none() -> HashMap<String, Mat4> {
    HashMap::new()
}

/// A `.glb` of a document and its binary chunk.
fn glb(doc: &Value, bin: &[u8]) -> Vec<u8> {
    let mut json = doc.to_string().into_bytes();
    json.resize(json.len().next_multiple_of(4), b' ');
    let mut out = b"glTF".to_vec();
    out.extend(2u32.to_le_bytes());
    out.extend(((28 + json.len() + bin.len()) as u32).to_le_bytes());
    out.extend((json.len() as u32).to_le_bytes());
    out.extend(0x4E4F_534Au32.to_le_bytes());
    out.extend(json);
    out.extend((bin.len() as u32).to_le_bytes());
    out.extend(0x004E_4942u32.to_le_bytes());
    out.extend(bin);
    out
}

/// The binary data of a file as it grows, with its views and accessors.
#[derive(Default)]
struct Data {
    bin: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl Data {
    fn add(&mut self, bytes: Vec<u8>, count: usize, component: u32, kind: &str, normalized: bool) -> usize {
        self.views.push(json!({"buffer": 0, "byteOffset": self.bin.len(), "byteLength": bytes.len()}));
        self.bin.extend(bytes);
        self.bin.resize(self.bin.len().next_multiple_of(4), 0);
        self.accessors.push(json!({
            "bufferView": self.views.len() - 1, "componentType": component, "count": count, "type": kind,
            "normalized": normalized
        }));
        self.accessors.len() - 1
    }

    fn floats<const N: usize>(&mut self, values: &[[f32; N]], kind: &str) -> usize {
        let bytes = values.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
        self.add(bytes, values.len(), 5126, kind, false)
    }

    fn doc(&self, mut more: Value) -> Vec<u8> {
        more["asset"] = json!({"version": "2.0"});
        more["buffers"] = json!([{"byteLength": self.bin.len()}]);
        more["bufferViews"] = json!(self.views);
        more["accessors"] = json!(self.accessors);
        glb(&more, &self.bin)
    }
}

const TRIANGLE: [[f32; 3]; 3] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];

/// A triangle under `nodes`, whose mesh is 0.
fn triangle(nodes: Value) -> Vec<u8> {
    let mut d = Data::default();
    let p = d.floats(&TRIANGLE, "VEC3");
    d.doc(json!({"nodes": nodes, "meshes": [{"primitives": [{"attributes": {"POSITION": p}}]}]}))
}

fn meshes(file: &[u8]) -> Result<Vec<ObjMesh>> {
    Ok(read(file, Path::new("."), true, &none())?.meshes)
}

#[test]
fn what_blender_writes_is_read() {
    let mut d = Data::default();
    let p = d.floats(&TRIANGLE, "VEC3");
    let n = d.floats(&[[0.0, 0.0, 1.0]; 3], "VEC3");
    let t = d.floats(&[[0.0, 1.0], [1.0, 1.0], [0.0, 0.25]], "VEC2");
    let colours: Vec<u8> = [[65535u16, 0, 0, 32768]; 3].iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
    let c = d.add(colours, 3, 5123, "VEC4", true);
    let i = d.add([0u16, 1, 2].iter().flat_map(|v| v.to_le_bytes()).collect(), 3, 5123, "SCALAR", false);
    let primitive = |m: usize| json!({"attributes": {"POSITION": p, "NORMAL": n, "TEXCOORD_0": t, "COLOR_0": c}, "indices": i, "material": m});
    let file = d.doc(json!({
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        // Blender's exporter turns the axes itself: the nodes are Y-up already.
        "nodes": [{"name": "body", "mesh": 0, "children": [1], "translation": [0.0, 2.0, 0.0]},
                  {"name": "door.001", "mesh": 1, "scale": [2.0, 2.0, 2.0]}],
        "meshes": [{"name": "Cube", "primitives": [primitive(0), primitive(1)]}, {"primitives": [primitive(0)]}],
        "materials": [{"name": "wood#0"}, {"name": "wood#1.001", "pbrMetallicRoughness": {"baseColorFactor": [1, 0, 0, 1]}}]
    }));
    let out = read(&file, Path::new("."), true, &none()).unwrap();
    let names: Vec<&str> = out.meshes.iter().map(|m| m.material.as_str()).collect();
    assert_eq!(names, ["wood#0", "wood#1.001"]);
    let wood = &out.meshes[0];
    assert_eq!(wood.part_names, ["body", "door.001"]);
    assert_eq!(wood.positions[..3], [[0.0, 0.0, 2.0], [1.0, 0.0, 2.0], [0.0, 0.0, 3.0]]);
    assert_eq!(wood.positions[3..], [[0.0, 0.0, 2.0], [2.0, 0.0, 2.0], [0.0, 0.0, 4.0]]);
    assert_eq!(wood.normals[4], [0.0, -1.0, 0.0]);
    assert_eq!(wood.uvs[2], [0.0, 0.25]);
    assert_eq!((wood.colors[0][0], wood.colors[0][1]), (1.0, 0.0));
    assert!((wood.colors[0][3] - 0.5).abs() < 0.001);
    assert_eq!(wood.indices, [0, 1, 2, 3, 4, 5]);
    assert!(out.pictures["wood#1.001"].colour_only && out.pictures.len() == 1);
}

#[test]
fn colours_behind_blenders_white_ones_are_found() {
    let mut d = Data::default();
    let p = d.floats(&TRIANGLE, "VEC3");
    let white = d.floats(&[[1.0; 4]; 3], "VEC4");
    let red = d.floats(&[[1.0, 0.0, 0.0, 1.0]; 3], "VEC4");
    let of = |mut attributes: Value| {
        attributes["POSITION"] = json!(p);
        let file = d.doc(json!({"nodes": [{"mesh": 0}], "meshes": [{"primitives": [{"attributes": attributes}]}]}));
        meshes(&file).unwrap()[0].colors.clone()
    };
    assert_eq!(of(json!({"COLOR_0": white, "COLOR_1": red}))[0], [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(of(json!({"COLOR_0": red, "COLOR_1": white}))[0], [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(of(json!({"COLOR_0": white})), [[1.0; 4]; 3]);
    assert_eq!(of(json!({"COLOR_0": red, "_RAGE_COLOR": white})), [[1.0; 4]; 3], "the game's own first");
}

#[test]
fn a_mirrored_part_keeps_its_outside() {
    let flat = |m: &ObjMesh| {
        let t = [0, 1, 2].map(|k| m.positions[m.indices[k] as usize]);
        let e = |i: usize| -> [f32; 3] { std::array::from_fn(|k| t[i][k] - t[0][k]) };
        let (x, y) = (e(1), e(2));
        [x[1] * y[2] - x[2] * y[1], x[2] * y[0] - x[0] * y[2], x[0] * y[1] - x[1] * y[0]]
    };
    let m = &meshes(&triangle(json!([{"mesh": 0, "scale": [-1.0, 1.0, 1.0]}]))).unwrap()[0];
    // The side the triangle shows, and the normals worked out for it, still point the same way.
    assert!(flat(m)[1] < 0.0 && m.normals[0][1] < -0.99, "{:?} {:?}", flat(m), m.normals);
}

#[test]
fn a_skinned_mesh_stands_where_its_joints_put_it() {
    let mut d = Data::default();
    let p = d.floats(&TRIANGLE, "VEC3");
    let j = d.add([[0u8, 1, 0, 0], [1, 0, 0, 0], [1, 0, 0, 0]].concat(), 3, 5121, "VEC4", false);
    let w = d.add([[128u8, 127, 0, 0], [255, 0, 0, 0], [255, 0, 0, 0]].concat(), 3, 5121, "VEC4", true);
    let mut up = math::IDENTITY;
    up[13] = -1.0;
    let bind = d.floats(&[math::IDENTITY, up], "MAT4");
    let file = d.doc(json!({
        "nodes": [{"name": "Armature", "children": [1, 3]}, {"name": "root", "children": [2]},
                  {"name": "arm", "translation": [0.0, 1.0, 0.0]},
                  // A skinned mesh's own node does not count.
                  {"name": "body", "mesh": 0, "skin": 0, "translation": [9.0, 9.0, 9.0]}],
        "skins": [{"joints": [1, 2], "inverseBindMatrices": bind}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": p, "JOINTS_0": j, "WEIGHTS_0": w}}]}]
    }));
    let m = &meshes(&file).unwrap()[0];
    assert_eq!(m.positions, [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
    assert_eq!(m.skin.joints, ["root", "arm"]);
    assert_eq!(m.skin.vertices[1].bones[0], 1);
    assert!((m.skin.vertices[0].weights[0] - 0.5).abs() < 0.01);
}

/// Two meshes on two shaders with the same picture, one bound to bones.
fn own_model() -> Drawable {
    let bone = |name: &str, parent, z| Bone {
        name: name.to_owned(),
        parent,
        translation: [0.0, 0.0, z],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0; 3],
        ..Default::default()
    };
    let mesh = |shader, bones: bool| Mesh {
        positions: vec![[0.1, 0.2, 0.3], [1.7, 0.0, 0.0], [0.0, 1.3, 0.9]],
        normals: vec![[0.0, 0.0, 1.0]; 3],
        uvs: vec![[0.25, 0.75], [1.5, -0.5], [0.0, 1.0]],
        colors: vec![[1.0, 0.5, 0.25, 0.125]; 3],
        indices: vec![0, 1, 2],
        shader,
        bone_indices: if bones { vec![[1, 0, 0, 0]; 3] } else { Vec::new() },
        bone_weights: if bones { vec![[0.75, 0.25, 0.0, 0.0]; 3] } else { Vec::new() },
        ..Default::default()
    };
    let shader = Shader {
        textures: vec!["wood".to_owned()],
        samplers: vec![(rage_formats::drawable::param::DIFFUSE_TEX, "wood".to_owned())],
        ..Default::default()
    };
    Drawable {
        meshes: vec![mesh(1, true), mesh(0, false)],
        shaders: vec![shader.clone(), shader],
        skeleton: Some(Skeleton { bones: vec![bone("root", -1, 0.0), bone("arm", 0, 1.1)] }),
        ..Default::default()
    }
}

#[test]
fn the_own_export_comes_back_bit_for_bit() {
    let d = own_model();
    // Moved aside, as the viewer shows the drawables of a dictionary.
    let mut aside = math::IDENTITY;
    aside[12] = 3.3;
    let node = Node { name: "hat".to_owned(), mesh: 0, transform: aside };
    let file = write_glb_scene_with_skins("x", &[("hat", &d)], &[node], &|_, _| None, &|_, _| Some([1.0; 4]), &|_| {
        d.skeleton.as_ref()
    });
    let placed = HashMap::from([("hat".to_owned(), aside)]);
    let out = read(&file, Path::new("."), true, &placed).unwrap().meshes;
    assert_eq!(out.len(), 2);
    for m in &d.meshes {
        let read = out.iter().find(|r| r.material == format!("wood#{}", m.shader)).unwrap();
        assert_eq!((&read.positions, &read.normals, &read.uvs), (&m.positions, &m.normals, &m.uvs));
        assert_eq!((&read.colors, &read.indices, &read.part_names[0][..]), (&m.colors, &m.indices, "hat"));
    }
    let bound = out.iter().find(|r| !r.skin.vertices.is_empty()).unwrap();
    assert_eq!(bound.skin.joints, ["root", "arm"]);
    assert_eq!(bound.skin.vertices[0].weights, [0.75, 0.25, 0.0, 0.0]);
    // Without knowing of the move the part is where the file has it.
    let moved = read(&file, Path::new("."), true, &none()).unwrap().meshes;
    assert!((moved[0].positions[0][0] - 3.4).abs() < 1e-5);
}

#[test]
fn a_moved_picture_moves_the_coordinates() {
    let read = |info: Value| {
        let mut d = Data::default();
        let p = d.floats(&TRIANGLE, "VEC3");
        let first = d.floats(&[[0.0f32, 0.0], [1.0, 0.0], [0.0, 1.0]], "VEC2");
        let second = d.floats(&[[0.5f32, 0.5]; 3], "VEC2");
        let of = json!({"POSITION": p, "TEXCOORD_0": first, "TEXCOORD_1": second});
        let file = d.doc(json!({
            "nodes": [{"mesh": 0}],
            "meshes": [{"primitives": [{"attributes": of, "material": 0}]}],
            "materials": [{"pbrMetallicRoughness": {"baseColorTexture": info}}]
        }));
        // Without the pictures: the file has none.
        super::read(&file, Path::new("."), false, &none()).unwrap().meshes.remove(0).uvs
    };
    let moved = |change: Value| json!({"index": 0, "extensions": {"KHR_texture_transform": change}});
    assert_eq!(read(json!({"index": 0})), [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]);
    assert_eq!(read(json!({"index": 0, "texCoord": 1})), [[0.5; 2]; 3]);
    assert_eq!(read(moved(json!({"texCoord": 1, "offset": [0.25, 0.0]}))), [[0.75, 0.5]; 3]);
    assert_eq!(read(json!({"index": 0, "texCoord": 7})), [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]);
    // The specification's example: the lower left quarter of the picture, turned.
    let quarter = read(moved(json!({"offset": [0, 1], "rotation": std::f32::consts::FRAC_PI_2, "scale": [0.5, 0.5]})));
    for (uv, want) in quarter.iter().zip([[0.0, 1.0], [0.0, 0.5], [0.5, 1.0]]) {
        assert!((uv[0] - want[0]).abs() < 1e-6 && (uv[1] - want[1]).abs() < 1e-6, "{uv:?} {want:?}");
    }
}

#[test]
fn a_skin_without_joints_binds_nothing() {
    let mut d = Data::default();
    let p = d.floats(&TRIANGLE, "VEC3");
    let (j, w) = (d.add(vec![0; 12], 3, 5121, "VEC4", false), d.floats(&[[0.0f32; 4]; 3], "VEC4"));
    let of = json!({"POSITION": p, "JOINTS_0": j, "WEIGHTS_0": w});
    let file = d.doc(json!({
        "nodes": [{"mesh": 0, "skin": 0}], "skins": [{"joints": []}],
        "meshes": [{"primitives": [{"attributes": of}]}]
    }));
    // An error would do as well; it must not crash.
    if let Ok(read) = meshes(&file) {
        assert_eq!(read[0].positions.len(), 3);
    }
}

#[test]
fn colours_without_alpha_are_told_apart() {
    let read = |colours: &dyn Fn(&mut Data) -> usize| {
        let mut d = Data::default();
        let p = d.floats(&TRIANGLE, "VEC3");
        let c = colours(&mut d);
        let of = json!({"POSITION": p, "COLOR_0": c});
        let file = d.doc(json!({"nodes": [{"mesh": 0}], "meshes": [{"primitives": [{"attributes": of}]}]}));
        meshes(&file).unwrap().remove(0).no_alpha
    };
    assert!(read(&|d| d.floats(&[[0.5f32; 3]; 3], "VEC3")));
    assert!(!read(&|d| d.floats(&[[0.5f32; 4]; 3], "VEC4")));
}

#[test]
fn strips_and_fans_become_triangles() {
    assert_eq!(triangles(vec![0, 1, 2, 3], 5), [0, 1, 2, 2, 1, 3]);
    assert_eq!(triangles(vec![0, 1, 2, 3], 6), [0, 1, 2, 0, 2, 3]);
    assert_eq!(triangles(vec![0, 1, 2, 3], 4), [0, 1, 2]);
}

#[test]
fn broken_files_are_errors() {
    let good = triangle(json!([{"mesh": 0}]));
    assert!(meshes(&good).is_ok());
    for cut in 0..good.len() {
        assert!(meshes(&good[..cut]).is_err(), "cut at {cut}");
    }
    let base = || {
        json!({
            "asset": {"version": "2.0"},
            "buffers": [{"byteLength": 36}],
            "bufferViews": [{"buffer": 0, "byteLength": 36}],
            "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
            "nodes": [{"mesh": 0}]
        })
    };
    let bin = TRIANGLE.iter().flatten().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
    assert!(meshes(&glb(&base(), &bin)).is_ok());
    let huge = json!(u64::MAX);
    let changes: Vec<(&str, Value)> = vec![
        ("/accessors/0/count", json!(4)),
        ("/accessors/0/count", huge.clone()),
        ("/accessors/0/count", json!(-1)),
        ("/accessors/0/byteOffset", huge.clone()),
        ("/accessors/0/bufferView", json!(7)),
        ("/accessors/0/componentType", json!(1)),
        ("/accessors/0/type", json!("VEC2")),
        ("/accessors/0/sparse", json!({"count": 1})),
        ("/bufferViews/0/byteLength", huge.clone()),
        ("/bufferViews/0/byteOffset", json!(1)),
        ("/bufferViews/0/byteStride", json!(4)),
        ("/bufferViews/0/byteStride", huge),
        ("/bufferViews/0/buffer", json!(3)),
        ("/buffers/0/byteLength", json!(37)),
        ("/buffers/0/uri", json!("../secret.bin")),
        ("/buffers/0/uri", json!("data:;base64,!!!!")),
        ("/meshes/0/primitives/0/material", json!(0)),
        ("/meshes/0/primitives/0/indices", json!(0)),
        ("/meshes/0/primitives/0/mode", json!(9)),
        ("/nodes/0/mesh", json!(1)),
        ("/nodes/0/skin", json!(0)),
        ("/nodes/0/children", json!([0])),
        ("/nodes/0/children", json!([5])),
        ("/nodes/0/matrix", json!([1, 2])),
        ("/asset/version", json!("1.0")),
        ("/extensionsRequired", json!(["KHR_draco_mesh_compression"])),
    ];
    for (at, value) in changes {
        let mut doc = base();
        let (parent, key) = at.rsplit_once('/').unwrap();
        doc.pointer_mut(parent).unwrap()[key] = value.clone();
        assert!(meshes(&glb(&doc, &bin)).is_err(), "{at} = {value}");
    }
    let mut nan = bin.clone();
    nan[..4].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(meshes(&glb(&base(), &nan)).is_err());
}

#[test]
fn a_small_file_cannot_grow_without_end() {
    let nodes: Vec<Value> = (0..MAX_VERTICES / 1000 + 1).map(|_| json!({"mesh": 0})).collect();
    let mut d = Data::default();
    let p = d.floats(&vec![[1.0f32; 3]; 1000], "VEC3");
    let file = d.doc(json!({"nodes": nodes, "meshes": [{"primitives": [{"attributes": {"POSITION": p}}]}]}));
    assert!(meshes(&file).unwrap_err().to_string().contains("vertices"));
    // Counts whose sum does not fit.
    let most = json!({
        "asset": {"version": "2.0"}, "nodes": [{"mesh": 0}],
        "accessors": [{"componentType": 5126, "count": 1, "type": "VEC3"},
            {"componentType": 5126, "count": u64::MAX, "type": "VEC3"}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}, {"attributes": {"POSITION": 1}}]}]
    });
    assert!(meshes(&glb(&most, &[])).is_err());
    // Values that are not in the file at all.
    let empty = json!({
        "asset": {"version": "2.0"}, "nodes": [{"mesh": 0}],
        "accessors": [{"componentType": 5126, "count": 1u64 << 40, "type": "VEC3"}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}]
    });
    assert!(meshes(&glb(&empty, &[])).is_err());
}

#[test]
fn only_files_next_to_the_model_are_read() {
    use access::{base64, beside};
    for bad in ["../a.png", "/etc/passwd", "a/../../b", "http://x/y", "c:x", "..%2Fa", "a\\b", "", "%zz", "file:///a"] {
        assert!(beside(bad).is_err(), "{bad}");
    }
    assert_eq!(beside("my%20textures/a.png").unwrap(), Path::new("my textures/a.png"));
    assert_eq!(base64("aGFsbG8=").unwrap(), b"hallo");
    assert_eq!(base64("aGFsbA==").unwrap(), b"hall");
    assert!(base64("a b").is_none());
}
