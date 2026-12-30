use super::support::{Mem, SYS, group, sga_shader};
use super::*;

fn texture(m: &mut Mem, name: &str) -> u64 {
    let t = m.alloc(0x40);
    let s = m.string(name);
    m.ptr(t + 0x28, s);
    t
}

#[test]
fn enhanced_shaders_name_their_textures_by_slot() {
    let mut m = Mem::new();
    let (a, b) = (texture(&mut m, "diffuse_a"), texture(&mut m, "normal_b"));
    let s = sga_shader(&mut m, 0x1234, &[a, b], 2, &[(param::DIFFUSE_TEX, 0), (param::BUMP_TEX, 4)]);
    let g = group(&mut m, &[s]);
    m.ptr(SYS + 0x10, g);
    let d = parse_ydr(&m.res(159)).unwrap();
    assert_eq!(d.shaders.len(), 1);
    let s = &d.shaders[0];
    assert_eq!(s.name_hash, 0x1234);
    assert_eq!(s.textures, ["diffuse_a", "normal_b"]);
    assert_eq!(s.samplers, [(param::DIFFUSE_TEX, "diffuse_a".to_string()), (param::BUMP_TEX, "normal_b".to_string())]);
    assert_eq!(s.sampler(param::BUMP_TEX), Some("normal_b"));
    assert_eq!(s.base_texture(), Some("diffuse_a"));
}

#[test]
fn parameters_that_are_not_textures_or_have_no_slot_are_skipped() {
    let mut m = Mem::new();
    let a = texture(&mut m, "diffuse_a");
    let s = sga_shader(&mut m, 1, &[a, 0], 2, &[(7, 1), (8, 12), (param::DIFFUSE_TEX, 0), (9, 4)]);
    let g = group(&mut m, &[s]);
    m.ptr(SYS + 0x10, g);
    let d = parse_ydr(&m.res(159)).unwrap();
    assert_eq!(d.shaders[0].samplers, [(param::DIFFUSE_TEX, "diffuse_a".to_string())], "a null texture is skipped");
}

#[test]
fn a_shader_without_a_parameter_block_has_no_textures() {
    let mut m = Mem::new();
    let a = texture(&mut m, "diffuse_a");
    let s = sga_shader(&mut m, 1, &[a], 1, &[(param::DIFFUSE_TEX, 0)]);
    m.ptr(s + 0x20, 0);
    let g = group(&mut m, &[s]);
    m.ptr(SYS + 0x10, g);
    assert!(parse_ydr(&m.res(159)).unwrap().shaders[0].textures.is_empty());
}

#[test]
fn texture_names_must_be_plain_and_short() {
    let mut m = Mem::new();
    let long = "x".repeat(128);
    let names = ["", "has space", "ünïcode", long.as_str(), "fine_name", "fine_name"];
    let textures: Vec<u64> = names.iter().map(|n| texture(&mut m, n)).collect();
    let params: Vec<(u32, u32)> = (0..6).map(|i| (100 + i, i * 4)).collect();
    let s = sga_shader(&mut m, 1, &textures, 6, &params);
    let g = group(&mut m, &[s]);
    m.ptr(SYS + 0x10, g);
    let shader = parse_ydr(&m.res(159)).unwrap().shaders.remove(0);
    assert_eq!(shader.textures, ["fine_name"], "a name used twice is listed once");
    assert_eq!(shader.samplers, [(104, "fine_name".to_string()), (105, "fine_name".to_string())]);
}

fn legacy_shader(m: &mut Mem, name_hash: u32, params: &[(u8, Option<u64>, u32)]) -> u64 {
    let s = m.alloc(0x20);
    let data: u64 = params.iter().map(|p| p.0 as u64).sum::<u64>() * 16;
    let block = m.alloc(params.len() * 16 + data as usize + params.len() * 4);
    for (i, (t, tex, hash)) in params.iter().enumerate() {
        m.u8(block + i as u64 * 16, *t);
        if let Some(tex) = tex {
            m.ptr(block + i as u64 * 16 + 8, *tex);
        }
        m.u32(block + params.len() as u64 * 16 + data + i as u64 * 4, *hash);
    }
    m.ptr(s, block);
    m.u32(s + 8, name_hash);
    m.u8(s + 0x10, params.len() as u8);
    s
}

#[test]
fn legacy_shaders_keep_their_textures_among_other_parameters() {
    let mut m = Mem::new();
    let (a, b) = (texture(&mut m, "diffuse_a"), texture(&mut m, "spec_b"));
    let s = legacy_shader(
        &mut m,
        0x77,
        &[(0, Some(a), param::DIFFUSE_SAMPLER), (1, None, 5), (0, Some(b), param::SPEC_SAMPLER), (0, None, 6)],
    );
    let g = group(&mut m, &[s]);
    m.ptr(SYS + 0x10, g);
    let d = parse_ydr(&m.res(VERSION_YDR_LEGACY)).unwrap();
    let shader = &d.shaders[0];
    assert_eq!(shader.name_hash, 0x77);
    assert_eq!(
        shader.samplers,
        [(param::DIFFUSE_SAMPLER, "diffuse_a".to_string()), (param::SPEC_SAMPLER, "spec_b".to_string())]
    );
    assert_eq!(shader.base_texture(), Some("diffuse_a"));
}

