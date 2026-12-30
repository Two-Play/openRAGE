use std::sync::Arc;

use rage_core::hash::joaat;
use rage_formats::drawable::param;

use super::support::{dictionary, drawable, shader, texture, triangle};
use crate::models::{ADDED_PREFIX, Found, LoadedModel, TextureOrigin, fill_placeholders};

fn tex(name: &str) -> rage_formats::texture::Texture {
    texture(name, 1, 1, &[1, 2, 3, 255])
}

/// One drawable using `body`, `Wheel`, `lights` and `gone`; `body` is
/// embedded and also beside it, `Wheel` beside it, `lights` shared.
fn model() -> LoadedModel {
    let mut d = drawable(vec![shader(joaat("default"), &["body", "Wheel", "lights", "gone"])], vec![triangle(0)]);
    d.textures = Some(dictionary(vec![tex("body")]));
    let mut m = LoadedModel::from_drawables(vec![("car".into(), d)]);
    m.external.push(("car.ytd".into(), dictionary(vec![tex("BODY"), tex("wheel")])));
    m.set_shared(vec![Arc::new(tex("lights"))]);
    m
}

#[test]
fn find_texture_says_where_the_renderer_finds_it() {
    let m = model();
    let d = &m.drawables[0].1;
    assert_eq!(m.find_texture(d, "BODY").map(|(_, f)| f), Some(Found::Embedded));
    assert_eq!(m.find_texture(d, "wheel").map(|(t, f)| (t.name.as_str(), f)), Some(("wheel", Found::External(0))));
    assert_eq!(m.find_texture(d, "lights").map(|(_, f)| f), Some(Found::Shared));
    assert!(m.find_texture(d, "gone").is_none());
    assert!(std::ptr::eq(m.texture(d, "wheel").unwrap(), m.find_texture(d, "wheel").unwrap().0));
}

#[test]
fn added_textures_come_first() {
    let mut m = model();
    m.add_textures(format!("{ADDED_PREFIX}mine.ytd"), dictionary(vec![tex("body")]));
    let d = &m.drawables[0].1;
    let found = m.find_texture(d, "body").map(|(_, f)| f).unwrap();
    assert_eq!(found, Found::Added(1));
    assert_eq!(m.origin(found), TextureOrigin::Added("mine.ytd".into()));
}

#[test]
fn used_textures_lists_each_once_missing_first() {
    let mut m = model();
    let again = drawable(vec![shader(joaat("default"), &["WHEEL", "rim"])], vec![triangle(0)]);
    m.drawables.push(("rim".into(), again));
    let used = m.used_textures();
    let rows: Vec<(&str, usize, Option<TextureOrigin>)> =
        used.iter().map(|u| (u.name.as_str(), u.drawable, u.origin.clone())).collect();
    assert_eq!(
        rows,
        [
            ("gone", 0, None),
            ("rim", 1, None),
            ("body", 0, Some(TextureOrigin::Embedded)),
            ("lights", 0, Some(TextureOrigin::Shared)),
            ("wheel", 0, Some(TextureOrigin::Dictionary("car.ytd".into()))),
        ]
    );
    assert!(used[0].missing() && !used[2].missing());
}

#[test]
fn unseen_shaders_are_left_out() {
    let d = drawable(vec![shader(0xe4df_46d5, &["givemechecker"])], vec![triangle(0)]);
    assert!(LoadedModel::from_drawables(vec![("fx".into(), d)]).used_textures().is_empty());
}

#[test]
fn the_engine_placeholder_is_not_missing() {
    let d = drawable(vec![shader(joaat("weapon_normal_spec_alpha"), &["sight", "givemechecker"])], vec![triangle(0)]);
    let m = LoadedModel::from_drawables(vec![("w".into(), d)]);
    let names: Vec<String> = m.used_textures().into_iter().map(|u| u.name).collect();
    assert_eq!(names, ["sight"]);
}

#[test]
fn an_outfit_fills_in_what_a_part_has_no_texture_for() {
    let with = |parameter, name: &str| {
        let mut s = shader(1, &["zz_ab", "givemechecker"]);
        s.samplers = vec![(param::DIFFUSE_TEX, "zz_ab".into()), (parameter, name.into())];
        s
    };
    let shaders =
        vec![with(param::SPECULAR_TEX, "GiveMeChecker"), with(param::SPECULAR_TEX, "own"), with(7, "givemechecker")];
    let mut d = drawable(shaders, vec![triangle(0)]);
    fill_placeholders(&mut d, param::SPECULAR_TEX, "zz_ma");
    let second: Vec<_> = d.shaders.iter().map(|s| s.samplers[1].1.as_str()).collect();
    assert_eq!(second, ["zz_ma", "own", "givemechecker"]);
    assert!(d.shaders[0].textures.iter().any(|t| t == "zz_ma"), "it is loaded with the others");
}
