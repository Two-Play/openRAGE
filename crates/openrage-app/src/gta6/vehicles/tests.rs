use rage_formats::drawable::Bone;

use super::*;

const PLAIN: &str = "0011223344556677";

fn shader(name_hash: u32, finish: &str) -> Shader {
    Shader {
        name_hash,
        samplers: vec![(param::DIFFUSE_TEX, NO_COLOUR.into()), (FINISH, finish.into())],
        ..Shader::default()
    }
}

/// A triangle for each of the parts, all with the shader `at`.
fn mesh(parts: &[u8], at: u16) -> Mesh {
    let n = parts.len() * 3;
    Mesh {
        positions: vec![[0.0; 3]; n],
        shading: parts.iter().flat_map(|part| [[255, 0, *part, 0]; 3]).collect(),
        indices: (0..n as u32).collect(),
        shader: at,
        ..Mesh::default()
    }
}

/// The surface of each mesh and the parts its triangles belong to.
fn surfaces(d: &Drawable) -> Vec<(Option<Surface>, Vec<u8>)> {
    let parts = |m: &Mesh| m.indices.as_chunks::<3>().0.iter().map(|t| part_of(m, t[0]).unwrap()).collect();
    d.meshes.iter().map(|m| (Surface::of(&d.shaders[usize::from(m.shader)]), parts(m))).collect()
}

#[test]
fn surfaces_are_told_by_their_shader_and_its_finish() {
    assert_eq!(Surface::of(&shader(1, PAINTED)), Some(Surface::Paint));
    assert_eq!(Surface::of(&shader(1, PLAIN)), Some(Surface::Trim));
    assert_eq!(Surface::of(&shader(rage_formats::shaders::GTA6_LIGHTS, PAINTED)), Some(Surface::Light));
    assert_eq!(Surface::of(&shader(RIM, PLAIN)), Some(Surface::Rim));
    assert_eq!(Surface::of(&shader(rage_formats::shaders::GTA6_VEHICLE_GLASS, PLAIN)), Some(Surface::Glass));
    let with_picture =
        Shader { samplers: vec![(param::DIFFUSE_TEX, "decal".into()), (FINISH, PAINTED.into())], ..Shader::default() };
    assert_eq!(Surface::of(&with_picture), None, "has colours of its own");
    assert_eq!(Surface::of(&Shader::default()), None);
}

#[test]
fn the_number_of_the_part_shades_nothing() {
    let glass = rage_formats::shaders::GTA6_VEHICLE_GLASS;
    let mut one = mesh(&[7], 0);
    one.shading = vec![[9, 8, 7, 35]; 3];
    let mut d = [(
        "car".to_owned(),
        Drawable {
            meshes: vec![one.clone(), Mesh { shader: 1, ..one }],
            shaders: vec![shader(1, PAINTED), shader(glass, PLAIN)],
            ..Drawable::default()
        },
    )];
    settle(&mut d);
    assert_eq!(d[0].1.meshes[0].shading, [[255, 0, 35, 0]; 3], "paint: nothing lies over it");
    assert_eq!(d[0].1.meshes[1].shading, [[255, 0, 35, 255]; 3], "glass: laid over what is behind");
    d[0].1.meshes[0].shading.clear();
    settle(&mut d);
    assert_eq!(d[0].1.meshes[0].shading, [[255, 0, 255, 0]; 3], "without shading: belongs to no part");
    assert!(is_vehicle("levels.rpf/levels/Americas/Vehicles/vehicles_vans.rpf/burrito.#ft"));
    assert!(!is_vehicle("levels.rpf/levels/americas/props/bin.#dr"));
}

#[test]
fn a_wreck_is_told_from_a_ship_by_its_shaders() {
    let model = |shaders| [("van".to_owned(), Drawable { shaders, ..Drawable::default() })];
    let ship = || Shader { samplers: vec![(param::DIFFUSE_TEX, "planks".into())], ..Shader::default() };
    let van = model(vec![shader(1, PAINTED), shader(1, PLAIN), ship()]);
    assert!(is_wreck("levels.rpf/levels/americas/props/Vehicles_static/am_scrap.rpf/van.#ft", &van));
    assert!(!is_wreck("levels.rpf/levels/americas/props/am_bins.rpf/van.#ft", &van));
    let hull = model(vec![shader(1, PAINTED), ship(), ship()]);
    assert!(!is_wreck("levels.rpf/levels/americas/props/vehicles_static/am_boats.rpf/hull.#dr", &hull));
}

#[test]
fn wheels_and_trim_of_a_coarse_model_are_not_painted() {
    let shaders = vec![shader(1, PAINTED), shader(1, PLAIN)];
    let mut d =
        Drawable { meshes: vec![mesh(&[0, WHEELS, TRIM, 4], 0), mesh(&[0], 1)], shaders, ..Drawable::default() };
    unpaint(&mut d);
    let trim = Some(Surface::Trim);
    assert_eq!(surfaces(&d), [(Some(Surface::Paint), vec![0, 4]), (trim, vec![WHEELS, TRIM]), (trim, vec![0])]);
    let wheels = only_wheels(d).unwrap();
    assert_eq!(surfaces(&wheels), [(trim, vec![WHEELS])]);
    let none = Drawable { meshes: vec![mesh(&[0], 0)], shaders: vec![shader(1, PAINTED)], ..Drawable::default() };
    assert!(only_wheels(none).is_none());
}

