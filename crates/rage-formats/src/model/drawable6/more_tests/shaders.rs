use super::super::{parse, texture_name};
use super::support::*;
use crate::drawable::{Drawable, Shader};

const DIFFUSETEX: u32 = 0xC8E8_C282;
const DIFFUSETEXTURE: u32 = 0x2D14_F172;
const LAYER0: u32 = 0x3463_94EA;
const OTHER: u32 = 0x1234_5678;

const INFO: usize = 0x600;
const LIST: usize = 0x640;
const TEXTURES: usize = 0x680;
const ASSETS: usize = 0x800;

/// One parameter of a shader: its name hash and the word naming what it binds.
struct Param {
    name: u32,
    data: u32,
}

/// A texture a shader binds: its key and the kind word in front of its asset.
struct Bound {
    key: u64,
    kind: u32,
}

fn texture_param(name: u32, number: u32) -> Param {
    Param { name, data: number << 2 }
}

/// The square's resource with its one shader binding `textures` through `params`.
fn with_shader(textures: &[Bound], params: &[Param]) -> Vec<Shader> {
    with_numbers(textures, params, &[]).shaders
}

/// Like [`with_shader`], the whole drawable, with `numbers` in the shader's
/// second buffer of numbers, one after another from its start.
fn with_numbers(textures: &[Bound], params: &[Param], numbers: &[f32]) -> Drawable {
    with_all(textures, params, numbers, |_, _| {})
}

/// The same, with the resource edited before it is read.
fn with_all(textures: &[Bound], params: &[Param], numbers: &[f32], edit: impl Fn(&mut [u8], &mut [u8])) -> Drawable {
    const BUFFERS: usize = 0x980;
    const SECOND: usize = 0x9A0;
    let (mut s, mut g) = resource();
    s.resize(0xA00, 0);
    sys_pointer(&mut s, SHADER + 16, LIST);
    sys_pointer(&mut s, SHADER + 32, INFO);
    s[INFO + 1] = textures.len() as u8;
    s[INFO + 4] = params.len() as u8;
    for (i, p) in params.iter().enumerate() {
        put(&mut s, INFO + 8 + i * 8, &p.name.to_le_bytes());
        put(&mut s, INFO + 12 + i * 8, &p.data.to_le_bytes());
    }
    for (i, t) in textures.iter().enumerate() {
        let (texture, asset) = (TEXTURES + i * 80, ASSETS + 16 + i * 32);
        sys_pointer(&mut s, LIST + i * 8, texture);
        sys_pointer(&mut s, texture + 48, asset);
        put(&mut s, asset - 16, &t.kind.to_le_bytes());
        put(&mut s, asset + 8, &t.key.to_le_bytes());
    }
    sys_pointer(&mut s, SHADER + 8, BUFFERS);
    sys_pointer(&mut s, BUFFERS + 8, SECOND);
    for (k, n) in numbers.iter().enumerate() {
        put(&mut s, SECOND + k * 4, &n.to_le_bytes());
    }
    edit(&mut s, &mut g);
    let drawables: Vec<Drawable> = parse(&s, &g).unwrap();
    drawables.into_iter().next().unwrap()
}

fn texture(key: u64) -> Bound {
    Bound { key, kind: 6 }
}

#[test]
fn a_texture_is_named_by_its_key_in_sixteen_digits() {
    assert_eq!(texture_name(0xAB), "00000000000000ab");
    assert_eq!(texture_name(u64::MAX), "ffffffffffffffff");
}

#[test]
fn a_shader_without_textures_has_only_its_hash() {
    let (s, g) = resource();
    let shaders = parse(&s, &g).unwrap().remove(0).shaders;
    assert_eq!(shaders.len(), 1);
    assert_eq!(shaders[0].name_hash, 0xABCD_1234);
    assert!(shaders[0].textures.is_empty() && shaders[0].samplers.is_empty());
}

