use super::*;

/// A square of two triangles and a triangle without texture coordinates.
fn model() -> Vec<Geometry> {
    let square = Geometry {
        drawable: 0,
        number: 0,
        shader: 3,
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.1], [0.0, 1.0, 0.0]],
        uvs: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.25, 1.0]],
        indices: vec![0, 1, 2, 0, 2, 3],
    };
    let triangle = Geometry { number: 1, uvs: Vec::new(), indices: vec![0, 1, 2], ..square.clone() };
    let triangle = Geometry { positions: square.positions[..3].to_vec(), ..triangle };
    vec![square, triangle]
}

fn error(obj: &str) -> String {
    format!("{:#}", read_obj(obj, &mut model()).unwrap_err())
}

#[test]
fn an_exported_model_reads_back() {
    let mut read = model();
    read_obj(&obj_of(&model()), &mut read).unwrap();
    assert_eq!(read, model());
}

#[test]
fn moved_vertices_and_other_texture_coordinates_are_taken() {
    let obj = obj_of(&model()).replacen("v 1 1 0.1", "v 1 1 2.5", 1).replacen("vt 0.25 0", "vt 0.75 0", 1);
    // As an editor may write it: longer names, the triangles in another order and turned.
    let obj = obj.replacen("geometry_0_0", "geometry_0_0_mesh.001", 1);
    let obj = obj.replacen("f 1/1 2/2 3/3\nf 1/1 3/3 4/4\n", "f 3/3/1 4/4/1 1/1/1\nf 2/2 3/3 1/1\n", 1);
    let mut read = model();
    read_obj(&obj, &mut read).unwrap();
    assert_eq!((read[0].positions[2], read[0].uvs[3]), ([1.0, 1.0, 2.5], [0.75, 1.0]));
    assert_eq!(read[1], model()[1]);
}

#[test]
fn other_triangles_and_vertices_are_refused() {
    let obj = obj_of(&model());
    assert!(error("v 0 0 0\n").contains("export the model"));
    assert!(error(&obj.replacen("v 1 1 0.1\n", "", 1)).contains("vertices"));
    assert!(error(&obj.replacen("f 1/1 2/2 3/3\n", "", 1)).contains("triangles are not"));
    assert!(error(&obj.replacen("f 1/1 2/2 3/3\n", "f 1/1 3/3 2/2\n", 1)).contains("triangles are not"));
    assert!(error(&obj.replacen("f 1/1 2/2 3/3\n", "f 1/2 2/2 3/3\n", 1)).contains("seam"));
    assert!(error(&obj.replacen("f 1/1 2/2 3/3\n", "f 1/1 2/2 3/3 4/4\n", 1)).contains("no triangle"));
    assert!(error(&obj.replacen("geometry_0_1", "geometry_0_7", 1)).contains("no such geometry"));
    assert!(error(&obj.replacen("v 1 1 0.1", "v 1 x 0.1", 1)).contains("line 6"));
}
