//! Made-up data only; nothing comes from the game's files.

use std::collections::HashMap;

use super::*;
use crate::texture::{Dimension, Format};
use crate::wdr_write::StoredGeometry;

fn text(w: Writer) -> String {
    w.out.replace("\r\n", "\n")
}

/// A resource of zeros with words and numbers at some offsets.
fn memory(size: usize, words: &[(usize, u32)], numbers: &[(usize, f32)]) -> Resource {
    let mut system = vec![0u8; size];
    let all = words.iter().copied().chain(numbers.iter().map(|(at, v)| (*at, v.to_bits())));
    all.for_each(|(at, v)| system[at..at + 4].copy_from_slice(&v.to_le_bytes()));
    Resource { version: 110, system, graphics: Vec::new() }
}

const ROOT: u32 = Resource::ROOT as u32;

fn vertex_at(x: f32) -> StoredVertex {
    let mut v = StoredVertex {
        position: [x, 0.5, -1.0],
        normal: [0.0, 0.0, 1.0],
        colour: [30, 20, 10, 255],
        tangent: [1.0, 0.0, 0.0, -1.0],
        ..Default::default()
    };
    v.uvs[0] = [x, 0.25];
    v
}

fn model(skinned: bool) -> StoredModel {
    let mut vertices = [0.0, 1.0, 2.0].map(vertex_at).to_vec();
    if skinned {
        vertices.iter_mut().for_each(|v| (v.weights, v.bones) = ([0.5, 0.0, 0.5, 0.0], [3, 0, 17, 0]));
    }
    StoredModel {
        number: 4,
        skinned,
        spheres: if skinned { Vec::new() } else { vec![[1.0, 0.5, -1.0, 1.0]] },
        geometries: vec![StoredGeometry { shader: 2, indices: vec![0, 1, 2], vertices }],
        ..Default::default()
    }
}

fn from<'a>(files: &'a HashMap<String, Vec<u8>>) -> impl Fn(&str) -> Result<Vec<u8>, ResourceError> + 'a {
    |p| files.get(p).cloned().ok_or_else(|| bad(format!("{p} is missing")))
}

#[test]
fn a_mesh_is_written_as_openiv_writes_it() {
    let fixed = text(mesh(&model(false)));
    assert!(fixed.starts_with(
        "Version 11 13\n{\n\tSkinned 0\n\tBounds 1\n\t{\n\t\t1.00000000 0.50000000 -1.00000000 1.00000000\n\t}\n\
         \tMtl 2\n\t{\n\t\tPrim 0\n\t\t{\n\t\t\tIdx 3\n\t\t\t{\n\t\t\t\t0 1 2\n\t\t\t}\n\t\t\tVerts 3\n\t\t\t{\n"
    ));
    let line = fixed.lines().find(|l| l.contains(" / ")).unwrap();
    let parts: Vec<&str> = line.trim().split(" / ").collect();
    assert_eq!(parts.len(), 10, "position, normal, colour, tangent and six texture coordinates");
    assert_eq!(parts[2], "30 20 10 255", "as it is stored");
    assert_eq!((parts[3], parts[5]), ("1.00000000 0.00000000 0.00000000 -1.00000000", "0.0 0.0"));
    let skinned = text(mesh(&model(true)));
    let line = skinned.lines().find(|l| l.contains(" / ")).unwrap();
    let parts: Vec<&str> = line.trim().split(" / ").collect();
    assert_eq!((parts.len(), parts[3]), (8, "3 0 17 0"));
    assert!(!skinned.contains("Bounds"));
}

