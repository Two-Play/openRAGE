use rage_formats::drawable::Shader;

use super::*;

const RED: [u8; 3] = [200, 0, 0];
const BLUE: [u8; 3] = [0, 0, 200];
const NONE: [u8; 3] = [0xFF, 0xBB, 0xFF];

/// Two shaders, the first with a palette of two rows and three slots, and a triangle in each of `slots`.
fn drawable(slots: &[u8]) -> Drawable {
    let tinted = Shader { samplers: vec![(param::TINT_PALETTE_TEX, "pal".into())], ..Shader::default() };
    let corners = slots.len() * 3;
    let mesh = Mesh {
        positions: (0..corners).map(|i| [i as f32, 0.0, 0.0]).collect(),
        shading: slots.iter().flat_map(|s| [[0, 0, *s, 0]; 3]).collect(),
        indices: (0..corners as u32).collect(),
        ..Mesh::default()
    };
    let other = Mesh { shader: 1, ..mesh.clone() };
    let palette = TintPalette { name: "pal".into(), slots: 3, colours: vec![RED, BLUE, NONE, BLUE, BLUE, NONE] };
    Drawable {
        meshes: vec![mesh, other],
        shaders: vec![tinted, Shader { name_hash: 7, ..Shader::default() }],
        palettes: vec![palette],
        ..Drawable::default()
    }
}

/// Of each mesh its first corner, how many it has, and its colour.
fn looks(d: &Drawable) -> Vec<(f32, usize, Option<[u8; 3]>)> {
    let colour = |m: &Mesh| d.shaders[usize::from(m.shader)].tint.map(|t| t.colour);
    d.meshes.iter().map(|m| (m.positions[0][0], m.positions.len(), colour(m))).collect()
}

#[test]
fn a_mesh_is_split_by_the_slots_of_its_vertices() {
    let d = split(drawable(&[1, 0, 1]));
    assert_eq!(looks(&d), [(3.0, 3, Some(RED)), (0.0, 6, Some(BLUE)), (0.0, 9, None)]);
    // The shader both came from is gone, the other one is still found.
    assert_eq!(d.shaders.len(), 3);
    assert_eq!(d.shaders[usize::from(d.meshes[2].shader)].name_hash, 7);
}

#[test]
fn another_row_changes_the_colours() {
    let mut d = split(drawable(&[0, 1]));
    show(&mut d, 1);
    assert_eq!(looks(&d)[..2], [(0.0, 3, Some(BLUE)), (3.0, 3, Some(BLUE))]);
    // There is no such row: the last.
    show(&mut d, 0);
    show(&mut d, 9);
    assert_eq!(looks(&d)[0].2, Some(BLUE));
}

#[test]
fn a_slot_without_a_colour_leaves_the_picture() {
    let d = split(drawable(&[2, 9]));
    assert_eq!(looks(&d)[..2], [(0.0, 3, Some(WHITE)), (3.0, 3, Some(WHITE))]);
}

#[test]
fn models_without_palettes_or_slots_stay_as_they_are() {
    let mut plain = drawable(&[0]);
    plain.palettes.clear();
    assert_eq!(looks(&split(plain)), [(0.0, 3, None), (0.0, 3, None)]);
    let mut silent = drawable(&[0]);
    silent.meshes[0].shading.clear();
    let silent = split(silent);
    assert_eq!((looks(&silent)[0].2, silent.shaders.len()), (None, 2));
}

#[test]
fn rows_that_look_the_same_are_offered_once() {
    let of = |slots: &[u8]| rows(&[(String::new(), split(drawable(slots)))]);
    assert_eq!(of(&[0, 1]), [0, 1]);
    assert_eq!(of(&[1]), [0]);
    assert!(of(&[2]).is_empty(), "no colour in any row");
}

#[test]
fn a_model_has_a_key_for_each_row() {
    assert_eq!((key(7, 0), of(7)), (7, (7, 0)));
    let third = key(7, 3);
    assert!(third != 7 && third != key(7, 2) && third == key(7, 3));
    assert_eq!(of(third), (7, 3));
}
