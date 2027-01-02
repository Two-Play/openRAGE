use super::*;

fn mesh(material: &str, parts: &[&str], parts_of: Vec<u16>) -> ObjMesh {
    let count = parts_of.len() as u32;
    ObjMesh {
        material: material.into(),
        positions: (0..count).map(|i| [i as f32, 0.0, 0.0]).collect(),
        indices: (0..count).collect(),
        part_names: parts.iter().map(|p| (*p).to_owned()).collect(),
        parts: parts_of,
        ..Default::default()
    }
}

#[test]
fn objects_say_which_bound_their_triangles_go_into() {
    let meshes = [
        mesh("Material_1a2b#6699", &["bound_0", "bound_2.001"], vec![0, 0, 0, 1, 1, 1]),
        mesh("red", &["bound_2_shapes", "bound_0"], vec![0, 0, 0, 1, 1, 1]),
    ];
    let found = triangles(&meshes, &[0, 2]).unwrap();
    let materials = |i| found[&i].iter().map(|t| t.material).collect::<Vec<_>>();
    assert_eq!((materials(0), materials(2)), (vec![Some(0x1A2B), None], vec![Some(0x1A2B)]));
    assert_eq!(found[&2][0].corners[0], [3.0, 0.0, 0.0]);
}

#[test]
fn another_name_is_only_clear_with_a_single_bound() {
    assert_eq!(bound_of("Cube", &[3]).unwrap(), Some(3));
    assert_eq!(bound_of("bound_1_shapes.002", &[3]).unwrap(), None);
    assert!(bound_of("bound_1", &[3]).is_err(), "named after a bound that is not there");
    let error = bound_of("Cube", &[0, 2]).unwrap_err().to_string();
    assert!(error.contains("bound_0, bound_2"), "{error}");
    let many: Vec<usize> = (0..20).collect();
    assert!(bound_of("Cube", &many).unwrap_err().to_string().contains("bound_7, …"));
}

#[test]
fn only_collisions_of_this_game_are_read() {
    assert!(is_collision("a.rpf/X.#BN") && !is_collision("a.ybn"));
    let path = std::env::temp_dir().join(format!("openrage-no-collision-{}.obj", std::process::id()));
    std::fs::write(&path, "o bound_0\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();
    let result = with_model(b"nothing", &path);
    std::fs::remove_file(&path).unwrap();
    assert!(result.is_err());
}