/// An `.odr` naming these meshes, with a skeleton and a texture inside.
fn odr() -> HashMap<String, Vec<u8>> {
    let lamp = "Version 110 12\nshadinggroup\n{\n\tShaders 1\n\t{\n\t\tgta_default.sps lamp\\wood%20a.dds\n\t}\n}\n\
        skel\n{\n\tskel lamp\\lamp.skel\n}\nlodgroup\n{\n\thigh 2 lamp\\a.mesh 0 lamp\\b.mesh 4 30.00000000\n\
        \tmed none 9999.00000000\n\tcenter 0 0 0\n}\n";
    let skel = "Version 107 11\nNumBones 2\nFlags\nbone root\n{\n\tFlags\n\tIndex 0\n\tId 0\n\tChildren 1\n\t{\n\
        \t\tbone arm\n\t\t{\n\t\t\tIndex 1\n\t\t\tId 9\n\t\t}\n\t}\n}\n";
    let texture = Texture {
        name: "wood a".into(),
        width: 4,
        height: 4,
        depth: 1,
        levels: 1,
        format: Format::BC1_UNORM,
        dimension: Dimension::Texture2D,
        usage: 0,
        data: vec![7; 8],
    };
    HashMap::from([
        ("lamp.odr".to_owned(), lamp.into()),
        ("lamp/lamp.skel".to_owned(), skel.into()),
        ("lamp/a.mesh".to_owned(), mesh(&model(false)).out.into_bytes()),
        ("lamp/b.mesh".to_owned(), mesh(&model(true)).out.into_bytes()),
        ("lamp/wood%20a.dds".to_owned(), crate::dds::to_dds(&texture)),
    ])
}

#[test]
fn an_odr_reads_back_with_its_meshes_bones_and_textures() {
    let files = odr();
    let d = parse_odr(&from(&files), "lamp.odr").unwrap();
    assert_eq!(d.name, "lamp");
    assert_eq!(d.shaders, [["gta_default.sps", "lamp\\wood%20a.dds"]]);
    assert_eq!(d.textures.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["wood a"]);
    assert_eq!(d.bones, ["root", "arm"]);
    assert_eq!((d.levels[0].distance, d.levels[1].distance), (30.0, 9999.0));
    let [a, b] = &d.levels[0].models[..] else { panic!("two models") };
    assert_eq!((a.number, b.number), (0, 4));
    assert_eq!(a.geometries, model(false).geometries);
    assert_eq!(b.geometries, model(true).geometries);
    assert!(d.levels[1].models.is_empty());
}

#[test]
fn mistakes_in_the_files_are_named_with_their_line() {
    let mut files = odr();
    let broken = String::from_utf8(files["lamp/a.mesh"].clone()).unwrap().replace("0 1 2", "0 x 2");
    files.insert("lamp/a.mesh".into(), broken.into_bytes());
    let error = parse_odr(&from(&files), "lamp.odr").unwrap_err().to_string();
    assert!(error.contains("lamp/a.mesh: line 14: x is no index"), "{error}");
    files.remove("lamp/a.mesh");
    assert!(parse_odr(&from(&files), "lamp.odr").unwrap_err().to_string().contains("lamp/a.mesh is missing"));
    let few = "Version 110 12\nlodgroup\n{\n\thigh 3 a.mesh 0 9999\n}\n".as_bytes().to_vec();
    files.insert("few.odr".into(), few);
    assert!(parse_odr(&from(&files), "few.odr").unwrap_err().to_string().contains("3 models are not all there"));
}

