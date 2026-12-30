use super::super::*;
use super::support::*;

fn shade_and_palette() -> Vec<Texture> {
    vec![texture("shade", 1, 1, vec![0, 255, 0, 255]), texture("vpal", 3, 2, vehicle_palette())]
}

fn variations(slots: &[(u8, u8)]) -> Variations {
    HashMap::from([("wagon".to_owned(), Vehicle { coats: vec![coat(slots)], liveries: Vec::new() })])
}

fn run(
    variations: &Variations,
    meshes: Vec<Mesh>,
    textures: Vec<Texture>,
) -> (Drawable, Vec<(String, TextureDictionary)>) {
    let d = drawable(meshes, vec![vehicle_shader()], textures);
    let mut drawables = vec![("wagon".to_owned(), d)];
    let mut external = Vec::new();
    apply((variations, &Default::default()), "Wagon", &mut drawables, &mut external, closed());
    (drawables.remove(0).1, external)
}

#[test]
fn a_vehicles_shade_is_baked_with_the_colours_of_its_slot() {
    let (d, external) = run(&variations(&[(0, 1)]), vec![mesh_with_slots(&[0])], shade_and_palette());
    assert_eq!(d.meshes.len(), 1);
    assert!(d.meshes[0].colors.is_empty(), "the vertex colours held the slot");
    assert_eq!(d.shaders.len(), 1, "the shader with the palette is replaced by a copy");
    assert_eq!(d.shaders[0].sampler(param::LYR0_DIFFUSE_TEX), Some("shade+vpal#0_1"));
    assert_eq!(d.shaders[0].sampler(param::VEH_TINT_PALETTE_TEX), Some("vpal"));
    assert_eq!(external.len(), 1);
    assert_eq!(external[0].0, "palettes (baked)");
    let baked = &external[0].1.textures;
    assert_eq!(baked.len(), 1);
    assert_eq!(baked[0].name, "shade+vpal#0_1");
    assert_eq!(baked[0].data, [200, 0, 0, 255]);
    assert_eq!((baked[0].width, baked[0].height, baked[0].format), (1, 1, Format::R8G8B8A8_UNORM));
}

#[test]
fn a_mesh_with_several_slots_is_split_into_one_mesh_per_slot() {
    let (d, external) = run(&variations(&[(0, 1), (1, 0)]), vec![mesh_with_slots(&[1, 0, 1])], shade_and_palette());
    assert_eq!(d.meshes.len(), 2);
    assert_eq!(d.meshes.iter().map(|m| m.indices.len()).collect::<Vec<_>>(), [3, 6], "slot 0 first, as it sorts");
    assert_ne!(d.meshes[0].shader, d.meshes[1].shader);
    let names: Vec<_> = external[0].1.textures.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["shade+vpal#0_1", "shade+vpal#1_0"]);
    assert_eq!(external[0].1.textures[1].data, [0, 0, 90, 255], "paint row 1 at the end of the ramp");
}

#[test]
fn slots_with_the_same_colours_share_one_texture_and_one_shader() {
    let (d, external) = run(&variations(&[(0, 1), (0, 1)]), vec![mesh_with_slots(&[0, 1])], shade_and_palette());
    assert_eq!(d.meshes.len(), 2);
    assert_eq!(d.meshes[0].shader, d.meshes[1].shader);
    assert_eq!(external[0].1.textures.len(), 1);
    assert_eq!(d.shaders.len(), 1);
}

#[test]
fn a_slot_the_vehicle_does_not_have_gets_the_first_rows() {
    let (d, external) = run(&variations(&[(1, 1)]), vec![mesh_with_slots(&[3])], shade_and_palette());
    assert_eq!(d.shaders[0].sampler(param::LYR0_DIFFUSE_TEX), Some("shade+vpal#0_0"));
    assert_eq!(external[0].1.textures[0].data, [200, 0, 0, 255], "never the control map itself");
}

#[test]
fn missing_textures_leave_the_mesh_alone() {
    let (d, external) =
        run(&variations(&[(0, 1)]), vec![mesh_with_slots(&[0])], vec![texture("shade", 1, 1, vec![0; 4])]);
    assert_eq!(d.meshes[0].shader, 0);
    assert!(external.is_empty());
}

#[test]
fn textures_may_come_from_next_to_the_model() {
    let d = drawable(vec![mesh_with_slots(&[0])], vec![vehicle_shader()], Vec::new());
    let mut drawables = vec![("wagon".to_owned(), Drawable { textures: None, ..d })];
    let mut external = vec![("wagon.ytd".to_owned(), dictionary(shade_and_palette()))];
    apply((&variations(&[(0, 1)]), &Default::default()), "wagon", &mut drawables, &mut external, closed());
    assert_eq!(external.len(), 2);
    assert_eq!(external[1].1.textures[0].data, [200, 0, 0, 255]);
}

