use rage_formats::drawable::{Channels, Gloss, Shader, Shine, Surface};
use rage_formats::texture::Format;

use super::*;

const LIBRARY: &str = r#"<PBRSurfaceLibrary><Gradients /><SurfaceDefinitions>
 <Item><Name>Zz_Tin</Name><Roughness value="0.5" /><Metalness value="1" /><Sheen value="0" />
  <UseMatMods value="1" /><AlbedoModScreen value="0.5" /><AlbedoModMultiply value="1" /><InvertAlbedoMods value="0" />
  <RoughnessModScreen value="1" /><RoughnessModMultiply value="0.5" /><InvertRoughnessMods value="0x00000001" />
  <MetalnessModScreen value="0" /><MetalnessModMultiply value="1" /><InvertMetalnessMods value="0" />
  <AlbedoMetalRGB x="1" y="1" z="1" /></Item>
 <Item><Name>Zz_Oak</Name><Roughness value="0.75" /><Metalness value="0" /><Sheen value="0.25" />
  <UseMatMods value="0" /><AlbedoModScreen value="1" /><AlbedoModMultiply value="1" /><AlbedoMetalRGB /></Item>
</SurfaceDefinitions></PBRSurfaceLibrary>"#;

/// The frame of tin, the grip of oak in the second row of its palette, and a barrel without a material.
fn looks() -> Looks {
    let xml = r#"<R><Looks>
     <Item type="hash_43A7C8EC"><Name>zz_look</Name><components>
      <Item><id>hash_C82FDC94</id><material>zz_tin</material><hash_593B09B0 value="255" /></Item>
      <Item><id>hash_2001C666</id><material>zz_oak</material><hash_593B09B0 value="1" /></Item>
      <Item><id>hash_9057B5AA</id><material /><hash_593B09B0 value="255" /></Item>
      <Item><id>hash_00000001</id><material>zz_tin</material></Item></components></Item>
     <Item type="hash_43A7C8EC"><Name>zz_bare</Name><components /></Item></Looks>
    <Item type="CWeaponInfo"><Name>weapon_zz</Name><hash_E43C5504>zz_look</hash_E43C5504></Item>
    <Item type="CWeaponInfo"><Name>weapon_yy</Name><hash_E43C5504>zz_bare</hash_E43C5504></Item></R>"#;
    let doc = roxmltree::Document::parse(xml).unwrap();
    let mut looks = Looks::default();
    looks.add_materials(LIBRARY);
    looks.add_looks(&doc, doc.descendants().filter(|n| n.attribute("type") == Some("CWeaponInfo")));
    looks
}

#[test]
fn a_weapon_says_what_each_of_its_sections_is_made_of() {
    let looks = looks();
    let section = |number, material: &str, row| {
        let material = if material.is_empty() { 0 } else { joaat(material) };
        Section { number, material, row }
    };
    let expected = [section(0, "zz_tin", None), section(1, "zz_oak", Some(1)), section(2, "", None)];
    assert_eq!(looks.of(joaat("weapon_zz")), Some(&expected[..]), "a section with an unknown name is left out");
    assert_eq!((looks.of(joaat("weapon_yy")), looks.of(7)), (None, None));
    let tin = looks.materials[&joaat("zz_tin")];
    assert_eq!((tin.colour, tin.metal, tin.roughness), (Some([1.0; 3]), 1.0, 0.5));
    assert_eq!(tin.worn_roughness, Wear { raised: 1.0, lowered: 0.5, inverted: true });
    let oak = looks.materials[&joaat("zz_oak")];
    assert_eq!((oak.colour, oak.cloth, oak.worn_colour), (None, 0.25, Wear::default()), "wear that is not used");
}

#[test]
fn wear_raises_from_the_middle_on_and_lowers_below_it() {
    let wear = Wear { raised: 0.5, lowered: 1.0, inverted: false };
    assert_eq!([0.0, 0.25, 0.5].map(|grey| wear.on(0.5, grey)), [0.0, 0.25, 0.5]);
    // Fully raised it would be one, and it is so by half.
    assert_eq!(wear.on(0.5, 1.0), 0.75);
    let other_way = Wear { inverted: true, ..wear };
    assert_eq!((other_way.on(0.5, 0.0), other_way.on(0.5, 1.0)), (0.75, 0.0));
    assert_eq!(Wear::default().on(0.3, 1.0), 0.3);
    // A colour keeps its hue.
    let [r, g, b] = wear.on_colour([0.4, 0.2, 0.1], 0.25);
    assert!((r / g - 2.0).abs() < 1e-5 && (g / b - 2.0).abs() < 1e-5 && (r - 0.2).abs() < 1e-5);
    assert_eq!(wear.on_colour([0.0; 3], 1.0), [0.0; 3]);
}

