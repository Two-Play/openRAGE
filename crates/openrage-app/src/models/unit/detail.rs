use rage_core::hash::joaat;

use super::support::{dictionary, drawable, shader, texture, triangle};
use crate::models::detail::{NAME, pick};
use crate::models::missing_textures;

fn tex(name: &str) -> rage_formats::texture::Texture {
    texture(name, 1, 1, &[1, 2, 3, 255])
}

#[test]
fn only_the_wanted_detail_textures_are_taken() {
    let dict = dictionary(vec![tex("env_smooth_concrete2"), tex("env_noise_heavy"), tex("env_wood")]);
    let picked = pick(&dict, &["ENV_SMOOTH_CONCRETE2".to_owned()]).unwrap();
    let names: Vec<&str> = picked.textures.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["env_smooth_concrete2"]);
    assert!(picked.stored.is_empty() || picked.stored.len() == picked.textures.len());
    assert!(pick(&dict, &["w_pi_appistol".to_owned()]).is_none());
}

#[test]
fn a_weapon_finds_its_detail_map_in_mapdetail() {
    // The AP pistol binds `ENV_SMOOTH_CONCRETE2` to its detail sampler; its
    // own dictionary lacks it, the game keeps it in `mapdetail.ytd`.
    let d = drawable(
        vec![shader(joaat("weapon_normal_spec_detail_palette"), &["W_PI_APPistol", "ENV_SMOOTH_CONCRETE2"])],
        vec![triangle(0)],
    );
    let drawables = vec![("w_pi_appistol".to_owned(), d)];
    let mut external = vec![("w_pi_appistol.ytd".to_owned(), dictionary(vec![tex("w_pi_appistol")]))];
    let missing = missing_textures(&drawables, &external);
    assert_eq!(missing, ["ENV_SMOOTH_CONCRETE2"]);
    let mapdetail = dictionary(vec![tex("env_smooth_concrete2"), tex("env_wood")]);
    external.push((NAME.to_owned(), pick(&mapdetail, &missing).unwrap()));
    assert!(missing_textures(&drawables, &external).is_empty());
}