#[test]
fn the_base_colour_comes_first_and_the_other_textures_follow() {
    let shaders =
        with_shader(&[texture(0x11), texture(0x22)], &[texture_param(OTHER, 1), texture_param(DIFFUSETEX, 0)]);
    assert_eq!(shaders[0].textures, [texture_name(0x11)]);
    let samplers = &shaders[0].samplers;
    assert_eq!(samplers, &[(crate::drawable::param::DIFFUSE_TEX, texture_name(0x11)), (OTHER, texture_name(0x22))]);
}

#[test]
fn the_best_parameter_for_the_base_colour_wins() {
    let params = [texture_param(LAYER0, 2), texture_param(DIFFUSETEXTURE, 1), texture_param(DIFFUSETEX, 0)];
    let all = [texture(0x11), texture(0x22), texture(0x33)];
    assert_eq!(with_shader(&all, &params)[0].textures, [texture_name(0x11)]);
    assert_eq!(with_shader(&all, &params[..2])[0].textures, [texture_name(0x22)]);
    assert_eq!(with_shader(&all, &params[..1])[0].textures, [texture_name(0x33)]);
}

#[test]
fn terrain_takes_the_colours_of_the_ground_seen_from_above() {
    let params = [texture_param(DIFFUSETEX, 0), texture_param(super::super::GROUND_COLOUR, 1)];
    let shaders = with_shader(&[texture(0x11), texture(0x22)], &params);
    assert_eq!(shaders[0].textures, [texture_name(0x22)]);
    assert_eq!(shaders[0].samplers, [(crate::drawable::param::DIFFUSE_TEX, texture_name(0x22))]);
    assert_eq!(shaders[0].ground_texture(), None);
}

#[test]
fn ground_without_all_four_layers_takes_its_tint() {
    // Nothing is repeated over it by world position: that covered roads and runways with a coarse pattern.
    let [mix, layer, wide] = crate::drawable::param::GROUND;
    let all = [texture(0x11), texture(0x22), texture(0x33), texture(0x44)];
    let params = [texture_param(DIFFUSETEX, 0), texture_param(mix, 1), texture_param(layer, 2), texture_param(wide, 3)];
    let shaders = with_shader(&all, &params);
    assert_eq!(shaders[0].textures, [texture_name(0x44)]);
    assert_eq!(shaders[0].ground_texture(), None);
}

#[test]
fn terrain_seen_from_afar_takes_its_second_colour_texture() {
    use super::super::{TERRAIN_AFAR, base_colour};
    let bound = [(DIFFUSETEX, 1), (TERRAIN_AFAR.1, 2)];
    assert_eq!(base_colour(TERRAIN_AFAR.0, &bound), Some(&bound[1]));
    assert_eq!(base_colour(TERRAIN_AFAR.0, &bound[..1]), Some(&bound[0]));
    assert_eq!(base_colour(0x1234, &bound), Some(&bound[0]));
    assert_eq!(base_colour(0x1234, &bound[1..]), None);
}

#[test]
fn the_losing_base_colour_parameters_stay_as_samplers() {
    let params = [texture_param(DIFFUSETEXTURE, 1), texture_param(DIFFUSETEX, 0)];
    let shaders = with_shader(&[texture(0x11), texture(0x22)], &params);
    let samplers: Vec<u32> = shaders[0].samplers.iter().map(|s| s.0).collect();
    assert_eq!(samplers, [crate::drawable::param::DIFFUSE_TEX, DIFFUSETEXTURE]);
}

#[test]
fn only_other_textures_give_no_base_colour() {
    let shaders = with_shader(&[texture(0x22)], &[texture_param(OTHER, 0)]);
    assert!(shaders[0].textures.is_empty());
    assert_eq!(shaders[0].samplers, [(OTHER, texture_name(0x22))]);
}

#[test]
fn parameters_that_are_not_pool_textures_are_skipped() {
    let params = [Param { name: DIFFUSETEX, data: 1 }, texture_param(DIFFUSETEXTURE, 5), texture_param(LAYER0, 0)];
    let shaders = with_shader(&[Bound { key: 0x11, kind: 3 }], &params);
    assert!(shaders[0].textures.is_empty() && shaders[0].samplers.is_empty());
    let shaders = with_shader(&[texture(0)], &[texture_param(DIFFUSETEX, 0)]);
    assert!(shaders[0].textures.is_empty(), "a key of zero names no texture");
}