fn texture(name: &str, width: u32, pixels: &[[u8; 4]]) -> Texture {
    let like = Texture {
        name: name.to_owned(),
        width: width as _,
        height: (pixels.len() as u32 / width) as _,
        depth: 1,
        levels: 1,
        format: Format::R8G8B8A8_UNORM,
        dimension: rage_formats::texture::Dimension::Texture2D,
        usage: Default::default(),
        data: pixels.concat(),
    };
    picture(like.name.clone(), &like, like.data.clone())
}

/// Two triangles of the frame, one of the grip and one of a part without a section, all with one shader.
fn gun() -> Drawable {
    let sections = [0u8, 0, 1, 40];
    let surface = Surface { channels: Channels::Other, cavity: 1.0, fresnel: 0.0, by_colour: 0.0, clear: false };
    let shader = Shader {
        samplers: vec![
            (param::LYR0_DIFFUSE_TEX, "zz_ab".into()),
            (param::MATERIAL[1], "zz_ma".into()),
            (param::WEAR_TEX, "zz_eg".into()),
            (param::ALBEDO_PALETTE_TEX, "zz_woods".into()),
        ],
        textures: vec!["zz_ab".into(), "zz_ma".into(), "zz_eg".into(), "zz_woods".into()],
        shine: Some(Shine { gloss: Gloss::Rough(surface), ..Shine::DULL }),
        ..Shader::default()
    };
    let mesh = Mesh {
        positions: (0..12).map(|i| [i as f32, 0.0, 0.0]).collect(),
        colors: (0..12).map(|i| [1.0, f32::from(sections[i / 3]) / 255.0, 0.0, 1.0]).collect(),
        indices: (0..12).collect(),
        ..Mesh::default()
    };
    Drawable { shaders: vec![shader], meshes: vec![mesh], ..Drawable::default() }
}

#[test]
fn each_section_gets_the_pictures_of_its_material() {
    let looks = looks();
    let sections = looks.of(joaat("weapon_zz")).unwrap();
    let mut external = vec![(
        "zz".to_owned(),
        dictionary(vec![
            texture("zz_ab", 1, &[[9, 255, 9, 255]]),
            texture("zz_ma", 1, &[[0, 0, 128, 255]]),
            // Worn at the left, as it is at the right.
            texture("zz_eg", 2, &[[0, 0, 0, 255], [0, 0, 255, 255]]),
            texture("zz_woods", 2, &[[1, 1, 1, 255], [2, 2, 2, 255], [3, 3, 3, 255], [200, 100, 50, 255]]),
        ]),
    )];
    let mut drawables = vec![("zz".to_owned(), gun())];
    dress(&looks, sections, &mut drawables, &mut external);
    let d = &drawables[0].1;
    let shown: Vec<_> = d.meshes.iter().map(|m| (m.shader, m.indices.len(), m.positions[0][0])).collect();
    assert_eq!(shown, [(1, 6, 0.0), (2, 3, 6.0), (0, 3, 9.0)], "what has no material keeps its shader");
    let made = |shader: usize, parameter: u32| {
        let name = d.shaders[shader].sampler(parameter).unwrap();
        find_texture(None, &external, name).unwrap()
    };
    let (tin, oak) = (made(1, param::LYR0_DIFFUSE_TEX), made(2, param::LYR0_DIFFUSE_TEX));
    assert_eq!((tin.width, tin.height), (2, 1));
    assert_eq!(tin.data, [0, 0, 0, 255, 255, 255, 255, 255]);
    assert_eq!(oak.data, [200, 100, 50, 255, 200, 100, 50, 255], "the palette's row, by the green");
    // Metal, roughness, the light in hollows as it was, how little it is cloth.
    assert_eq!(made(1, param::MATERIAL[1]).data, [0, 255, 128, 255, 255, 64, 128, 255]);
    assert_eq!(made(2, param::MATERIAL[1]).data, [0, 191, 128, 191, 0, 191, 128, 191]);
    assert_eq!(d.shaders[2].origin.as_ref().map(|o| o.number), Some(0), "which shader of the file it is");
    assert!(d.shaders[2].sampler(param::ALBEDO_PALETTE_TEX).is_none(), "coloured once");
}

#[test]
fn a_model_without_a_picture_of_wear_stays_as_it_is() {
    let looks = looks();
    let mut plain = gun();
    plain.shaders[0].samplers.retain(|(parameter, _)| *parameter != param::WEAR_TEX);
    let mut drawables = vec![("zz".to_owned(), plain)];
    let mut external = Vec::new();
    dress(&looks, looks.of(joaat("weapon_zz")).unwrap(), &mut drawables, &mut external);
    assert_eq!((drawables[0].1.meshes.len(), drawables[0].1.shaders.len(), external.len()), (1, 1, 0));
}

#[test]
fn weapons_that_came_later_are_defined_in_files_without_a_name() {
    assert!(may_have_looks("update_9.rpf/hash/0123abcd.ymt"));
    for path in
        ["update_9.rpf/hash/0123abcd.rpf/x.ymt", "update_9.rpf/data/x.ymt", "x64/hash/x.ymt", "a.rpf/hash/x.ytd"]
    {
        assert!(!may_have_looks(path), "{path}");
    }
}