#[test]
fn a_vehicle_the_files_do_not_name_is_painted_too() {
    let (d, external) = run(&HashMap::new(), vec![mesh_with_slots(&[0])], shade_and_palette());
    assert_ne!(d.shaders[0].sampler(param::LYR0_DIFFUSE_TEX), Some("shade"));
    assert_eq!(external.len(), 1);
}

#[test]
fn a_mesh_without_vertex_colours_is_in_the_first_slot() {
    let mut mesh = mesh_with_slots(&[0, 1]);
    mesh.colors.clear();
    let (d, _) = run(&variations(&[(1, 1), (0, 0)]), vec![mesh], shade_and_palette());
    assert_eq!(d.meshes.len(), 1);
    assert_eq!(d.shaders[0].sampler(param::LYR0_DIFFUSE_TEX), Some("shade+vpal#1_1"));
}

#[test]
fn a_mesh_on_a_shader_without_a_palette_is_not_touched() {
    let plain = shader(&[(param::DIFFUSE_TEX, "plain")]);
    let mesh = Mesh { shader: 1, ..mesh_with_slots(&[0, 1]) };
    let d = drawable(vec![mesh_with_slots(&[0]), mesh], vec![vehicle_shader(), plain], shade_and_palette());
    let mut drawables = vec![("wagon".to_owned(), d)];
    let mut external = Vec::new();
    apply((&variations(&[(0, 1)]), &Default::default()), "wagon", &mut drawables, &mut external, closed());
    let d = &drawables[0].1;
    assert_eq!(d.meshes.len(), 2);
    assert_eq!(d.meshes[1].colors.len(), 6, "colours of an unpainted shader are real colours");
}

#[test]
fn a_drawable_without_palette_shaders_is_left_as_it_is() {
    let d = drawable(vec![mesh_with_slots(&[0])], vec![shader(&[(param::DIFFUSE_TEX, "plain")])], Vec::new());
    let mut drawables = vec![("x".to_owned(), d)];
    let mut external = Vec::new();
    apply((&HashMap::new(), &Default::default()), "x", &mut drawables, &mut external, closed());
    assert!(external.is_empty());
    assert_eq!(drawables[0].1.meshes[0].colors.len(), 3);
}

/// A prop of one triangle per slot whose palette is red, green, half blue and has no fourth colour.
fn tinted(shader: Shader, slots: &[u8], more: Vec<Texture>) -> (Drawable, Vec<(String, TextureDictionary)>) {
    let row = [[255, 0, 0, 255], [0, 255, 0, 255], [255, 255, 128, 255], [255, 255, 255, 255]].concat();
    let mut textures = vec![texture("thing_pal", 4, 1, row), texture("wood", 1, 1, vec![100, 100, 100, 255])];
    textures.extend(more);
    let mut drawables = vec![("thing".to_owned(), drawable(vec![mesh_with_slots(slots)], vec![shader], textures))];
    let mut external = Vec::new();
    assert!(
        apply((&HashMap::new(), &Default::default()), "thing", &mut drawables, &mut external, closed()).is_none(),
        "no coats to choose"
    );
    (drawables.remove(0).1, external)
}

fn wood(more: &[(u32, &str)]) -> Shader {
    shader(&[&[(param::DIFFUSE_TEX, "wood"), (param::TINT_PALETTE_TEX, "thing_pal")], more].concat())
}

#[test]
fn a_tint_palette_colours_the_vertices_and_the_textures_stay_the_files() {
    let (d, external) = tinted(wood(&[]), &[0, 64, 128, 255], Vec::new());
    let tints: Vec<[u8; 4]> = d.meshes[0].tints.iter().step_by(3).copied().collect();
    assert_eq!(tints, [[255, 0, 0, 255], [0, 255, 0, 255], [255, 255, 128, 255], [255, 255, 255, 255]]);
    assert_eq!((d.meshes.len(), d.shaders[0].base_texture()), (1, Some("wood")));
    assert!(external.is_empty() && d.meshes[0].colors.len() == 12, "nothing else changes");
}

#[test]
fn the_shader_says_how_much_of_the_palette_shows() {
    let mut half = wood(&[]);
    half.tinting.amount = 0.5;
    assert_eq!(tinted(half.clone(), &[0], Vec::new()).0.meshes[0].tints[0], [255, 128, 128, 255]);
    let leaves = Shader { name_hash: rage_core::hash::joaat("trees_standard_frag"), ..wood(&[]) };
    assert!(tinted(leaves, &[0], Vec::new()).0.meshes[0].tints.is_empty(), "leaves have none");
    half.tinting.amount = 0.0;
    assert!(tinted(half, &[0], Vec::new()).0.meshes[0].tints.is_empty());
}