#[test]
fn relief_and_shine_are_found_by_the_names_of_both_editions() {
    let with = |names: [u32; 2]| Shader {
        samplers: vec![(names[0], "relief".into()), (names[1], "shine".into())],
        bucket: Some(Bucket::Opaque),
        ..Shader::default()
    };
    for shader in [with([param::BUMP_TEX, param::SPECULAR_TEX]), with([param::BUMP_SAMPLER, param::SPEC_SAMPLER])] {
        assert_eq!((shader.normal_texture(), shader.specular_texture()), (Some("relief"), Some("shine")));
    }
    let of_gta4 = Shader { bucket: None, ..with([param::BUMP_SAMPLER, param::SPEC_SAMPLER]) };
    assert_eq!((of_gta4.normal_texture(), of_gta4.specular_texture()), (None, None));
}

/// A shader of Legacy whose only parameter is `matDiffuseColor`.
fn painted(name: &str, value: [f32; 3], bucket: u8) -> Shader {
    let mut m = Mem::new();
    let numbers = m.alloc(16);
    m.f32s(numbers, &value);
    let s = legacy_shader(&mut m, rage_core::hash::joaat(name), &[(1, Some(numbers), param::MAT_DIFFUSE_COLOR)]);
    m.u8(s + 0x11, bucket);
    let g = group(&mut m, &[s]);
    m.ptr(SYS + 0x10, g);
    parse_ydr(&m.res(VERSION_YDR_LEGACY)).unwrap().shaders.remove(0)
}

#[test]
fn a_vehicle_shader_names_the_colour_it_takes_or_has_its_own() {
    let paint = |name, value| painted(name, value, 0).paint;
    assert_eq!(paint("vehicle_tire", [2.0, 4.0, 4.0]), Some(PaintLayer::Vehicle(4)));
    assert_eq!(paint("vehicle_mesh", [0.25, 0.5, 0.75]), Some(PaintLayer::Own([0.25, 0.5, 0.75])));
    assert_eq!(paint("vehicle_mesh", [2.0, 4.0, 3.0]), Some(PaintLayer::Own([2.0, 4.0, 3.0])));
    assert_eq!(paint("vehicle_mesh", [2.0, 5.0, 5.0]), Some(PaintLayer::Own([1.0; 3])), "none");
    for other in ["normal_spec", "vehicle_vehglass", "vehicle_licenseplate", "vehicle_decal"] {
        assert_eq!(paint(other, [2.0, 1.0, 1.0]), None, "{other} does not use it");
    }
}

/// How a shader of Legacy shines that has these numbers (and a picture of its shine, if `mapped`).
fn shine(name: &str, mapped: bool, numbers: &[(u32, [f32; 3])]) -> Shine {
    let mut m = Mem::new();
    let mut params: Vec<(u8, Option<u64>, u32)> = Vec::new();
    if mapped {
        params.push((0, Some(texture(&mut m, "shine")), param::SPEC_SAMPLER));
    }
    for (hash, value) in numbers {
        let at = m.alloc(16);
        m.f32s(at, value);
        params.push((1, Some(at), *hash));
    }
    let s = legacy_shader(&mut m, rage_core::hash::joaat(name), &params);
    let g = group(&mut m, &[s]);
    m.ptr(SYS + 0x10, g);
    parse_ydr(&m.res(VERSION_YDR_LEGACY)).unwrap().shaders.remove(0).shine.unwrap()
}

#[test]
fn each_kind_of_shader_reads_its_picture_of_the_shine_in_its_own_way() {
    let numbers = [
        (param::SPECULAR_INTENSITY, [0.5, 0.0, 0.0]),
        (param::SPECULAR_FALLOFF, [50.0, 0.0, 0.0]),
        (param::SPECULAR_FRESNEL, [0.75, 0.0, 0.0]),
    ];
    // A ped's blue marks what it is made of, and its green is the gloss: neither makes it shine.
    let ped = shine("ped", true, &numbers);
    let expected =
        Shine { mapped: true, strength: [0.5, 0.0, 0.0], gloss: Gloss::Green(50.0), fresnel: Some(0.75), sheen: 0.0 };
    assert_eq!(ped, expected);
    let masked = [&numbers[..], &[(param::SPECULAR_MASK, [0.0, 1.0, 0.5])]].concat();
    let prop = shine("normal_spec", true, &masked);
    assert_eq!(prop, Shine { strength: [0.0, 0.5, 0.25], gloss: Gloss::Alpha(50.0), ..expected });
    let mesh = shine("vehicle_mesh", true, &numbers);
    assert_eq!((mesh.gloss, mesh.fresnel), (Gloss::Green(460.0), None), "its own numbers");
    // Without a picture alike everywhere, if the shader has numbers for it.
    let even = shine("default_spec", false, &numbers);
    assert_eq!(even, Shine { mapped: false, gloss: Gloss::Alpha(50.0), ..expected });
    assert_eq!(shine("default", false, &[]), Shine::DULL);
    for dull in ["ped_default", "ped_default_mp", "vehicle_interior2"] {
        assert_eq!(shine(dull, true, &masked), Shine::DULL, "{dull}");
    }
}

