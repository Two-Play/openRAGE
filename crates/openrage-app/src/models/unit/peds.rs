use rage_formats::drawable::Drawable;

use super::support::{dictionary, drawable, shader, texture, triangle};
use crate::models::LoadedModel;
use crate::models::parts::dictionary_parts;

/// A component of `triangles` triangles whose lowest corner is `up` metres above the ground.
fn component(name: &str, triangles: usize, up: f32) -> (String, Drawable) {
    let mut mesh = triangle(0);
    mesh.positions.iter_mut().for_each(|p| p[2] += up);
    mesh.indices = [0, 1, 2].repeat(triangles);
    (name.to_owned(), drawable(vec![shader(1, &[&format!("{name}_diff")])], vec![mesh]))
}

fn shown(drawables: &[(String, Drawable)]) -> Vec<String> {
    dictionary_parts(drawables).into_iter().filter(|p| p.visible).map(|p| p.name).collect()
}

#[test]
fn a_component_far_above_the_ped_is_not_worn() {
    let ped =
        |hair| [component("head_000_r", 9, 0.6), component("uppr_000_u", 9, 0.0), component("hair_000_u", 9, hair)];
    assert_eq!(shown(&ped(0.8)), ["head_000_r", "uppr_000_u", "hair_000_u"]);
    assert_eq!(shown(&ped(2.4)), ["head_000_r", "uppr_000_u"]);
    let with_shoes =
        [component("feet_000_u", 9, 0.0), component("head_000_r", 9, 2.0), component("uppr_000_u", 9, 1.8)];
    assert_eq!(shown(&with_shoes), ["feet_000_u", "head_000_r", "uppr_000_u"], "shoes stay on, whatever is between");
}

#[test]
fn a_ped_without_a_first_head_shows_the_next() {
    let ped =
        |first| [component("head_000_r", first, 0.0), component("head_001_r", 9, 0.0), component("lowr_000_u", 9, 0.0)];
    assert_eq!(shown(&ped(9)), ["head_000_r", "lowr_000_u"]);
    assert_eq!(shown(&ped(2)), ["head_001_r", "lowr_000_u"]);
}

/// A streamed ped: components with a texture dictionary each, whose pixel is `red`.
fn streamed(names: &[&str], red: u8) -> LoadedModel {
    let mut model = LoadedModel::from_drawables(names.iter().map(|n| component(n, 9, 0.0)).collect());
    for name in names {
        let picture = texture(&format!("{name}_diff"), 1, 1, &[red, 0, 0, 255]);
        model.add_textures(format!("{name}.ytd"), dictionary(vec![picture]));
    }
    model
}

fn names(model: &LoadedModel) -> Vec<&str> {
    let mut names: Vec<&str> = model.drawables.iter().map(|(n, _)| n.as_str()).collect();
    names.sort_unstable();
    names
}

#[test]
fn a_patched_ped_takes_what_the_patch_lacks_from_before() {
    let mut ped = streamed(&["teef_000_u", "uppr_002_r"], 200);
    ped.add_older_components(streamed(&["head_000_r", "teef_000_u", "uppr_000_r"], 100));
    assert_eq!(names(&ped), ["head_000_r", "teef_000_u", "uppr_000_r"], "the first variant, wherever it is");
    assert_eq!(ped.parts.len(), 3);
    assert!(ped.parts.iter().all(|p| ped.drawables[p.drawable].0 == p.name && p.visible));
    let red = |name: &str| {
        let (_, d) = ped.drawables.iter().find(|(n, _)| n == name).unwrap();
        ped.texture(d, &format!("{name}_diff")).and_then(|t| t.to_rgba()).unwrap()[0]
    };
    assert_eq!(["teef_000_u", "head_000_r"].map(red), [200, 100], "the patch's own comes first");
}

#[test]
fn only_a_ped_from_a_folder_of_components_is_one() {
    assert!(streamed(&["head_000_r", "uppr_000_u"], 1).is_streamed_ped());
    assert!(!streamed(&["ig_someone"], 1).is_streamed_ped());
    assert!(!LoadedModel::from_drawables(Vec::new()).is_streamed_ped());
}
