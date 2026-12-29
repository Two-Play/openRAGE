use super::*;

fn line(preset: &str, values: Vec<Value>) -> ShaderLine {
    ShaderLine { preset: preset.into(), values }
}

fn texture(name: &str) -> Value {
    Value::Texture { name: Some(name.into()), inside: false }
}

fn files(shaders: &[&[&str]]) -> ReadDrawable {
    let words = |s: &&[&str]| s.iter().map(|w| (*w).to_owned()).collect();
    ReadDrawable { shaders: shaders.iter().map(words).collect(), ..Default::default() }
}

#[test]
fn changed_numbers_of_a_shader_go_to_their_addresses() {
    let numbers = Value::Numbers(vec![(16, 1.0), (20, 2.0), (24, 0.1)]);
    let lines = [line("gta_spec.sps", vec![texture("wood"), numbers])];
    let (mut values, mut notes) = (Vec::new(), Vec::new());
    let d = files(&[&["GTA_Spec.sps", "Wood", "1.00000000;5.00000000;0.10000000"]]);
    let materials = shaders(&lines, &d, &mut values, &mut notes).unwrap();
    assert_eq!(values, [(20, 5.0f32.to_le_bytes().to_vec())]);
    assert_eq!((materials[0].shader, materials[0].texture.is_none(), notes.len()), (0, true, 0));
    let d = files(&[&["gta_spec.sps", "wood", "1;x;0.1"]]);
    assert!(shaders(&lines, &d, &mut values, &mut notes).is_err());
}

#[test]
fn shaders_in_another_order_are_found_by_their_preset() {
    let lines = [line("a.sps", vec![texture("x")]), line("b.sps", vec![texture("y")])];
    let (mut values, mut notes) = (Vec::new(), Vec::new());
    let d = files(&[&["b.sps", "y"], &["a.sps", "other"]]);
    let materials = shaders(&lines, &d, &mut values, &mut notes).unwrap();
    assert_eq!(materials.iter().map(|m| m.shader).collect::<Vec<_>>(), [1, 0]);
    assert_eq!(notes, ["shader 1 (a.sps): texture other is not imported, the model's stays"]);
    let error = shaders(&lines, &files(&[&["c.sps", "y"]]), &mut values, &mut notes).unwrap_err();
    assert!(error.to_string().contains("shader 0 (c.sps) is not one of the model's shaders"), "{error}");
}

#[test]
fn numbers_the_text_rounded_are_kept_exactly() {
    let value = 0.123_456_79_f32;
    let near = f32::from_bits(value.to_bits() + 1);
    let geometry = |x: f32, y: f32| StoredGeometry {
        vertices: vec![StoredVertex { position: [x, y, 0.0], ..Default::default() }],
        ..Default::default()
    };
    let old = geometry(value, 0.0);
    assert_eq!(exact(&geometry(near, 0.0), Some(&old)), old);
    assert_eq!(exact(&geometry(near, 1.0), Some(&old)), geometry(near, 1.0), "a moved vertex stays as it is");
}

/// A skinned triangle with one vertex, held by bone 3 alone; bone `spare` has no weight.
fn skinned(x: f32, bone: u16, spare: u16) -> StoredGeometry {
    let vertex = StoredVertex {
        position: [x, 0.0, 0.0],
        weights: [1.0, 0.0, 0.0, 0.0],
        bones: [bone, spare, 0, 0],
        ..Default::default()
    };
    StoredGeometry { vertices: vec![vertex], indices: vec![0, 0, 0], ..Default::default() }
}

fn skinned_model(geometries: Vec<StoredGeometry>) -> StoredModel {
    StoredModel { skinned: true, geometries, ..Default::default() }
}

#[test]
fn skinned_models_the_writer_joins_are_the_same_level() {
    let (a, b) = (skinned(1.0, 3, 0), skinned(2.0, 3, 0));
    let own = [vec![skinned_model(vec![a.clone()]), skinned_model(vec![b.clone()])]];
    let joined = [skinned_model(vec![a.clone(), b.clone()])];
    assert!(same_levels(&[&joined], &own));
    assert!(!same_levels(&[&[skinned_model(vec![a])]], &own), "a mesh is missing");
    assert!(!same_levels(&[&[skinned_model(vec![b.clone(), b])]], &own), "another mesh");
}

#[test]
fn only_what_a_vertex_uses_makes_it_another_one() {
    let own = [vec![skinned_model(vec![skinned(1.0, 3, 7)])]];
    let same = |g: StoredGeometry| same_levels(&[&[skinned_model(vec![g])]], &own);
    assert!(same(skinned(1.0, 3, 0)), "a bone without a weight says nothing");
    assert!(!same(skinned(1.0, 4, 7)), "another bone");
    assert!(!same(skinned(1.5, 3, 7)), "moved");
    assert!(!same(StoredGeometry { shader: 1, ..skinned(1.0, 3, 7) }), "another shader");
}