#[test]
fn enhanced_says_with_other_names_how_it_shines() {
    let mut m = Mem::new();
    let picture = texture(&mut m, "shine");
    // Numbers of four bytes at 0 and 4 of the first buffer.
    let number = |at: u32| 3 | at << 8 | 4 << 20;
    let params = [(param::SPECULAR_TEX, 0), (param::SPECULAR_COLOR, number(0)), (param::SPECULAR_EXPONENT, number(4))];
    let s = sga_shader(&mut m, rage_core::hash::joaat("ped"), &[picture], 1, &params);
    let (buffers, values) = (m.alloc(8), m.alloc(16));
    m.f32s(values, &[0.25, 60.0]);
    m.ptr(buffers, values);
    m.ptr(s + 8, buffers);
    let g = group(&mut m, &[s]);
    m.ptr(SYS + 0x10, g);
    let shine = parse_ydr(&m.res(159)).unwrap().shaders.remove(0).shine.unwrap();
    assert_eq!((shine.mapped, shine.strength, shine.gloss), (true, [0.25, 0.0, 0.0], Gloss::Green(60.0)));
}

#[test]
fn only_a_weapon_has_the_second_highlight() {
    let numbers = [(param::SPECULAR2_INTENSITY, [4.0, 0.0, 0.0]), (param::SPECULAR_FRESNEL, [0.5, 0.0, 0.0])];
    assert_eq!(shine("weapon_normal_spec_palette", true, &numbers).sheen, 2.0);
    assert_eq!(shine("weapon_normal_spec_palette", true, &numbers[1..]).sheen, 0.0);
    assert_eq!(shine("normal_spec", true, &numbers).sheen, 0.0);
}

#[test]
fn the_pass_of_a_shader_is_read_without_its_flag() {
    let bucket = |byte| painted("ped", [0.0; 3], byte).bucket;
    let passes = [Bucket::Opaque, Bucket::Alpha, Bucket::Decal, Bucket::Cutout, Bucket::Other];
    assert_eq!([0, 1, 2, 3, 6].map(bucket), passes.map(Some));
    assert_eq!(bucket(0x83), Some(Bucket::Cutout));
    let solid = |byte| painted("ped", [0.0; 3], byte).is_solid();
    assert_eq!([0, 1, 2, 3].map(solid), [true, false, false, false]);
}

#[test]
fn at_most_512_shaders_are_read() {
    let mut m = Mem::new();
    let s = sga_shader(&mut m, 1, &[], 0, &[]);
    let g = group(&mut m, &vec![s; 600]);
    m.ptr(SYS + 0x10, g);
    assert_eq!(parse_ydr(&m.res(159)).unwrap().shaders.len(), 512);
}

#[test]
fn damaged_shaders_leave_the_drawable_without_any() {
    let mut m = Mem::new();
    let s = sga_shader(&mut m, 1, &[], 0, &[]);
    let g = group(&mut m, &[s, SYS + 0x10_0000]);
    m.ptr(SYS + 0x10, g);
    let res = m.res(159);
    assert!(read_shaders(&res, g, Gen::Enhanced).is_err());
    assert!(parse_ydr(&res).unwrap().shaders.is_empty());
}

#[test]
fn an_embedded_texture_dictionary_that_cannot_be_read_is_left_out() {
    let mut m = Mem::new();
    let g = group(&mut m, &[]);
    m.ptr(g + 8, SYS + 0x10_0000);
    m.ptr(SYS + 0x10, g);
    let res = m.res(159);
    assert!(parse_ydr(&res).unwrap().textures.is_none());
    assert!(parse_ydr_rdr2(&res).unwrap().textures.is_none());
}

/// A group whose texture dictionary is at `txd`.
fn group_with_dict(m: &mut Mem, txd: u64) -> u64 {
    let g = group(m, &[]);
    m.ptr(g + 8, txd);
    g
}

#[test]
fn a_drawable_carries_one_texture_dictionary() {
    let mut m = Mem::new();
    let g = group_with_dict(&mut m, SYS + 0x180);
    m.ptr(SYS + 0x10, g);
    let (enhanced, dicts) = embedded_texture_dicts(&m.res(159), "ydr").unwrap();
    assert!(enhanced);
    assert_eq!(dicts, [SYS + 0x180]);
}

#[test]
fn a_drawable_without_a_group_or_a_dictionary_carries_none() {
    let m = Mem::new();
    assert_eq!(embedded_texture_dicts(&m.res(165), "YDR").unwrap(), (false, Vec::new()));
    let mut m = Mem::new();
    let g = group_with_dict(&mut m, 0);
    m.ptr(SYS + 0x10, g);
    assert!(embedded_texture_dicts(&m.res(165), "ydr").unwrap().1.is_empty());
}

