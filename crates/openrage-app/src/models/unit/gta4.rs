use rage_core::hash::joaat;

use super::support::{dictionary, drawable, shader, texture, triangle};
use crate::models::gta4_peds::{hide_copies, take_other_skins};
use crate::models::{LoadedModel, Part, gta4_mark_heads, show_whole_bodies};

fn shown(sizes: &[(&str, bool, usize)]) -> Vec<String> {
    let mut parts: Vec<Part> = sizes
        .iter()
        .enumerate()
        .map(|(drawable, (name, visible, _))| Part {
            name: (*name).to_owned(),
            group: String::new(),
            drawable,
            transform: rage_formats::math::IDENTITY,
            visible: *visible,
            bone: None,
        })
        .collect();
    show_whole_bodies(&mut parts, &sizes.iter().map(|s| s.2).collect::<Vec<_>>());
    parts.into_iter().filter(|p| p.visible).map(|p| p.name).collect()
}

#[test]
fn a_stand_in_gives_way_to_the_first_whole_variant_of_the_body() {
    let names = shown(&[
        ("uppr_002_u", false, 900),
        ("uppr_000_u", true, 12),
        ("uppr_001_u", false, 10),
        ("uppr_003_u", false, 800),
        ("lowr_000_u", true, 500),
        ("lowr_001_u", false, 600),
        ("feet_000_u", true, 4),
        ("suse_000_u", true, 4),
        ("suse_001_u", false, 300),
    ]);
    // Nothing better for the feet; glasses and the like stay off.
    assert_eq!(names, ["uppr_002_u", "lowr_000_u", "feet_000_u", "suse_000_u"]);
}

#[test]
fn heads_with_a_skins_texture_get_the_skin_shader() {
    let ped = joaat("gta_ped");
    let clear = texture("HEAD_DIFF_000", 2, 1, &[1, 1, 1, 0, 1, 1, 1, 9]);
    let solid = texture("head_diff_001", 2, 1, &[1, 1, 1, 255, 1, 1, 1, 0]);
    let hair = texture("hair_diff_000", 2, 1, &[0; 8]);
    let shaders = ["HEAD_DIFF_000", "head_diff_001", "hair_diff_000", "head_diff_missing"].map(|t| shader(ped, &[t]));
    let mut drawables = vec![("head_000_r".to_owned(), drawable(shaders.to_vec(), vec![triangle(0)]))];
    gta4_mark_heads(&mut drawables, &[("x.wtd".to_owned(), dictionary(vec![clear, solid, hair]))]);
    let hashes: Vec<u32> = drawables[0].1.shaders.iter().map(|s| s.name_hash).collect();
    assert_eq!(hashes, [joaat("gta_ped_skin"), ped, ped, ped]);
}

#[test]
fn a_missing_picture_is_taken_from_another_skin() {
    let names = ["head_diff_000_a_uni", "uppr_diff_000_a_uni", "hair_diff_001_a_uni", "givemechecker"];
    let mut drawables =
        vec![("head_000_u".to_owned(), drawable(names.map(|n| shader(1, &[n])).to_vec(), vec![triangle(0)]))];
    let there = [
        "head_diff_000_a_whi",
        "Head_Diff_000_a_bla",
        "head_diff_000_b_bla",
        "uppr_diff_000_a_uni",
        "uppr_diff_000_a_bla",
    ];
    let pictures = there.map(|n| texture(n, 1, 1, &[0; 4])).to_vec();
    take_other_skins(&mut drawables, &[("cs.wtd".to_owned(), dictionary(pictures))]);
    let shown: Vec<_> = drawables[0].1.shaders.iter().map(|s| s.base_texture().unwrap()).collect();
    assert_eq!(shown, ["Head_Diff_000_a_bla", "uppr_diff_000_a_uni", "hair_diff_001_a_uni", "givemechecker"]);
    assert_eq!(drawables[0].1.shaders[0].textures, ["Head_Diff_000_a_bla"]);
}

#[test]
fn an_unnamed_copy_of_a_shown_body_part_is_hidden() {
    let mut other = triangle(0);
    other.positions[0][2] = 1.0;
    let mut beside = triangle(0);
    beside.positions.iter_mut().for_each(|p| p[1] += 0.5);
    let pieces = [("lowr_000_u", triangle(0)), ("ped#81e2e57d", beside), ("ped#cd9f19fd", other)];
    let model = LoadedModel::from_drawables(
        pieces.into_iter().map(|(n, m)| (n.to_owned(), drawable(vec![shader(1, &[])], vec![m]))).collect(),
    );
    let mut parts = model.parts.clone();
    hide_copies(&model.drawables, &mut parts);
    assert_eq!(parts.iter().map(|p| p.visible).collect::<Vec<_>>(), [true, false, true]);
    // The body part itself hidden: its copy is all there is.
    let mut parts = model.parts.clone();
    parts[0].visible = false;
    hide_copies(&model.drawables, &mut parts);
    assert!(parts[1].visible);
}