#[test]
fn a_masked_palette_colours_a_copy_that_lies_over_the_picture() {
    let mut masked = wood(&[(param::MATERIAL_B[0], "mask")]);
    let mask = || vec![texture("mask", 2, 1, vec![0, 0, 0, 0, 0, 0, 0, 255])];
    assert!(tinted(masked.clone(), &[0], mask()).1.is_empty(), "the shader has to ask for it");
    masked.tinting.masked = true;
    let (d, external) = tinted(masked.clone(), &[0], mask());
    assert_eq!(d.shaders[0].overlay_texture(), Some("wood+mask"));
    assert_eq!(external[0].1.textures[0].data, [100, 100, 100, 0]);
    assert_eq!(d.meshes[0].tints[0], [255, 0, 0, 0], "of the overlay");
    // With dirt lying over it already: evenly, as much as the mask on average.
    masked.samplers.push((param::DIFFUSE_TEX2, "dirt".into()));
    let (d, external) = tinted(masked, &[0], mask());
    assert!(external.is_empty());
    assert_eq!(d.meshes[0].tints[0], [255, 128, 128, 255]);
}

#[test]
fn the_debug_palette_and_a_missing_one_tint_nothing() {
    for palette in ["Generic_Skinned_Pal", "elsewhere"] {
        let shader = shader(&[(param::DIFFUSE_TEX, "wood"), (param::TINT_PALETTE_TEX, palette)]);
        let debug = texture("generic_skinned_pal", 1, 1, vec![255, 0, 0, 255]);
        assert!(tinted(shader, &[0], vec![debug]).0.meshes[0].tints.is_empty());
    }
}

#[test]
fn a_second_layer_that_is_tinted_too_says_so() {
    let mut both = wood(&[]);
    both.tinting.second = true;
    assert_eq!(tinted(both, &[0], Vec::new()).0.meshes[0].tints[0], [255, 0, 0, 128]);
}

#[test]
fn a_weapons_wood_has_the_colours_of_its_palette_and_its_metal_is_steel() {
    let grip = |base| shader(&[(param::LYR0_DIFFUSE_TEX, base), (param::ALBEDO_PALETTE_TEX, "woods")]);
    let mut meshes = vec![mesh_with_slots(&[0]), mesh_with_slots(&[0]), mesh_with_slots(&[0])];
    (0..3).for_each(|i| meshes[i].shader = i as u16);
    let textures = vec![
        texture("w_grip_tintControl", 2, 1, vec![9, 0, 9, 7, 0, 255, 0, 255]),
        texture("woods", 2, 2, [[80, 40, 20, 255], [160, 90, 50, 255], [0; 4], [0; 4]].concat()),
        texture("w_scope_ab", 1, 1, vec![1, 2, 3, 255]),
        texture("w_wrap_ab", 1, 1, vec![0, 200, 9, 255]),
    ];
    let d = drawable(
        meshes,
        vec![grip("w_grip_tintControl"), grip("w_blank_ab"), grip("w_scope_ab"), grip("w_wrap_ab")],
        textures,
    );
    let (mut drawables, mut external) = (vec![("w".to_owned(), d)], Vec::new());
    apply((&HashMap::new(), &Default::default()), "w", &mut drawables, &mut external, closed());
    let d = &drawables[0].1;
    assert_eq!(d.shaders[0].base_texture(), Some("w_grip_tintControl+woods"));
    assert_eq!(external[0].1.textures[0].data, [80, 40, 20, 7, 160, 90, 50, 255], "the first row");
    let metal = &d.meshes[1].tints;
    assert!(metal.len() == 3 && metal[0][0] < 160 && metal[0][3] == 255);
    assert_eq!((d.shaders[2].base_texture(), d.meshes[2].tints.len()), (Some("w_scope_ab"), 0), "a picture stays");
    assert_eq!(d.shaders[3].base_texture(), Some("w_wrap_ab+woods"), "green alone is a shade under any name");
    let origin = d.shaders[0].origin.as_ref().unwrap();
    assert_eq!(origin.number, 0, "exports find the file's own name");
}

#[test]
fn a_dropped_weapons_metal_is_steel_without_a_palette() {
    let d = drawable(vec![mesh_with_slots(&[0])], vec![shader(&[(param::DIFFUSE_TEX, "w_blank_ab")])], Vec::new());
    let mut drawables = vec![("w_dis".to_owned(), d)];
    apply((&HashMap::new(), &Default::default()), "w_dis", &mut drawables, &mut Vec::new(), closed());
    assert!(drawables[0].1.meshes[0].tints[0][0] < 160);
}

type Drawables = Vec<(String, Drawable)>;