#[test]
fn a_fragment_and_its_parts_carry_each_dictionary_once() {
    let mut m = Mem::new();
    let body = m.alloc(0x80);
    let g = group_with_dict(&mut m, SYS + 0x180);
    m.ptr(body + 0x10, g);
    let part_a = m.alloc(0x80);
    let g2 = group_with_dict(&mut m, SYS + 0x180);
    m.ptr(part_a + 0x10, g2);
    let part_b = m.alloc(0x80);
    let g3 = group_with_dict(&mut m, SYS + 0x1C0);
    m.ptr(part_b + 0x10, g3);
    let lod = m.alloc(0x130);
    let list = m.alloc(24);
    let children: Vec<u64> = [part_a, part_b, 0]
        .iter()
        .map(|p| {
            let c = m.alloc(0xB0);
            m.ptr(c + 0xA0, *p);
            c
        })
        .collect();
    m.ptr(list, children[0]);
    m.ptr(list + 8, children[1]);
    m.ptr(list + 16, children[2]);
    m.ptr(lod + 0xD0, list);
    m.u8(lod + 0x11E, 3);
    let group = m.alloc(0x40);
    m.ptr(group + 0x10, lod);
    m.ptr(SYS + 0x30, body);
    m.ptr(SYS + 0xF0, group);
    let (enhanced, dicts) = embedded_texture_dicts(&m.res(VERSION_YFT_ENHANCED), "yft").unwrap();
    assert!(enhanced);
    assert_eq!(dicts, [SYS + 0x180, SYS + 0x1C0]);
}

#[test]
fn a_drawable_dictionary_carries_the_dictionaries_of_its_drawables() {
    let mut m = Mem::new();
    let a = m.alloc(0x80);
    let g = group_with_dict(&mut m, SYS + 0x180);
    m.ptr(a + 0x10, g);
    let b = m.alloc(0x80);
    let list = m.alloc(24);
    m.ptr(list, a);
    m.ptr(list + 8, b);
    m.ptr(SYS + 0x30, list);
    m.u16(SYS + 0x38, 3);
    let (_, dicts) = embedded_texture_dicts(&m.res(VERSION_YDR_LEGACY), "ydd").unwrap();
    assert_eq!(dicts, [SYS + 0x180]);
}

#[test]
fn texture_dictionaries_of_other_files_are_refused() {
    let m = Mem::new();
    assert_eq!(embedded_texture_dicts(&m.res(159), "ytd").unwrap_err().to_string(), "ytd files have no drawables");
    let m = Mem::new();
    assert_eq!(
        embedded_texture_dicts(&m.res(3), "ydr").unwrap_err().to_string(),
        "unsupported drawable resource version 3"
    );
}

/// A shader binding the four layers of terrain, laid out as GTA V's are.
fn terrain_shader() -> Shader {
    let mut s = Shader::default();
    for (k, p) in param::TERRAIN_LAYERS.into_iter().enumerate() {
        s.add_sampler(p, format!("layer{k}"));
    }
    s.lay_terrain();
    s
}

#[test]
fn gta5_terrain_shows_its_four_layers_side_by_side() {
    let s = terrain_shader();
    let atlas = s.terrain().expect("terrain");
    assert_eq!(terrain_atlas_layers(atlas), Some(["layer0", "layer1", "layer2", "layer3"]));
    let mut three = Shader::default();
    three.add_sampler(param::TERRAIN_LAYERS[0], "layer0".into());
    three.lay_terrain();
    assert_eq!(three.terrain(), None);
}

#[test]
fn legacy_gta5_terrain_is_known_by_the_names_of_its_samplers() {
    // As `terrain_cb_w_4lyr_lod` binds them: colours and normals of each layer, then the mask.
    let mut s = Shader::default();
    for (k, p) in param::TERRAIN_LAYER_SAMPLERS.into_iter().enumerate() {
        s.add_sampler(p, format!("cs_rsl_aa_dirttrack{k}"));
        s.add_sampler(rage_core::hash::joaat(&format!("BumpSampler_layer{k}")), format!("cs_rsl_aa_dirttrack{k}_n"));
    }
    s.add_sampler(param::LOOKUP_SAMPLER, "cs_rsn_sl_cellmask".into());
    s.lay_terrain();
    let layers: Vec<String> = (0..4).map(|k| format!("cs_rsl_aa_dirttrack{k}")).collect();
    let layers: [&str; 4] = std::array::from_fn(|k| layers[k].as_str());
    assert_eq!(s.terrain().and_then(terrain_atlas_layers), Some(layers));
    assert_eq!(s.terrain_mask(), Some("cs_rsn_sl_cellmask"));
    assert_eq!(s.base_texture(), Some("cs_rsl_aa_dirttrack0"), "its first layer, though named like dirt");
}

#[test]
fn gta5_terrain_mixes_its_layers_by_blue_within_pairs_and_green_between_them() {
    let mesh = |colour: [f32; 4]| Mesh { positions: vec![[0.0; 3]], layer_weights: vec![colour], ..Default::default() };
    let mut d = Drawable { shaders: vec![terrain_shader()], ..Default::default() };
    d.meshes = vec![
        mesh([1.0, 0.0, 0.0, 1.0]),
        mesh([1.0, 0.0, 1.0, 1.0]),
        mesh([0.0, 1.0, 0.0, 0.0]),
        mesh([0.0, 0.5, 0.5, 0.0]),
    ];
    let mut rdr2 = d.clone();
    mix_terrain_layers(&mut d, Gen::Enhanced);
    let weights: Vec<[f32; 4]> = d.meshes.iter().map(|m| m.layer_weights[0]).collect();
    assert_eq!(weights, [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.25, 0.25, 0.25, 0.25]]);
    // RDR2's second colour means something else; so does that of other meshes.
    mix_terrain_layers(&mut rdr2, Gen::Rdr2);
    assert!(rdr2.meshes.iter().all(|m| m.layer_weights.is_empty()));
    let mut other = Drawable { shaders: vec![Shader::default()], meshes: vec![mesh([1.0; 4])], ..Default::default() };
    mix_terrain_layers(&mut other, Gen::Legacy);
    assert!(other.meshes[0].layer_weights.is_empty());
}