#[test]
fn a_shader_line_has_the_parameters_of_its_preset_in_their_order() {
    // One shader with four parameters in another order than the line's, and one it leaves out.
    let hash = rage_core::hash::joaat;
    let at = |offset: u32| ROOT + offset;
    let words = [
        (0x08, at(0x80)),
        (0x80 + 0x08, at(0xA0)),
        (0x80 + 0x0C, 0x1_0001),
        (0xA0, at(0xC0)),
        (0xC0 + 0x14, at(0x120)),
        (0xC0 + 0x1C, 4),
        (0xC0 + 0x24, at(0x140)),
        (0xC0 + 0x34, at(0x150)),
        (0xC0 + 0x48, at(0x170)),
        (0x120, at(0x180)),
        (0x124, at(0x190)),
        (0x128, at(0x1A0)),
        (0x12C, at(0x190)),
        (0x140, 0x0100_0101),
        (0x150, hash("emissiveMultiplier")),
        (0x154, hash("zShift")),
        (0x158, hash("TextureSampler")),
        (0x15C, hash("shadowmap_res")),
        (0x1A0 + 0x14, at(0x1C0)),
    ];
    let mut res = memory(0x200, &words, &[(0x180, 6.0), (0x184, 9.0), (0x190, 0.25)]);
    res.system[0x170..0x17F].copy_from_slice(b"gta_emissive.sp");
    res.system[0x17F] = b's';
    res.system[0x1C0..0x1C9].copy_from_slice(b"glow.dds\0");
    // The name runs into the next number, which starts with a zero byte.
    let lines = shader_lines(&res, Resource::ROOT).unwrap();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].text("x"), "gta_emissive.sps glow 0.25000000 6.00000000");
    let Value::Numbers(shift) = &lines[0].values[1] else { panic!("a number") };
    assert_eq!(shift[..], [(Resource::ROOT + 0x190, 0.25)]);
}

#[test]
fn every_preset_is_in_the_table_once() {
    let mut all: Vec<&str> = shaders::PRESETS.iter().flat_map(|(names, _)| names.split(' ')).collect();
    let count = all.len();
    all.sort_unstable();
    all.dedup();
    assert_eq!((all.len(), count), (93, 93));
    assert!(shaders::PRESETS.iter().all(|(_, p)| p.split(' ').all(|w| !w.is_empty())));
}

#[test]
fn a_box_has_its_size_and_material() {
    let nan = f32::NAN;
    let numbers = [(0x08, 2.0), (0x0C, 2.5), (0x10, 1.0), (0x1C, nan), (0x2C, nan), (0x90, 0.5), (0x9C, nan)];
    let rest = [(0xAC, nan), (0xD0, 2.0), (0xD4, 3.0), (0xD8, 4.0), (0xDC, nan)];
    let res = memory(0x230, &[(0x04, 3), (0x220, 0x4200_0014)], &[&numbers[..], &rest].concat());
    let mut w = Writer::default();
    bound::write(&mut w, &res, Resource::ROOT, 0).unwrap();
    let text = text(w);
    assert!(text.starts_with("Type BoundBox\nCentroidPresent 0\nCGPresent 0\nRadius 2.00000000\n"), "{text}");
    assert!(text.contains("AABBMax 1.00000000 0.00000000 0.00000000\n"), "the fourth number is not set: {text}");
    assert!(text.ends_with("Extents 2.00000000 3.00000000 4.00000000\nMaterial 20 0 16896\n"), "{text}");
    let mut w = Writer::default();
    bound::write(&mut w, &res, 0, 0).unwrap();
    assert_eq!(w.out, "empty\r\n");
}

#[test]
fn a_texture_dictionary_lists_its_textures() {
    let files = odr();
    let texture = parse_odr(&from(&files), "lamp.odr").unwrap().textures.remove(0);
    let out = export_otd("Pack", std::slice::from_ref(&texture));
    let map: HashMap<String, Vec<u8>> = out.into_iter().map(|f| (f.path, f.data)).collect();
    let main = String::from_utf8(map["pack.otd"].clone()).unwrap();
    assert!(main.starts_with("Version 8 10\r\n{\r\n\tgrcTexture\r\n\t{\r\n\t\tType regular\r\n"), "{main}");
    assert!(main.contains("Name pack\\wood%20a.dds\r\n\t\tMipMaps 1\r\n\t\tPixelFormat DXT1\r\n"), "{main}");
    let back = parse_otd(&from(&map), "pack.otd").unwrap();
    assert_eq!((back.len(), &back[0].name, &back[0].data), (1, &texture.name, &texture.data));
}
