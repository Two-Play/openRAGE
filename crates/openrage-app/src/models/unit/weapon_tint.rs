use rage_core::hash::joaat;

use super::support::{dictionary, drawable, shader, texture, triangle};
use crate::assets::tint::bake_palettes;
use crate::models::LoadedModel;

/// A weapon whose grey picture picks its colours by alpha: the first pixel
/// the first palette column (red), the second the second one (blue).
fn weapon() -> LoadedModel {
    let s = shader(joaat("weapon_normal_spec_detail_palette"), &["w_base", "w_base_dpal"]);
    let d = drawable(vec![s], vec![triangle(0)]);
    let mut m = LoadedModel::from_drawables(vec![("w".into(), d)]);
    let base = texture("w_base", 2, 1, &[255, 255, 255, 0, 255, 255, 255, 200]);
    let palette = texture("w_base_dpal", 2, 1, &[255, 0, 0, 255, 0, 0, 255, 255]);
    m.external.push(("w.ytd".into(), dictionary(vec![base, palette])));
    m
}

fn base_rgba(m: &LoadedModel) -> Vec<u8> {
    m.texture(&m.drawables[0].1, "w_base").and_then(|t| t.to_rgba()).unwrap()
}

#[test]
fn the_palette_colours_the_weapon_and_it_is_opaque() {
    let mut m = weapon();
    bake_palettes(&mut m);
    // Its alpha is no transparency: drawn as such, most of the weapon vanished.
    assert_eq!(base_rgba(&m), [255, 0, 0, 255, 0, 0, 255, 255]);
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