#[test]
fn gta5_terrain_with_a_mask_keeps_what_the_vertices_say_and_the_mask_mixes_where_they_let_it() {
    let mut shader = terrain_shader();
    shader.add_sampler(param::LOOKUP_TEX, "mask".into());
    assert_eq!(shader.terrain_mask(), Some("mask"));
    assert_eq!(terrain_shader().terrain_mask(), None);
    let coloured = Mesh {
        positions: vec![[0.0; 3]],
        colors: vec![[1.0, 1.0, 1.0, 0.25]],
        layer_weights: vec![[0.0, 0.5, 1.0, 0.0]],
        ..Default::default()
    };
    // `…_cm` shaders: no second colour, the mask alone.
    let bare = Mesh { positions: vec![[0.0; 3]], ..Default::default() };
    let mut d = Drawable { shaders: vec![shader], meshes: vec![coloured, bare], ..Default::default() };
    mix_terrain_layers(&mut d, Gen::Enhanced);
    assert_eq!(d.meshes[0].layer_blend, [[1.0, 0.5, 0.25]]);
    assert_eq!(d.meshes[0].layer_weights, [layer_weights(1.0, 0.5)]);
    assert_eq!(d.meshes[1].layer_blend, [[0.0, 0.0, 0.0]]);
    assert_eq!(d.meshes[1].layer_weights, [[1.0, 0.0, 0.0, 0.0]]);
    // A quarter the vertex's own blue and green, the rest the mask's.
    let mask = [0.0, 1.0, 0.0, 1.0];
    assert_eq!(masked_layer_weights([1.0, 0.5, 0.25], mask), layer_weights(0.25, 0.875));
    assert_eq!(masked_layer_weights([0.0, 0.0, 0.0], mask), [0.0, 0.0, 1.0, 0.0]);
}

/// RDR2's terrain (`terrain_uber_4lyr…`) as it is read: its mask, four
/// layers, and the picture of its sector that tints them.
fn rdr2_terrain_shader() -> Shader {
    let mut s = Shader::default();
    s.add_sampler(param::LOOKUP_TEX, "l_09_c".into());
    for (k, p) in param::TERRAIN_LAYERS.into_iter().enumerate() {
        s.add_sampler(p, format!("layer{k}_abte"));
    }
    s.add_sampler(param::TERRAIN_TINT, "l_09_t".into());
    s.lay_ground();
    s.lay_terrain();
    s
}

#[test]
fn rdr2_terrain_tints_its_four_layers_with_the_picture_of_its_sector() {
    let s = rdr2_terrain_shader();
    let layers = s.terrain().and_then(terrain_atlas_layers);
    assert_eq!(layers, Some(["layer0_abte", "layer1_abte", "layer2_abte", "layer3_abte"]));
    assert_eq!((s.base_texture(), s.terrain_tint()), (Some("l_09_t"), Some("l_09_t")));
    assert_eq!(s.terrain_mask(), Some("l_09_c"));
    // GTA V's terrain has no such picture.
    assert_eq!(terrain_shader().terrain_tint(), None);
}

#[test]
fn rdr2_terrain_is_mixed_by_its_mask_not_by_its_vertices() {
    let mesh = Mesh { positions: vec![[0.0; 3]; 2], layer_weights: vec![[0.3; 4]; 2], ..Default::default() };
    let mut d = Drawable { shaders: vec![rdr2_terrain_shader()], meshes: vec![mesh], ..Default::default() };
    mix_terrain_layers(&mut d, Gen::Rdr2);
    assert!(d.meshes[0].layer_weights.is_empty() && d.meshes[0].layer_blend.is_empty());
}

#[test]
fn rdr2_masks_lay_red_green_and_blue_layers_over_the_first_in_turn() {
    assert_eq!(lookup_layer_weights([0.0, 0.0, 0.0, 1.0]), [1.0, 0.0, 0.0, 0.0]);
    assert_eq!(lookup_layer_weights([1.0, 0.0, 0.0, 1.0]), [0.0, 1.0, 0.0, 0.0]);
    assert_eq!(lookup_layer_weights([1.0, 1.0, 0.0, 1.0]), [0.0, 0.0, 1.0, 0.0]);
    assert_eq!(lookup_layer_weights([0.5, 0.5, 1.0, 0.0]), [0.0, 0.0, 0.0, 1.0]);
    assert_eq!(lookup_layer_weights([0.5, 0.5, 0.5, 1.0]), [0.125, 0.125, 0.25, 0.5]);
    // Beyond the range, as at its ends; the weights always add up to one.
    let w = lookup_layer_weights([2.0, -1.0, 0.25, 1.0]);
    assert_eq!(w, [0.0, 0.75, 0.0, 0.25]);
}