#[test]
fn a_shader_group_with_no_or_too_many_shaders_lists_none() {
    for count in [0u16, 513] {
        let (mut s, g) = resource();
        put(&mut s, GROUP + 24, &count.to_le_bytes());
        assert!(parse(&s, &g).unwrap()[0].shaders.is_empty(), "{count}");
    }
}

#[test]
fn a_shader_group_that_leads_nowhere_lists_none() {
    let (mut s, g) = resource();
    put(&mut s, GROUP + 16, &[0; 8]);
    assert!(parse(&s, &g).unwrap()[0].shaders.is_empty());
}

/// Terrain in four layers: what says how they mix, and its four layers.
fn terrain_params() -> ([Bound; 5], Vec<Param>) {
    use crate::drawable::param::{LOOKUP_TEX, TERRAIN_LAYERS};
    let textures = [texture(0x10), texture(0x11), texture(0x12), texture(0x13), texture(0x14)];
    let mut params = vec![texture_param(LOOKUP_TEX, 0)];
    params.extend((0..4).map(|k| texture_param(TERRAIN_LAYERS[k], k as u32 + 1)));
    (textures, params)
}

#[test]
fn terrain_in_four_layers_shows_them_mixed() {
    let (textures, params) = terrain_params();
    let shader = &with_shader(&textures, &params)[0];
    let atlas = shader.terrain().expect("terrain");
    let layers = [0x11, 0x12, 0x13, 0x14].map(texture_name);
    assert_eq!(crate::drawable::terrain_atlas_layers(atlas), Some(layers.each_ref().map(String::as_str)));
    // Its colour where nothing is mixed: the first layer.
    assert_eq!(shader.textures, [texture_name(0x11)]);
    // Not all four layers: no terrain.
    assert_eq!(with_shader(&textures, &params[..4])[0].terrain(), None);
}

#[test]
fn terrain_layers_repeat_as_often_as_their_shader_says() {
    let (textures, mut params) = terrain_params();
    let plain = with_numbers(&textures, &params, &[]);
    // Four numbers in the second buffer, from its start.
    params.push(Param { name: super::super::TERRAIN_REPEATS, data: 16 << 20 | 1 << 2 | 3 });
    // One number for each direction: a road repeats more along than across.
    let repeated = with_numbers(&textures, &params, &[3.0, 36.0, 0.0, 0.0]);
    let (before, after) = (&plain.meshes[0].uvs, &repeated.meshes[0].uvs);
    assert!(!before.is_empty());
    for (b, a) in before.iter().zip(after) {
        assert_eq!(*a, [b[0] * 3.0, b[1] * 36.0]);
    }
    // A number that makes no sense leaves them as they are.
    let wild = with_numbers(&textures, &params, &[f32::NAN, 0.0, 0.0, 0.0]);
    assert_eq!(&wild.meshes[0].uvs, before);
}

/// A second vertex colour: the first vertex [51, 102, 0, 255], the others
/// all red and green.
fn second_colours(s: &mut [u8], g: &mut [u8]) {
    part(s, 25, 0x00, 4, 28);
    put(g, 0, &[51, 102, 0, 255]);
    for i in 1..4 {
        put(g, i * 4, &[255, 255, 0, 255]);
    }
}

#[test]
fn terrain_mixes_its_layers_by_the_second_vertex_colour() {
    let (textures, params) = terrain_params();
    let mesh = &with_all(&textures, &params, &[], second_colours).meshes[0];
    assert_eq!(mesh.layer_weights.len(), 4);
    // Red, green and blue the first three layers, the rest the fourth.
    let close = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5);
    assert!(close(mesh.layer_weights[0], [0.2, 0.4, 0.0, 0.4]));
    // More than all: shared out so that they make one.
    assert!(close(mesh.layer_weights[1], [0.5, 0.5, 0.0, 0.0]));
    // Other meshes' second colours mean something else.
    let plain = &with_all(&textures, &params[..4], &[], second_colours).meshes[0];
    assert!(plain.layer_weights.is_empty());
}