#[test]
fn a_model_without_paint_gets_it_on_its_panels() {
    let mut d =
        Drawable { meshes: vec![mesh(&[0, 100, 4], 0)], shaders: vec![shader(1, PLAIN)], ..Drawable::default() };
    paint_panels(&mut d, true);
    assert_eq!(surfaces(&d), [(Some(Surface::Trim), vec![100]), (Some(Surface::Paint), vec![0, 4])]);
    let painted = surfaces(&d);
    paint_panels(&mut d, true);
    assert_eq!(surfaces(&d), painted, "one that has paint stays as it is");
}

#[test]
fn a_model_with_hardly_any_paint_gets_it_too() {
    // A painted roof of 0.5 m² and a plain body of that size times `plain`.
    let car = |plain: f32| {
        let mut meshes = vec![mesh(&[4], 0), mesh(&[0], 1)];
        meshes[0].positions = vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        meshes[1].positions = vec![[0.0; 3], [plain, 0.0, 0.0], [0.0, 0.0, 1.0]];
        let shaders = vec![shader(1, PAINTED), shader(1, PLAIN)];
        let mut d = Drawable { meshes, shaders, ..Drawable::default() };
        paint_panels(&mut d, true);
        surfaces(&d)[1].0
    };
    assert_eq!(car(3.0), Some(Surface::Trim), "a quarter is painted");
    assert_eq!(car(9.0), Some(Surface::Paint), "a tenth");
}

#[test]
fn a_door_of_a_car_that_lacks_paint_gets_it_but_no_bumper_or_roof() {
    let painted = |car: bool| {
        let mut meshes = vec![mesh(&[0, 3, 5, 61], 0), mesh(&[1, 2, 4, 60, 61], 1)];
        for m in &mut meshes {
            m.positions = [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].repeat(m.positions.len() / 3);
        }
        let shaders = vec![shader(1, PAINTED), shader(1, PLAIN)];
        let mut d = Drawable { meshes, shaders, ..Drawable::default() };
        paint_panels(&mut d, car);
        let of = surfaces(&d).into_iter().filter(|(s, _)| *s == Some(Surface::Paint));
        of.flat_map(|(_, parts)| parts).collect::<Vec<_>>()
    };
    assert_eq!(painted(true), [0, 3, 5, 61, 1, 60], "half of the other door is painted: its lining stays");
    assert_eq!(painted(false), [0, 3, 5, 61]);
    assert!(is_car("a/vehicles_cars_suv.rpf/x.#ft") && is_car("a/vehicles_Vans.rpf/x.#ft"));
    assert!(!is_car("a/vehicles_boats_small.rpf/x.#ft"));
}

#[test]
fn meshes_that_do_not_fit_are_left_alone() {
    let mut odd = mesh(&[WHEELS], 0);
    odd.shading.pop();
    let mut far = mesh(&[WHEELS], 0);
    far.indices[2] = 99;
    let mut d = Drawable { meshes: vec![odd, far], shaders: vec![shader(1, PAINTED)], ..Drawable::default() };
    unpaint(&mut d);
    assert_eq!((d.meshes.len(), d.shaders.len()), (2, 1));
}

#[test]
fn only_the_bones_wheels_turn_on_count() {
    for name in ["wheel_lf", "wheel_RR", "wheel_lm1", "wheel_rm12", "wheel_lr_inr"] {
        assert!(is_wheel_bone(name), "{name}");
    }
    for name in ["wheel_turn_lf", "wheel_lf_drive", "wheel_", "wheel_l", "door_lf", "wheelie"] {
        assert!(!is_wheel_bone(name), "{name}");
    }
}

fn bone(name: &str, translation: [f32; 3]) -> Bone {
    Bone { name: name.into(), parent: -1, translation, rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], tag: 0 }
}

#[test]
fn wheels_are_as_large_as_the_simple_ones_of_the_coarse_model() {
    let bones = vec![bone("chassis", [0.0; 3]), bone("wheel_lf", [-1.0, 2.0, 0.3]), bone("wheel_rf", [1.0, 2.0, 0.3])];
    let mut coarse = Drawable { meshes: vec![mesh(&[WHEELS, 0, WHEELS], 0)], ..Drawable::default() };
    let points = &mut coarse.meshes[0].positions;
    points[..3].copy_from_slice(&[[-1.1, 2.0, 0.7], [-0.9, 2.4, 0.3], [-1.0, 2.0, -0.1]]);
    points[3..6].fill([5.0, 5.0, 5.0]);
    // The spare wheel, under the boot.
    points[6..].copy_from_slice(&[[-0.3, 1.0, 0.5], [-0.3, 0.6, 0.5], [-0.1, 1.0, 0.4]]);
    let found = wheels(&coarse, &Skeleton { bones });
    let [wheel] = found.as_slice() else { panic!("the right one has no simple wheel: {found:?}") };
    assert_eq!(wheel.bone, 1);
    assert!((wheel.radius - 0.4).abs() < 1e-5 && (wheel.half - 0.1).abs() < 1e-5, "{wheel:?}");
}

