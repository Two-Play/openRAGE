use rage_core::hash::joaat;

use super::support::{dictionary, drawable, shader, texture, triangle};
use crate::assets::tint::{bake_palettes, tint_props};
use crate::models::LoadedModel;

/// A weapon whose grey picture picks its colours by alpha: the first pixel the first palette column
/// (red), the second the last one (blue), and the others none.
fn weapon() -> LoadedModel {
    let s = shader(joaat("weapon_normal_spec_detail_palette"), &["w_base", "w_base_dpal"]);
    let d = drawable(vec![s], vec![triangle(0)]);
    let mut m = LoadedModel::from_drawables(vec![("w".into(), d)]);
    let base = texture(
        "w_base",
        4,
        1,
        &[[90, 90, 90, 31], [255, 255, 255, 32], [255, 255, 255, 160], [90, 90, 90, 161]].concat(),
    );
    let palette = texture("w_base_dpal", 2, 1, &[255, 0, 0, 255, 0, 0, 255, 255]);
    m.external.push(("w.ytd".into(), dictionary(vec![base, palette])));
    m
}

fn base_rgba(m: &LoadedModel) -> Vec<u8> {
    m.texture(&m.drawables[0].1, "w_base").and_then(|t| t.to_rgba()).unwrap()
}

#[test]
fn the_palette_colours_the_weapon_opaque_where_its_alpha_picks_one() {
    let mut m = weapon();
    bake_palettes(&mut m);
    // Its alpha is no transparency: drawn as such, most of the weapon vanished.
    assert_eq!(base_rgba(&m), [[90, 90, 90, 31], [255, 0, 0, 255], [0, 0, 255, 255], [90, 90, 90, 161]].concat());
}

#[test]
fn baking_again_changes_nothing() {
    // The loader bakes, the asset explorer again after adding older dictionaries.
    let mut m = weapon();
    bake_palettes(&mut m);
    let once = base_rgba(&m);
    bake_palettes(&mut m);
    assert_eq!(base_rgba(&m), once);
}

/// A prop with a white picture and a palette of two rows: its triangles are in the first and the third slot.
fn prop(shader_name: &str) -> LoadedModel {
    let mut s = shader(joaat(shader_name), &["white", "prop_pal"]);
    s.samplers.push((rage_formats::drawable::param::TINT_PALETTE_SAMPLER, "PROP_PAL".into()));
    let mut third = triangle(0);
    third.colors = vec![[1.0, 1.0, 2.0 / 255.0, 1.0]; third.positions.len()];
    let mut first = triangle(0);
    first.colors = vec![[1.0, 1.0, 0.0, 1.0]; first.positions.len()];
    LoadedModel::from_drawables(vec![("prop".into(), drawable(vec![s], vec![first, third]))])
}

fn palette_of(first: [[u8; 4]; 3], second: [[u8; 4]; 3]) -> (String, rage_formats::ytd::TextureDictionary) {
    let rows = [first, second].concat().concat();
    ("prop.ytd".into(), dictionary(vec![texture("prop_pal", 3, 2, &rows)]))
}

fn palette() -> (String, rage_formats::ytd::TextureDictionary) {
    palette_of([[90, 0, 0, 255], [0; 4], [0, 90, 0, 255]], [[0, 0, 90, 255], [0; 4], [90, 90, 0, 255]])
}

fn prop_colours(m: &LoadedModel) -> Vec<Option<[u8; 3]>> {
    let d = &m.drawables[0].1;
    d.meshes.iter().map(|mesh| d.shaders[usize::from(mesh.shader)].tint.map(|t| t.colour)).collect()
}

#[test]
fn a_prop_takes_the_colours_its_vertices_name() {
    let mut m = prop("normal_spec_tnt");
    tint_props(&mut m);
    assert_eq!(prop_colours(&m), [None, None], "the palette is not there yet");
    m.external.push(palette());
    tint_props(&mut m);
    assert_eq!(prop_colours(&m), [Some([90, 0, 0]), Some([0, 90, 0])]);
    // Its own shader is still the first: a changed model goes back by these numbers.
    assert_eq!((m.drawables[0].1.shaders.len(), m.drawables[0].1.shaders[0].tint), (3, None));
    // So do the materials of the copies.
    let names = |m: &LoadedModel| -> Vec<String> {
        m.drawables[0].1.shaders.iter().enumerate().map(|(i, s)| s.material_name(i)).collect()
    };
    assert_eq!(names(&m), ["white#0"; 3]);
    assert!(m.liveries.has_choice() && m.choose_livery(1));
    assert_eq!(prop_colours(&m), [Some([0, 0, 90]), Some([90, 90, 0])]);
    // Called again, it changes nothing.
    tint_props(&mut m);
    assert_eq!((m.drawables[0].1.shaders.len(), m.liveries.current), (3, 1));
}

#[test]
fn enhanced_names_the_palette_of_a_prop_differently() {
    let mut m = prop("normal_spec_tnt");
    m.drawables[0].1.shaders[0].samplers[1].0 = rage_formats::drawable::param::TINT_PALETTE_TEX;
    m.external.push(palette());
    tint_props(&mut m);
    assert_eq!(prop_colours(&m), [Some([90, 0, 0]), Some([0, 90, 0])]);
}

#[test]
fn trees_and_plain_props_keep_their_picture() {
    for name in ["trees_tnt", "normal_spec"] {
        let mut m = prop(name);
        m.external.push(palette());
        tint_props(&mut m);
        assert_eq!(prop_colours(&m), [None, None], "{name}");
    }
}

#[test]
fn a_prop_whose_first_colours_are_black_starts_with_the_next() {
    let black = [[0, 0, 25, 255], [0; 4], [0, 0, 0, 255]];
    let mut m = prop("emissive_tnt");
    m.external.push(palette_of(black, [[90, 0, 0, 255]; 3]));
    tint_props(&mut m);
    assert_eq!((prop_colours(&m)[0], m.liveries.current), (Some([90, 0, 0]), 1));
    // Nothing but black: the first stays.
    let mut m = prop("emissive_tnt");
    m.external.push(palette_of(black, [[0, 0, 0, 255]; 3]));
    tint_props(&mut m);
    assert_eq!((prop_colours(&m)[0], m.liveries.current), (Some([0, 0, 25]), 0));
}