fn two_coats() -> (Coats, Drawables, Vec<(String, TextureDictionary)>) {
    let sign = |row| Livery { texture: rage_core::hash::joaat("sign"), dictionary: "signs".into(), rows: vec![row] };
    let vehicle = Vehicle {
        coats: vec![coat(&[(0, 0), (0, 0)]), Coat { livery: Some(1), ..coat(&[(0, 0), (1, 1)]) }],
        liveries: vec![sign(0), sign(1)],
    };
    let mut mesh = mesh_with_slots(&[0, 1]);
    mesh.uvs2 = vec![[0.25, 0.75]; 6];
    let d = drawable(vec![mesh], vec![vehicle_shader()], shade_and_palette());
    let (mut drawables, mut external) = (vec![("wagon".to_owned(), d)], Vec::new());
    let open: coats::Open =
        Arc::new(|name| (name == "signs").then(|| dictionary(vec![texture("sign", 1, 1, vec![255, 255, 8, 0])])));
    let all = HashMap::from([("wagon".to_owned(), vehicle)]);
    let coats = apply((&all, &Default::default()), "wagon_hi", &mut drawables, &mut external, open).unwrap();
    (coats, drawables, external)
}

#[test]
fn another_coat_changes_the_paint_and_puts_its_livery_on() {
    let (coats, mut drawables, mut external) = two_coats();
    assert_eq!(coats.names(), ["Colour 1", "Colour 2 (signs)"]);
    let shown = |d: &Drawable, param| -> Vec<Option<String>> {
        d.shaders.iter().map(|s| s.sampler(param).map(str::to_owned)).collect()
    };
    let first = shown(&drawables[0].1, param::LYR0_DIFFUSE_TEX);
    assert_eq!(first, [Some("shade+vpal#0_0".to_owned()), Some("shade+vpal#0_0".to_owned())]);
    assert_eq!(drawables[0].1.meshes[0].uvs1[0], [0.25, 0.75], "liveries lie on the third UV set");
    coats.wear(1, &mut drawables, &mut external);
    let d = &drawables[0].1;
    assert_eq!(shown(d, param::LYR0_DIFFUSE_TEX)[1].as_deref(), Some("shade+vpal#1_1"));
    assert_eq!(shown(d, param::DIFFUSE_TEX2), [Some("sign+2".to_owned()), Some("sign+2".to_owned())]);
    assert_eq!(external.len(), 1, "the pictures of the coat before are gone");
    let sign = external[0].1.textures.iter().find(|t| t.name == "sign+2").unwrap();
    assert_eq!(sign.data, [0, 0, 90, 255], "in the second livery's colours");
    coats.wear(0, &mut drawables, &mut external);
    assert_eq!(shown(&drawables[0].1, param::LYR0_DIFFUSE_TEX), first);
    assert_eq!(shown(&drawables[0].1, param::DIFFUSE_TEX2), [None, None]);
}

#[test]
fn exports_name_a_painted_shader_after_the_files() {
    let (d, _) = run(&variations(&[(0, 0), (1, 1)]), vec![mesh_with_slots(&[0, 1])], shade_and_palette());
    let origins: Vec<_> = d.shaders.iter().map(|s| s.origin.clone().unwrap()).collect();
    assert_eq!(origins.iter().map(|o| (o.number, o.slots.clone())).collect::<Vec<_>>(), [(0, vec![0]), (0, vec![1])]);
}

#[test]
fn a_painted_surface_is_what_the_finish_of_its_slot_says() {
    let mut shader = vehicle_shader();
    shader.samplers.push((param::MATERIAL[1], "made".to_owned()));
    let mut textures = shade_and_palette();
    textures.push(texture("made", 1, 1, vec![255, 255, 7, 255]));
    let d = drawable(vec![mesh_with_slots(&[0])], vec![shader], textures);
    let (mut drawables, mut external) = (vec![("wagon".to_owned(), d)], Vec::new());
    let mut all = variations(&[(0, 0)]);
    let coats = &mut all.get_mut("wagon").unwrap().coats;
    let mut second = coats[0].clone();
    second.slots[0].paint_finish = 1;
    coats.push(second);
    let wood = Finish { metal: [0.0; 2], rough: [0.0, 0.4] };
    let finishes = Arc::new(vec![wood, Finish { metal: [0.0, 1.0], ..wood }]);
    let coats = apply((&all, &finishes), "wagon", &mut drawables, &mut external, closed()).unwrap();
    let surface = |drawables: &Drawables, external: &[(String, TextureDictionary)]| {
        let name = drawables[0].1.shaders[0].sampler(param::MATERIAL[1]).unwrap().to_owned();
        let found = find_texture(None, external, &name).map(|t| t.data.clone());
        (name, found)
    };
    assert_eq!(surface(&drawables, &external), ("made+shade#0_0".to_owned(), Some(vec![0, 102, 7, 255])));
    coats.wear(1, &mut drawables, &mut external);
    assert_eq!(surface(&drawables, &external), ("made+shade#1_0".to_owned(), Some(vec![255, 102, 7, 255])));
}