#[test]
fn gta5_detail_maps_are_fine_bumps_not_colours_of_the_ground() {
    let mut s = Shader::default();
    s.add_sampler(0x8dc1_631c, "ENV_NOISE_CONCRETE".into());
    s.add_sampler(param::DIFFUSE_TEX, "road".into());
    s.lay_ground();
    assert_eq!(s.ground_texture(), None);
}

#[test]
fn gta5_distant_tree_cards_are_spread_from_their_middle_into_two_crossed_upright_cards() {
    let corners = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
    let mut mesh = Mesh {
        positions: vec![[10.0, 20.0, 5.0]; 4],
        normals: vec![[0.0, -1.0, 0.0]; 4],
        uvs: corners.to_vec(),
        colors: vec![[1.0; 4]; 4],
        indices: vec![0, 1, 2, 2, 3, 0],
        ..Mesh::default()
    };
    assert!(cross_tree_cards(&mut mesh, [4.0, 6.0]));
    assert_eq!(mesh.positions.len(), 8);
    assert_eq!(mesh.uvs.len(), 8);
    assert_eq!(mesh.colors.len(), 8);
    assert_eq!(mesh.indices, [0, 1, 2, 2, 3, 0, 4, 5, 6, 6, 7, 4]);
    // The bottom left corner (v = 1), along x, then along y; the top right one above.
    assert_eq!(mesh.positions[0], [8.0, 20.0, 2.0]);
    assert_eq!(mesh.positions[2], [12.0, 20.0, 8.0]);
    assert_eq!(mesh.positions[4], [10.0, 18.0, 2.0]);
    assert!(mesh.normals.iter().all(|n| *n == [0.0, 0.0, 1.0]));
    // Cards drawn as they are stay.
    let before = mesh.positions.clone();
    assert!(!cross_tree_cards(&mut mesh, [4.0, 6.0]));
    assert_eq!(mesh.positions, before);
}

#[test]
fn terrain_of_gta6_is_not_tinted_by_what_it_binds_as_tint() {
    // Its first layer is its base colour; the tint is another picture.
    let mut s = Shader::default();
    s.add_sampler(param::DIFFUSE_TEX, "layer0".into());
    s.add_sampler(param::LOOKUP_TEX, "lookup".into());
    s.add_sampler(param::TERRAIN_TINT, "cell_tint".into());
    s.add_sampler(param::TERRAIN_ATLAS, terrain_atlas_name(["layer0", "layer1", "layer2", "layer3"]));
    assert!(s.terrain().is_some() && s.terrain_mask().is_some());
    assert_eq!(s.terrain_tint(), None);
    assert!(rdr2_terrain_shader().terrain_tint().is_some());
}

/// Both GTA Vs' file of a shader with numbers: a texture and `DirtDecalMask`, if it has one.
fn decal_shader(layout_gen: Gen, name: &str, mask: Option<[f32; 3]>) -> Shader {
    let name = rage_core::hash::joaat(name);
    let mut m = Mem::new();
    let picture = texture(&mut m, "shadows_ao");
    let numbers = m.alloc(0x40);
    let s = if layout_gen == Gen::Legacy {
        m.f32s(numbers, &mask.unwrap_or_default());
        // Another number before it: those have their data between the parameters and the names.
        let mut params = vec![(0, Some(picture), param::DIFFUSE_SAMPLER), (1, Some(numbers), 5)];
        params.extend(mask.map(|_| (1, Some(numbers), param::DIRT_DECAL_MASK)));
        legacy_shader(&mut m, name, &params)
    } else {
        // In the second buffer, 20 bytes in.
        m.f32s(numbers + 20, &mask.unwrap_or_default());
        let at = 3 | 1 << 2 | 20 << 8 | 12 << 20;
        let mut params = vec![(5, 3 | 4 << 20), (param::DIFFUSE_TEX, 0)];
        params.extend(mask.map(|_| (param::DIRT_DECAL_MASK, at)));
        let s = sga_shader(&mut m, name, &[picture], 1, &params);
        let buffers = m.alloc(16);
        m.ptr(buffers + 8, numbers);
        m.ptr(s + 0x08, buffers);
        s
    };
    let g = group(&mut m, &[s]);
    m.ptr(SYS + 0x10, g);
    let drawable = match layout_gen {
        Gen::Legacy => parse_ydr(&m.res(VERSION_YDR_LEGACY)),
        Gen::Enhanced => parse_ydr(&m.res(VERSION_YDR_ENHANCED)),
        Gen::Rdr2 => parse_ydr_rdr2(&m.res(VERSION_YDR_ENHANCED)),
    };
    drawable.unwrap().shaders.remove(0)
}

#[test]
fn the_dirt_of_both_gta5s_says_which_channel_of_its_picture_is_its_shape() {
    for layout_gen in [Gen::Legacy, Gen::Enhanced] {
        for mask in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.25, 0.25]] {
            let dirt = decal_shader(layout_gen, "decal_dirt", Some(mask));
            assert_eq!(dirt.decal, Some(MaskDecal::Dirt(mask)), "{layout_gen:?}");
            assert_eq!(dirt.base_texture(), Some("shadows_ao"), "where its shape is");
        }
        let odd = decal_shader(layout_gen, "decal_dirt", Some([f32::NAN, -1.0, 7.0]));
        assert_eq!(odd.decal, Some(MaskDecal::Dirt([0.0, 0.0, 1.0])), "{layout_gen:?}");
        let without = decal_shader(layout_gen, "decal_dirt", None);
        assert_eq!(without.decal, Some(MaskDecal::Dirt([1.0, 0.0, 0.0])), "{layout_gen:?}");
    }
}