#[test]
fn a_wheel_is_scaled_to_size_and_turned_around_on_the_right() {
    let wheel = Wheel { bone: 0, radius: 0.4, half: 0.1 };
    let at = math::from_trs([3.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], [1.0; 3]);
    let edge = |name| math::transform_point(&placed(&at, name, &wheel, (0.8, 0.2)), [0.2, 0.0, 0.8]);
    let near = |a: [f32; 3], b: [f32; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-5);
    assert!(near(edge("wheel_lf"), [3.1, 0.0, 0.4]), "{:?}", edge("wheel_lf"));
    assert!(near(edge("Wheel_RF"), [2.9, 0.0, 0.4]), "{:?}", edge("Wheel_RF"));
}

#[test]
fn every_kind_on_wheels_has_rims_and_boats_have_none() {
    for kind in ["cars_compact", "cars_muscle", "cars_suv", "motorbikes", "quads", "trucks", "farm", "vans"] {
        assert!(fitting(&format!("vehicles_{kind}.rpf")).is_some_and(|f| !f.rims.is_empty()), "{kind}");
    }
    assert!(fitting("vehicles_boats.rpf").is_none() && fitting("props.rpf").is_none());
    assert_eq!(finest("a/akane.#ft").as_deref(), Some("a/akane_hi.#ft"));
}

#[test]
fn the_body_has_no_picture_of_a_colour_but_wood() {
    let named = |base: &str| {
        let mut one = shader(BODY[0], PAINTED);
        one.samplers[0].1 = base.into();
        let mut d = [("car".to_owned(), Drawable { shaders: vec![one], ..Drawable::default() })];
        settle(&mut d);
        d[0].1.shaders.remove(0)
    };
    let grey = named("52962118499c09c2");
    assert_eq!((grey.base_texture(), Surface::of(&grey)), (Some(NO_COLOUR), Some(Surface::Paint)));
    assert_eq!(named(PICTURES[0]).base_texture(), Some(PICTURES[0]));
}

#[test]
fn wheel_arches_and_the_underside_are_no_panels() {
    assert!([0, 1, 4, 60, 64, 78].into_iter().all(is_panel));
    assert!(![6, 7, 9, 38, WHEELS, 46, TRIM, 255].into_iter().any(is_panel));
}

#[test]
fn a_normal_map_is_no_colour() {
    let mut flat = shader(1, PAINTED);
    flat.samplers[0].1 = NORMALS[0].into();
    flat.samplers.push((param::BUMP_TEX, NORMALS[0].into()));
    let mut d = [("car".to_owned(), Drawable { shaders: vec![flat], ..Drawable::default() })];
    settle(&mut d);
    let shader = &d[0].1.shaders[0];
    assert_eq!(Surface::of(shader), Some(Surface::Paint));
    assert_eq!(shader.sampler(param::BUMP_TEX), Some(NORMALS[0]), "stays where it belongs");
}

#[test]
fn a_fitted_part_lies_where_its_bone_is() {
    let mesh = Mesh { positions: vec![[1.0, 0.0, 0.0]], normals: vec![[1.0, 0.0, 0.0]], ..Mesh::default() };
    // Turned a quarter around z and moved back.
    let mut bone = math::IDENTITY;
    (bone[0], bone[1], bone[4], bone[5], bone[13]) = (0.0, 1.0, -1.0, 0.0, -3.0);
    let bed = seated(Drawable { meshes: vec![mesh], ..Drawable::default() }, &bone);
    let mesh = &bed.meshes[0];
    assert_eq!(mesh.positions, [[0.0, -2.0, 0.0]]);
    assert_eq!(mesh.normals, [[0.0, 1.0, 0.0]]);
}

#[test]
fn a_shader_that_names_its_normal_map_as_its_colour_has_none() {
    let named = |colour: &str, normals: &str| Shader {
        samplers: vec![
            (param::DIFFUSE_TEX, colour.to_owned()),
            (NORMAL_MAPS[0], normals.to_owned()),
            (FINISH, PAINTED.to_owned()),
        ],
        ..Shader::default()
    };
    let grille = Shader { name_hash: GRILLE, ..named("holes", "holes") };
    let shaders = vec![named("bumps", "bumps"), named("picture", "bumps"), named(PICTURES[0], PICTURES[0]), grille];
    let mut d = [("wheel".to_owned(), Drawable { shaders, ..Drawable::default() })];
    settle(&mut d);
    let found: Vec<_> = d[0].1.shaders.iter().map(|s| s.base_texture().unwrap()).collect();
    assert_eq!(found, [NO_COLOUR, "picture", PICTURES[0], "holes"]);
}