#[test]
fn gta5s_decals_of_gloss_and_far_shadows_are_no_colours_either() {
    for layout_gen in [Gen::Legacy, Gen::Enhanced] {
        let gloss = decal_shader(layout_gen, "decal_spec_only", None);
        assert_eq!((gloss.decal, gloss.base_texture()), (Some(MaskDecal::Gloss), None));
        assert!(gloss.only_changes_light());
        let shadow = decal_shader(layout_gen, "decal_shadow_only", None);
        assert_eq!((shadow.decal, shadow.base_texture()), (Some(MaskDecal::FarShadow), Some("shadows_ao")));
        assert!(!shadow.only_changes_light());
        let paint = decal_shader(layout_gen, "decal", Some([1.0, 0.0, 0.0]));
        assert_eq!((paint.decal, paint.base_texture()), (None, Some("shadows_ao")), "told by the shader");
    }
}

#[test]
fn rdr2s_shaders_of_the_same_names_keep_their_colours() {
    for name in ["decal_dirt", "decal_spec_only", "decal_shadow_only"] {
        let shader = decal_shader(Gen::Rdr2, name, Some([1.0, 0.0, 0.0]));
        assert_eq!((shader.decal, shader.base_texture()), (None, Some("shadows_ao")), "{name}");
        assert!(!shader.only_changes_light());
    }
}

#[test]
fn dirt_is_as_opaque_as_the_channels_its_mask_names() {
    let opacity = MaskDecal::dirt_opacity;
    let picture = [0.5, 0.25, 1.0];
    assert_eq!(opacity([1.0, 0.0, 0.0], picture), 0.5);
    assert_eq!(opacity([0.0, 1.0, 0.0], picture), 0.25);
    assert_eq!(opacity([0.5, 0.0, 0.0], picture), 0.25, "fainter");
    assert_eq!(opacity([1.0, 0.0, 1.0], picture), 1.0, "no more than wholly");
}

#[test]
fn cliffs_show_only_where_they_have_coordinates() {
    let land = |hash: u32, uvs1: Vec<[f32; 2]>| {
        let mesh = Mesh { positions: vec![[0.0; 3]; 3], uvs1, ..Mesh::default() };
        let shader = Shader { name_hash: hash, ..Shader::default() };
        let mut d = Drawable { meshes: vec![mesh], shaders: vec![shader], ..Drawable::default() };
        keep_cliffs_to_the_steep(&mut d);
        d.meshes.remove(0).shading.iter().map(|s| s[3]).collect::<Vec<_>>()
    };
    let uvs = vec![[0.0, 1.0], [0.4, 0.6], [0.0, 0.5]];
    assert_eq!(land(0x3187_3a26, uvs.clone()), [0, 255, 255]);
    assert!(land(0x3187_3a26, Vec::new()).is_empty());
    assert!(land(1, uvs).is_empty(), "other shaders");
}

#[test]
fn dirt_shows_as_much_as_the_vertices_say() {
    let of = |params: &[u32]| {
        let colors = vec![[1.0, 1.0, 0.5, 0.0], [1.0, 1.0, 0.5, 0.2], [1.0; 4]];
        let mesh = Mesh { positions: vec![[0.0; 3]; 3], colors, ..Mesh::default() };
        let mut shader = Shader::default();
        params.iter().for_each(|p| shader.add_sampler(*p, "dirt".into()));
        let mut d = Drawable { meshes: vec![mesh], shaders: vec![shader], ..Drawable::default() };
        fade_dirt(&mut d);
        d.meshes.remove(0).shading.iter().map(|s| s[3]).collect::<Vec<_>>()
    };
    assert_eq!(of(&[param::DIFFUSE_TEX2]), [0, 51, 255]);
    assert!(of(&[param::DIFFUSE_TEX]).is_empty());
}

#[test]
fn the_worn_layer_of_rdr2_is_kept_but_not_shown_over_the_first() {
    let mut shader = Shader::default();
    shader.add_sampler(param::LYR0_DIFFUSE_TEX, "wood".into());
    shader.add_sampler(param::WORN_LAYER_TEX, "rot".into());
    assert_eq!((shader.base_texture(), shader.overlay_texture()), (Some("wood"), None));
    assert_eq!(shader.textures, ["wood", "rot"], "lists and exports still name it");
    let mut alone = Shader::default();
    alone.add_sampler(param::WORN_LAYER_TEX, "rot".into());
    alone.add_sampler(param::MATERIAL_B[0], "rough_mb".into());
    assert_eq!(alone.base_texture(), None);
}

#[test]
fn a_worn_layer_and_the_dirt_of_vehicles_are_hidden_but_not_the_cliffs_far_off() {
    let joaat = rage_core::hash::joaat;
    let hides = |shader: &str, param| hides_layer(joaat(shader), param, false);
    assert!(hides("standard_weapon_2lyr", param::LAYER_1_TEX) && hides("standard_vehicle", param::DIFFUSE_TEX2));
    assert!(!hides("standard_dirt", param::DIFFUSE_TEX2) && !hides("standard_vehicle", param::DIFFUSE_TEX));
    assert!(!hides("terrain_lod_2lyr_grass_wetness", param::LAYER_1_TEX));
    assert!(!hides_layer(joaat("standard_2lyr"), param::LAYER_1_TEX, true), "one the vertices mix shows");
    assert!(mixes_layers([param::LAYER_1_TEX, param::TINT_PALETTE_TEX].into_iter()));
    assert!(!mixes_layers([param::LAYER_1_TEX, param::VEH_TINT_PALETTE_TEX].into_iter()), "not on vehicles");
}

#[test]
fn the_second_vertex_colour_mixes_the_second_layer_in() {
    let of = |softness, layer_weights: Vec<[f32; 4]>| {
        let mesh = Mesh { positions: vec![[0.0; 3]; 3], layer_weights, ..Mesh::default() };
        let shaders = vec![Shader { softness, ..Shader::default() }];
        let mut d = Drawable { meshes: vec![mesh], shaders, ..Drawable::default() };
        mix_second_layer(&mut d);
        d.meshes.remove(0).shading.iter().map(|s| s[3]).collect::<Vec<_>>()
    };
    let red = || [0.0, 0.4, 1.0].map(|r| [r, 1.0, 1.0, 1.0]).to_vec();
    assert_eq!(of(Some(1.0), red()), [0, 153, 255]);
    assert_eq!(of(Some(0.5), red()), [0, 70, 255], "less soft, it starts later");
    assert_eq!(of(Some(1.0), Vec::new()), [0; 3]);
    assert!(of(None, red()).is_empty());
}

/// A shader of RDR2 with a picture of its surface and these numbers, in the pass `bucket`.
fn rdr2_shader(name: &str, picture: u32, numbers: &[(u32, f32)], bucket: u8) -> Shader {
    let mut m = Mem::new();
    let surface = texture(&mut m, "surface");
    let values = m.alloc(0x40);
    m.f32s(values, &numbers.iter().map(|(_, v)| *v).collect::<Vec<_>>());
    let mut params = vec![(picture, 0)];
    params.extend(numbers.iter().enumerate().map(|(i, (hash, _))| (*hash, 3 | (i as u32 * 4) << 8 | 4 << 20)));
    let s = sga_shader(&mut m, rage_core::hash::joaat(name), &[surface], 1, &params);
    let buffers = m.alloc(8);
    m.ptr(buffers, values);
    m.ptr(s + 0x08, buffers);
    m.u8(s + 0x39, bucket);
    let g = group(&mut m, &[s]);
    m.ptr(SYS + 0x10, g);
    parse_ydr_rdr2(&m.res(VERSION_YDR_ENHANCED)).unwrap().shaders.remove(0)
}

#[test]
fn rdr2s_shaders_say_how_the_picture_of_their_surface_is_read() {
    let [of_all, of_layers] = param::CAVITY;
    let ped = rdr2_shader(
        "ped_standard",
        param::SPECULAR_TEX,
        &[(of_all, 0.05), (param::FRESNEL, 0.5), (param::ROUGHNESS_BY_COLOUR, 1.0)],
        0,
    );
    let expected = Surface { channels: Channels::Ped, cavity: 0.05, fresnel: 0.5, by_colour: 1.0, clear: false };
    assert_eq!((ped.shine, ped.specular_texture()), (Some(Shine::of(expected)), Some("surface")));
    // Weapons have the picture under another name, and their hollows are as dark as it says.
    let gun = rdr2_shader("standard_weapon_2lyr", param::MATERIAL[1], &[(of_layers, 1.0)], 0);
    let expected = Surface { channels: Channels::Other, cavity: 1.0, fresnel: 0.0, by_colour: 0.0, clear: false };
    assert_eq!((gun.shine, gun.specular_texture()), (Some(Shine::of(expected)), Some("surface")));
    // Horses' are laid out like peds'; skin mirrors less than the rest, and without a cavity number no hollow is dark.
    let horse = rdr2_shader("horse_standard", param::SPECULAR_TEX, &[(of_all, 0.0), (param::FRESNEL, -0.25)], 0);
    let expected = Surface { channels: Channels::Ped, cavity: 0.0, fresnel: -0.25, by_colour: 0.0, clear: false };
    assert_eq!(horse.shine, Some(Shine::of(expected)));
    let glass = rdr2_shader("standard_glass", param::SPECULAR_TEX, &[(of_all, 0.0)], 1);
    let expected = Surface { channels: Channels::Other, cavity: 0.0, fresnel: 0.0, by_colour: 0.0, clear: true };
    assert_eq!(glass.shine, Some(Shine::of(expected)));
    // An older shader, and one without a picture.
    assert_eq!(rdr2_shader("normal_spec", param::SPECULAR_TEX, &[], 0).shine, None);
    assert_eq!(rdr2_shader("standard", param::DIFFUSE_TEX, &[(of_all, 0.05)], 0).shine, None);
}

#[test]
fn what_rdr2_draws_in_the_solid_pass_has_no_holes() {
    let solid = |bucket| rdr2_shader("ped_standard", param::DIFFUSE_TEX, &[], bucket).is_solid();
    assert_eq!([0, 0x80, 1, 3].map(solid), [true, true, false, false]);
}
