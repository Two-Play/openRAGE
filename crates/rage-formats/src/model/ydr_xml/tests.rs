use super::*;
use crate::drawable::{Gen, parse_fragment_rdr2, parse_ydr_rdr2, read_drawable_gen};
use rage_core::hash::joaat;
use rage_resource::Resource;

const SHADER: &str = r#"
   <Item>
    <Name>standard</Name>
    <DrawBucket value="0" />
    <Parameters>
     <BufferSizes>32</BufferSizes>
     <Items>
      <Item type="Texture" name="diffusetex" index="0" texture="my_tex_ab" />
      <Item type="Texture" name="bumptex" index="1" />
      <Item type="Sampler" name="diffusesampler" index="0" sampler="2" />
      <Item type="CBuffer" name="detailsettings" buffer="0" offset="16" length="16" x="0.3" y="0.4" z="24" w="25" />
     </Items>
    </Parameters>
   </Item>"#;

fn geometry(shader: u32, z: f32) -> String {
    format!(
        r#"
     <Item>
      <ShaderID value="{shader}" />
      <VertexLayout><Semantics>PNXCT</Semantics><Formats>39952</Formats><NonInterleaved value="True" /></VertexLayout>
      <Vertices>
0 0 {z}	0 0 1 0	1 0 0 1	255 128 0 255	0 0
1 0 {z}	0 0 1 0	1 0 0 1	255 128 0 255	1 0
0 1 {z}	0 0 1 0	1 0 0 1	255 128 0 255	0 1
      </Vertices>
      <Indices>0 1 2</Indices>
     </Item>"#
    )
}

fn document(levels: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<RDR2Drawable version="1">
 <Name>test_prop</Name>
 <BoundingSphereCenter x="0.5" y="0.5" z="0" />
 <BoundingSphereRadius value="0.8" />
 <BoundingBoxMin x="0" y="0" z="0" />
 <BoundingBoxMax x="1" y="1" z="2" />
 <LodDistHigh value="40" />
 <LodDistMed value="9998" />
 <FlagsHigh value="15" />
 <ShaderGroup><Shaders>{SHADER}{SHADER}</Shaders></ShaderGroup>
 {levels}
</RDR2Drawable>"#
    )
}

fn level(tag: &str, geometries: &str) -> String {
    format!("<{tag}><Models><Item><Geometries>{geometries}</Geometries></Item></Models></{tag}>")
}

fn one_level() -> String {
    document(&level("LodHigh", &(geometry(0, 0.0) + &geometry(1, 1.0))))
}

#[test]
fn parses_shaders_levels_and_vertices() {
    let d = parse_ydr_xml(&one_level()).unwrap();
    assert_eq!((d.name.as_str(), d.sphere.1, d.bounds.1), ("test_prop", 0.8, [1.0, 1.0, 2.0]));
    assert_eq!(
        (d.distances[0], d.distances[1], d.distances[2], d.flags[0]),
        (Some(40.0), Some(9998.0), None, Some(15))
    );
    assert_eq!(d.shaders.len(), 2);
    let s = &d.shaders[0];
    assert_eq!((s.name.as_str(), s.buffer_sizes.clone()), ("standard", vec![32]));
    assert_eq!(s.params[0], Param::Texture { name: "diffusetex".into(), index: 0, texture: Some("my_tex_ab".into()) });
    assert_eq!(s.params[1], Param::Texture { name: "bumptex".into(), index: 1, texture: None });
    assert_eq!(
        s.params[3],
        Param::Constant {
            name: "detailsettings".into(),
            buffer: 0,
            offset: 16,
            length: 16,
            values: vec![0.3, 0.4, 24.0, 25.0]
        }
    );
    let g = &d.lods[0][0].geometries[1];
    assert_eq!((g.shader, g.stride(), g.vertex_count(), g.indices.clone()), (1, 17, 3, vec![0, 1, 2]));
    assert!(d.lods[1].is_empty());
}

#[test]
fn rejects_what_is_not_a_drawable() {
    assert!(parse_ydr_xml("<Other/>").is_err());
    assert!(parse_ydr_xml("not xml").is_err());
    let odd = one_level().replace("0 0 1 0\t1 0 0 1\t255 128 0 255\t1 0", "0 0 1 0\t1 0 0 1\t255 128 0 255");
    assert!(parse_ydr_xml(&odd).is_err());
}

#[test]
fn builds_a_drawable_the_reader_finds_again() {
    let d = parse_ydr_xml(&one_level()).unwrap();
    let resource = build_ydr_rdr2(&d).unwrap();
    assert_eq!(resource.version, 162);
    let read = parse_ydr_rdr2(&resource).unwrap();
    assert_eq!(read.meshes.len(), 2);
    assert_eq!(read.shaders.len(), 2);
    assert_eq!(read.shaders[0].name_hash, joaat("standard"));
    assert_eq!(read.shaders[0].textures, vec!["my_tex_ab".to_string()]);
    assert_eq!(read.meshes[1].shader, 1);
    assert_eq!(read.meshes[1].positions, vec![[0.0, 0.0, 1.0], [1.0, 0.0, 1.0], [0.0, 1.0, 1.0]]);
    assert_eq!(read.meshes[0].indices, vec![0, 1, 2]);
    assert_eq!(read.meshes[0].uvs[1], [1.0, 0.0]);
}

#[test]
fn writes_shader_parameters_where_the_game_keeps_them() {
    let d = parse_ydr_xml(&one_level()).unwrap();
    let r = build_ydr_rdr2(&d).unwrap();
    let group = r.u64(Resource::ROOT + 0x10).unwrap();
    let shaders = r.u64(group + 0x10).unwrap();
    let shader = r.u64(shaders).unwrap();
    assert_eq!(r.u32(shader).unwrap(), joaat("standard"));
    // Size of the parameters: 4 copies of a 32 byte buffer and its pointer, 2 texture slots, 1 sampler.
    assert_eq!(r.u16(shader + 0x3A).unwrap(), 4 * 32 + 32 + 4 * 2 * 8 + 1);
    assert_eq!(r.bytes(shader + 0x3C, 2).unwrap(), [1, 0xFF]);
    let table = r.u64(shader + 0x20).unwrap();
    assert_eq!(r.bytes(table, 8).unwrap(), [1, 2, 0, 1, 4, 0, 0, 0]);
    assert_eq!(r.u32(table + 8).unwrap(), joaat("diffusetex"));
    // The constant: 16 bytes at offset 16, the values at the buffer's copy.
    let last = table + 8 + 3 * 8;
    assert_eq!(r.u32(last).unwrap(), joaat("detailsettings"));
    assert_eq!(r.bytes(last + 4, 4).unwrap(), [3, 16, 0, 1]);
    let buffers = r.u64(shader + 0x08).unwrap();
    for copy in 0..4 {
        let at = r.u64(buffers + copy * 8).unwrap();
        assert_eq!(f32::from_bits(r.u32(at + 16).unwrap()), 0.3);
        assert_eq!(f32::from_bits(r.u32(at + 28).unwrap()), 25.0);
    }
}

#[test]
fn keeps_every_detail_level_and_its_distance() {
    let two = document(&(level("LodHigh", &geometry(0, 0.0)) + &level("LodMed", &geometry(1, 0.0))));
    let r = build_ydr_rdr2(&parse_ydr_xml(&two).unwrap()).unwrap();
    let root = Resource::ROOT;
    assert_ne!(r.u64(root + 0x50).unwrap(), 0);
    assert_ne!(r.u64(root + 0x58).unwrap(), 0);
    assert_eq!(r.u64(root + 0x60).unwrap(), 0);
    assert_eq!(f32::from_bits(r.u32(root + 0x70).unwrap()), 40.0);
    assert_eq!(f32::from_bits(r.u32(root + 0x74).unwrap()), 9998.0);
    assert_eq!(r.u32(root + 0x80).unwrap(), 0xFF0F);
    assert_eq!(r.u32(root + 0x88).unwrap(), 0);
    let size = r.system.len();
    assert!(size <= 0x1_0000 && size.is_multiple_of(16), "{size}");
}

#[test]
fn refuses_what_cannot_be_written() {
    let none = document("");
    assert!(build_ydr_rdr2(&parse_ydr_xml(&none).unwrap()).is_err());
    let wrong_shader = document(&level("LodHigh", &geometry(5, 0.0)));
    assert!(build_ydr_rdr2(&parse_ydr_xml(&wrong_shader).unwrap()).is_err());
    let bad_index = one_level().replace("<Indices>0 1 2</Indices>", "<Indices>0 1 3</Indices>");
    assert!(build_ydr_rdr2(&parse_ydr_xml(&bad_index).unwrap()).is_err());
    let outside = one_level().replace("offset=\"16\" length=\"16\"", "offset=\"24\" length=\"16\"");
    assert!(build_ydr_rdr2(&parse_ydr_xml(&outside).unwrap()).is_err());
}

#[test]
fn names_with_a_hash_keep_it() {
    let xml = one_level().replace("bumptex", "oIZmQFA_0xE9F32960");
    let r = build_ydr_rdr2(&parse_ydr_xml(&xml).unwrap()).unwrap();
    let group = r.u64(Resource::ROOT + 0x10).unwrap();
    let shader = r.u64(r.u64(group + 0x10).unwrap()).unwrap();
    let table = r.u64(shader + 0x20).unwrap();
    assert_eq!(r.u32(table + 8 + 8).unwrap(), 0xE9F3_2960);
}

#[test]
fn packs_constants_past_the_first_256_bytes() {
    let xml = one_level()
        .replace("<BufferSizes>32</BufferSizes>", "<BufferSizes>512 32</BufferSizes>")
        .replace("buffer=\"0\" offset=\"16\" length=\"16\"", "buffer=\"1\" offset=\"16\" length=\"8\"")
        .replacen(
            "</Items>",
            "<Item type=\"CBuffer\" name=\"far\" buffer=\"0\" offset=\"400\" length=\"16\" x=\"2\" />\n</Items>",
            1,
        );
    let r = build_ydr_rdr2(&parse_ydr_xml(&xml).unwrap()).unwrap();
    let group = r.u64(Resource::ROOT + 0x10).unwrap();
    let shader = r.u64(r.u64(group + 0x10).unwrap()).unwrap();
    let table = r.u64(shader + 0x20).unwrap();
    // The two buffers: the detail settings in the second, the far one in the first at 400.
    assert_eq!(r.u32(table + 8 + 3 * 8 + 4).unwrap(), 3 | 1 << 2 | 16 << 8 | 128 << 16);
    assert_eq!(r.u32(table + 8 + 4 * 8 + 4).unwrap(), 3 | 400 << 8 | 256 << 16);
    let buffers = r.u64(shader + 0x08).unwrap();
    let first = r.u64(buffers).unwrap();
    assert_eq!(f32::from_bits(r.u32(first + 400).unwrap()), 2.0);
    // Two buffers and four copies of each: the table has eight pointers, the copies follow it one after the other.
    assert_eq!(r.u64(buffers + 8).unwrap(), first + 512);
    assert_eq!(r.u64(buffers + 16).unwrap(), first + 512 + 32);
}

#[test]
fn refuses_lights() {
    let xml = |lights: &str| one_level().replace("</RDR2Drawable>", &format!("{lights}</RDR2Drawable>"));
    let error = parse_ydr_xml(&xml("<Lights><Item /></Lights>")).unwrap_err();
    assert!(error.contains("CExtensionDefLightEffect"), "{error}");
    assert!(parse_ydr_xml(&xml("<Lights />")).unwrap().ignored.is_empty());
}

#[test]
fn says_what_the_xml_has_that_is_not_written() {
    let xml = one_level().replace("</RDR2Drawable>", "<Joints /></RDR2Drawable>");
    let d = parse_ydr_xml(&xml).unwrap();
    assert_eq!(d.ignored, ["Joints"]);
    assert!(parse_ydr_xml(&one_level()).unwrap().ignored.is_empty());
}

#[test]
fn the_colour_semantic_picks_the_colour_slot() {
    let xml =
        one_level().replacen("<ShaderID value=\"0\" />", "<ShaderID value=\"0\" /><ColourSemantic value=\"1\" />", 1);
    let d = parse_ydr_xml(&xml).unwrap();
    assert_eq!((d.lods[0][0].geometries[0].colour_semantic, d.lods[0][0].geometries[1].colour_semantic), (1, 0));
    let r = build_ydr_rdr2(&d).unwrap();
    let list = r.u64(Resource::ROOT + 0x50).unwrap();
    let model = r.u64(r.u64(list).unwrap()).unwrap();
    let slots = |g: u64| {
        let vb = r.u64(r.u64(r.u64(model + 8).unwrap() + g * 8).unwrap() + 8).unwrap();
        let declaration = r.u64(vb + 0x38).unwrap();
        r.bytes(declaration + 260, 52)
            .unwrap()
            .iter()
            .enumerate()
            .filter(|(_, f)| **f != 0)
            .map(|(i, _)| i)
            .collect::<Vec<_>>()
    };
    assert_eq!(slots(0), [0, 4, 8, 25, 28]);
    assert_eq!(slots(1), [0, 4, 8, 24, 28]);
}

#[test]
fn writes_several_drawables_into_one_resource() {
    let d = parse_ydr_xml(&one_level()).unwrap();
    let mut out = super::Out::new();
    let a = super::write_drawable(&mut out, &d).unwrap();
    let b = super::write_drawable(&mut out, &d).unwrap();
    assert_eq!(a, Resource::ROOT);
    assert!(b > a && b.is_multiple_of(16));
    let r = out.finish();
    assert!(r.u64(b + 0x10).unwrap() > Resource::ROOT);
    assert_ne!(r.u64(a + 0x10).unwrap(), r.u64(b + 0x10).unwrap());
}

#[test]
fn a_shaders_block_ends_with_its_sampler_numbers() {
    let r = build_ydr_rdr2(&parse_ydr_xml(&one_level()).unwrap()).unwrap();
    let group = r.u64(Resource::ROOT + 0x10).unwrap();
    let shader = r.u64(r.u64(group + 0x10).unwrap()).unwrap();
    let first = r.u64(shader + 0x08).unwrap();
    let samplers = r.u64(shader + 0x18).unwrap();
    let count = u64::from(r.bytes(r.u64(shader + 0x20).unwrap() + 3, 1).unwrap()[0]);
    let size = u64::from(u16::from_le_bytes(r.bytes(shader + 0x3A, 2).unwrap().try_into().unwrap()));
    assert_eq!(first + size, samplers + count);
    // The parameter table comes next, with no second set of the buffers in between, as the game's files have none.
    assert_eq!(r.u64(shader + 0x20).unwrap(), (samplers + count).next_multiple_of(16));
}

#[test]
fn refuses_values_the_game_has_no_room_for() {
    let base = one_level();
    let constant = "buffer=\"0\" offset=\"16\" length=\"16\"";
    let big = base.replace("<BufferSizes>32</BufferSizes>", "<BufferSizes>8192</BufferSizes>");
    let cases = [
        (base.replace(constant, "buffer=\"3\" offset=\"0\" length=\"0\""), "no constant buffer 3"),
        (base.replace(constant, "buffer=\"0\" offset=\"4294967295\" length=\"16\""), "at most 4095"),
        (big.replace(constant, "buffer=\"0\" offset=\"4096\" length=\"16\""), "at most 4095"),
        (big.replace(constant, "buffer=\"0\" offset=\"0\" length=\"4096\""), "at most 4095"),
        (base.replace("<BufferSizes>32</BufferSizes>", "<BufferSizes>4294967295</BufferSizes>"), "at most 65535"),
        (
            base.replace("<BufferSizes>32</BufferSizes>", &format!("<BufferSizes>{}</BufferSizes>", "32 ".repeat(65))),
            "more than 64",
        ),
        (base.replace("name=\"bumptex\" index=\"1\"", "name=\"bumptex\" index=\"255\""), "above 254"),
        (base.replace("name=\"bumptex\" index=\"1\"", "name=\"bumptex\" index=\"0\""), "two textures share slot 0"),
        (base.replace("index=\"0\" sampler=\"2\"", "index=\"255\" sampler=\"2\""), "above 254"),
        (base.replace("index=\"0\" sampler=\"2\"", "index=\"0\" sampler=\"256\""), "above 255"),
        (
            base.replace(
                "sampler=\"2\" />",
                "sampler=\"2\" /><Item type=\"Sampler\" name=\"s2\" index=\"0\" sampler=\"1\" />",
            ),
            "two samplers share slot 0",
        ),
        (
            base.replace("<ShaderID value=\"0\" />", "<ShaderID value=\"0\" /><ColourSemantic value=\"200\" />"),
            "neither 0 nor 1",
        ),
        (base.replacen("1 0 0\t", "NaN 0 0\t", 1), "not a finite number"),
    ];
    for (xml, message) in cases {
        assert_ne!(xml, base, "{message}");
        let error = build_ydr_rdr2(&parse_ydr_xml(&xml).unwrap()).err().expect(message).to_string();
        assert!(error.contains(message), "{error} instead of {message}");
    }
}

const BONES: &str = r#"<Skeleton><Unknown_24 value="16777216" /><Unknown_50>a_0x00000001</Unknown_50>
<Unknown_60 value="257" /><ParentBoneTag value="37762" /><Bones>
<Item><Name>root</Name><Tag value="7" /><Flags>RotX, Unk0</Flags><Index value="0" /><ParentIndex value="-1" />
<NextSiblingIndex value="-1" /><LastSiblingIndex value="2" /><Rotation x="0" y="0" z="0" w="1" />
<Position x="1" y="2" z="3" /><Scale x="1" y="1" z="1" /></Item>
<Item><Name>tip</Name><Tag value="18" /><Flags>Unk2</Flags><Index value="1" /><ParentIndex value="0" />
<NextSiblingIndex value="-1" /><LastSiblingIndex value="2" /><Rotation x="0" y="0" z="0" w="1" />
<Position x="0" y="0" z="1" /><Scale x="1" y="1" z="1" /></Item></Bones></Skeleton>"#;

#[test]
fn writes_the_skeleton_the_reader_finds_again() {
    let xml = one_level().replace("</RDR2Drawable>", &format!("{BONES}</RDR2Drawable>"));
    let d = parse_ydr_xml(&xml).unwrap();
    let res = build_ydr_rdr2(&d).unwrap();
    let read = read_drawable_gen(&res, Resource::ROOT, Gen::Rdr2).unwrap().skeleton.unwrap();
    let bones: Vec<_> = read.bones.iter().map(|b| (b.name.as_str(), b.tag, b.parent)).collect();
    assert_eq!(bones, [("root", 7, -1), ("tip", 18, 0)]);

    let skel = res.u64(Resource::ROOT + 0x18).unwrap();
    assert_eq!((res.u16(skel + 0x18).unwrap(), res.u16(skel + 0x5E).unwrap()), (11, 2));
    assert_eq!(res.u16(skel + 0x62).unwrap(), 37762);
    // Both tags fall in bucket 7, the later bone first.
    let entry = res.u64(res.u64(skel + 0x10).unwrap() + 7 * 8).unwrap();
    assert_eq!((res.u32(entry).unwrap(), res.u32(entry + 4).unwrap()), (18, 1));
    let next = res.u64(entry + 8).unwrap();
    assert_eq!((res.u32(next).unwrap(), res.u32(next + 4).unwrap()), (7, 0));
    // The inverse bind matrix of the tip takes its place in the model back to the origin.
    let inverse = res.u64(skel + 0x30).unwrap() + 0x40;
    let back: Vec<f32> = (0..3).map(|k| f32::from_bits(res.u32(inverse + 0x30 + k * 4).unwrap())).collect();
    assert_eq!(back, [-1.0, -2.0, -4.0]);
}

#[test]
fn refuses_a_skeleton_it_cannot_write() {
    let with = |bones: &str| parse_ydr_xml(&one_level().replace("</RDR2Drawable>", &format!("{bones}</RDR2Drawable>")));
    assert!(with(&BONES.replace("RotX, Unk0", "Sideways")).is_err());
    assert!(with(&BONES.replace("<ParentIndex value=\"0\" />", "<ParentIndex value=\"1\" />")).is_err());
}

#[test]
fn keeps_the_bone_a_rigid_model_moves_with() {
    let skeleton = one_level().replace("</RDR2Drawable>", &format!("{BONES}</RDR2Drawable>"));
    let bound = skeleton.replacen("<Geometries>", "<BoneIndex value=\"1\" /><Geometries>", 1);
    let first = |xml: &str| {
        let res = build_ydr_rdr2(&parse_ydr_xml(xml).unwrap()).unwrap();
        read_drawable_gen(&res, Resource::ROOT, Gen::Rdr2).unwrap().meshes[0].positions[0]
    };
    let (still, moved) = (first(&skeleton), first(&bound));
    // The reader puts the model where its bone is: the tip, at (1, 2, 4).
    let shift: [f32; 3] = std::array::from_fn(|k| moved[k] - still[k]);
    assert_eq!(shift, [1.0, 2.0, 4.0]);
}

#[test]
fn refuses_bones_and_numbers_that_do_not_fit() {
    let build =
        |xml: String| parse_ydr_xml(&xml).and_then(|d| build_ydr_rdr2(&d).map(|_| ()).map_err(|e| e.to_string()));
    let skinned = one_level().replace("</RDR2Drawable>", &format!("{BONES}</RDR2Drawable>"));
    let moved =
        |xml: &str, bone: &str| xml.replacen("<Geometries>", &format!("<BoneIndex value=\"{bone}\" /><Geometries>"), 1);
    assert!(build(moved(&skinned, "1")).is_ok());
    for bone in ["2", "300", "-1"] {
        assert!(build(moved(&skinned, bone)).is_err(), "{bone}");
    }
    assert!(build(moved(&one_level(), "0")).is_ok());
    assert!(build(moved(&one_level(), "5")).is_err());
    for (from, to) in [
        ("<Tag value=\"18\" />", "<Tag value=\"70000\" />"),
        ("<ParentIndex value=\"0\" />", "<ParentIndex value=\"65536\" />"),
        ("<ParentIndex value=\"0\" />", "<ParentIndex value=\"-7\" />"),
        ("<NextSiblingIndex value=\"-1\" />", "<NextSiblingIndex value=\"9\" />"),
    ] {
        assert!(build(skinned.replacen(from, to, 1)).is_err(), "{to}");
    }
}

#[test]
fn works_out_siblings_and_skips_an_empty_skeleton() {
    let empty = one_level().replace("</RDR2Drawable>", "<Skeleton /></RDR2Drawable>");
    assert!(parse_ydr_xml(&empty).unwrap().skeleton.is_none());

    // A root with two children, without a NextSiblingIndex in the XML.
    let bone = |parent: i32| format!("<Item><ParentIndex value=\"{parent}\" /></Item>");
    let bones = format!("<Skeleton><Bones>{}{}{}</Bones></Skeleton>", bone(-1), bone(0), bone(0));
    let xml = one_level().replace("</RDR2Drawable>", &format!("{bones}</RDR2Drawable>"));
    let skeleton = parse_ydr_xml(&xml).unwrap().skeleton.unwrap();
    assert_eq!(skeleton.bones.iter().map(|b| b.next_sibling).collect::<Vec<_>>(), [-1, 2, -1]);
}

#[test]
fn the_inverse_bind_matrix_undoes_the_scale_of_the_parents() {
    let scaled = BONES.replacen("<Scale x=\"1\" y=\"1\" z=\"1\" />", "<Scale x=\"2\" y=\"2\" z=\"2\" />", 1);
    let xml = one_level().replace("</RDR2Drawable>", &format!("{scaled}</RDR2Drawable>"));
    let res = build_ydr_rdr2(&parse_ydr_xml(&xml).unwrap()).unwrap();
    let skel = res.u64(Resource::ROOT + 0x18).unwrap();
    let inverse = res.u64(skel + 0x30).unwrap() + 0x40;
    let value = |at: u64| f32::from_bits(res.u32(inverse + at).unwrap());
    // The tip sits at (1, 2, 3 + 2 × 1) and is twice as large as in its own space.
    assert_eq!([value(0x00), value(0x14), value(0x28)], [0.5; 3]);
    assert_eq!([value(0x30), value(0x34), value(0x38)], [-0.5, -1.0, -2.5]);
}

/// A `.yft` whose drawable is the one `xml` describes.
fn fragment_template(xml: &str) -> Resource {
    let mut out = Out::new();
    let root = out.add(&[0u8; 0x100]);
    let drawable = write_drawable(&mut out, &parse_ydr_xml(xml).unwrap()).unwrap();
    let pages = out.add(&[0u8; 0x30]);
    out.patch(root + 0x08, &pages.to_le_bytes());
    out.patch(root + 0x20, &drawable.to_le_bytes());
    let mut res = out.finish();
    res.version = crate::ydr_write::VERSION_YFT_RDR2;
    res
}

fn fragment_xml(drawable: &str) -> String {
    let inner = drawable.split_once("<RDR2Drawable version=\"1\">").unwrap().1;
    let inner = inner.strip_suffix("</RDR2Drawable>").unwrap();
    format!("<RDR2Fragment version=\"0\"><Name>f</Name><Drawable>{inner}</Drawable><PhysicsLODGroup /></RDR2Fragment>")
}

#[test]
fn puts_the_drawable_of_a_fragment_xml_into_a_template() {
    let skeleton = |xml: String| xml.replace("</RDR2Drawable>", &format!("{BONES}</RDR2Drawable>"));
    let template = fragment_template(&skeleton(one_level()));
    let single = document(&level("LodHigh", &geometry(0, 5.0))).replace("test_prop", "other");
    let d = parse_yft_xml(&fragment_xml(&single)).unwrap();
    assert!(d.ignored.iter().any(|n| n == "PhysicsLODGroup"), "{:?}", d.ignored);
    // What the template keeps is reported when the XML lists it.
    let own = single.replace("</RDR2Drawable>", "<Bounds type=\"Composite\" /></RDR2Drawable>");
    let own = own.replace("<ShaderGroup>", "<ShaderGroup><TextureDictionary />");
    let listed = own.replace(
        "<TextureDictionary />",
        "<TextureDictionary><Textures><Item><Name>a</Name></Item></Textures></TextureDictionary>",
    );
    let own = parse_yft_xml(&fragment_xml(&listed)).unwrap();
    assert!(own.collision.is_none());
    for name in ["Bounds", "ShaderGroup/TextureDictionary"] {
        assert!(own.ignored.iter().any(|n| n == name), "{name}: {:?}", own.ignored);
    }

    let res = replace_yft_rdr2(&template, &d).unwrap();
    assert_eq!(res.version, 186);
    let read = parse_fragment_rdr2(&res).unwrap().drawable;
    assert_eq!((read.meshes.len(), read.meshes[0].positions[0]), (1, [0.0, 0.0, 5.0]));
    assert_eq!(read.skeleton.unwrap().bones.len(), 2);
    // The drawable stays where it was, with its own pages info and name.
    let at = res.u64(Resource::ROOT + 0x20).unwrap();
    let before = template.u64(Resource::ROOT + 0x20).unwrap();
    assert_eq!(at, before);
    for field in [0x08, 0x18, 0xA8] {
        assert_eq!(res.u64(at + field).unwrap(), template.u64(at + field).unwrap(), "{field:#x}");
    }
}

#[test]
fn keeps_the_textures_embedded_in_a_fragment_template() {
    let mut template = fragment_template(&one_level());
    // A dictionary with one texture, as far as the writer reads it.
    let at = template.u64(Resource::ROOT + 0x20).unwrap();
    let group = template.u64(at + 0x10).unwrap();
    let mut end = Resource::ROOT + template.system.len() as u64;
    let mut add = |data: &[u8]| {
        let at = end;
        template.system.extend_from_slice(data);
        template.system.resize(template.system.len().next_multiple_of(16), 0);
        end = Resource::ROOT + template.system.len() as u64;
        at
    };
    let name = add(b"My_Tex_AB\0");
    let mut texture = [0u8; 0x40];
    texture[0x28..0x30].copy_from_slice(&name.to_le_bytes());
    let texture = add(&texture);
    let list = add(&texture.to_le_bytes());
    let mut dictionary = [0u8; 0x40];
    dictionary[0x30..0x38].copy_from_slice(&list.to_le_bytes());
    dictionary[0x38] = 1;
    let dictionary = add(&dictionary);
    let slot = (group + 0x08 - Resource::ROOT) as usize;
    template.system[slot..slot + 8].copy_from_slice(&dictionary.to_le_bytes());

    let res = replace_yft_rdr2(&template, &parse_ydr_xml(&one_level()).unwrap()).unwrap();
    let group = res.u64(at + 0x10).unwrap();
    assert_eq!(res.u64(group + 0x08).unwrap(), dictionary);
    let shader = res.u64(res.u64(group + 0x10).unwrap()).unwrap();
    let slots = res.u64(shader + 0x10).unwrap();
    assert_eq!(res.u64(slots).unwrap(), texture);
}

#[test]
fn refuses_what_a_fragment_cannot_take() {
    let template = fragment_template(&one_level());
    let drawable = parse_ydr_xml(&one_level()).unwrap();
    assert!(replace_yft_rdr2(&build_ydr_rdr2(&drawable).unwrap(), &drawable).is_err());
    let mut skinned = drawable.clone();
    skinned.lods[0][0].bones = vec![1];
    assert!(replace_yft_rdr2(&template, &skinned).is_err());
    let with_bones = parse_ydr_xml(&one_level().replace("</RDR2Drawable>", &format!("{BONES}</RDR2Drawable>")));
    assert!(replace_yft_rdr2(&template, &with_bones.unwrap()).is_err());
    let mut moved = drawable.clone();
    moved.lods[0][0].bone = 1;
    assert!(replace_yft_rdr2(&template, &moved).is_err());
    assert!(parse_yft_xml(&one_level()).is_err());
}

#[test]
fn reads_the_very_low_level_under_both_names() {
    for tag in ["LodVeryLow", "LodVlow"] {
        let levels = level("LodHigh", &geometry(0, 0.0)) + &level(tag, &geometry(0, 3.0));
        let d = parse_ydr_xml(&document(&levels)).unwrap();
        assert_eq!(d.lods[3].len(), 1, "{tag}");
        assert!(d.ignored.is_empty(), "{:?}", d.ignored);
    }
}

fn texture(name: &str) -> crate::texture::Texture {
    crate::texture::Texture {
        name: name.into(),
        width: 4,
        height: 4,
        depth: 1,
        levels: 1,
        format: crate::texture::Format::BC1_UNORM,
        dimension: crate::texture::Dimension::Texture2D,
        usage: 0,
        data: vec![0x5A; 8],
    }
}

fn with_dictionary() -> String {
    one_level().replace(
        "<ShaderGroup><Shaders>",
        "<ShaderGroup><TextureDictionary><Textures><Item><Name>MY_tex_ab</Name><Flags value=\"402685954\" /></Item></Textures></TextureDictionary><Shaders>",
    )
}

#[test]
fn embeds_the_textures_and_points_the_shaders_at_them() {
    let mut d = parse_ydr_xml(&with_dictionary()).unwrap();
    assert_eq!(d.embedded, ["MY_tex_ab"]);
    assert!(d.ignored.is_empty(), "{:?}", d.ignored);
    d.textures = vec![texture("MY_tex_ab")];
    let r = build_ydr_rdr2(&d).unwrap();
    assert!(!r.graphics.is_empty());
    let read = parse_ydr_rdr2(&r).unwrap();
    let dictionary = read.textures.expect("embedded dictionary");
    assert_eq!(dictionary.textures, [texture("MY_tex_ab")]);
    // Both shaders' first slot is the dictionary's structure, not a reference of their own.
    let group = r.u64(Resource::ROOT + 0x10).unwrap();
    let list = r.u64(r.u64(group + 0x08).unwrap() + 0x30).unwrap();
    let structure = r.u64(list).unwrap();
    let shaders = r.u64(group + 0x10).unwrap();
    for i in 0..2 {
        let slots = r.u64(r.u64(shaders + i * 8).unwrap() + 0x10).unwrap();
        assert_eq!(r.u64(slots).unwrap(), structure);
    }
    // Root: one page of each segment.
    let pages = r.u64(Resource::ROOT + 0x08).unwrap();
    assert_eq!(r.bytes(pages + 8, 2).unwrap(), [1, 1]);
}

#[test]
fn a_listed_texture_needs_its_pixels_and_a_name() {
    let d = parse_ydr_xml(&with_dictionary()).unwrap();
    let error = build_ydr_rdr2(&d).err().expect("no pixels").to_string();
    assert!(error.contains("has no pixels"), "{error}");
    assert!(parse_ydr_xml(&with_dictionary().replace("<Name>MY_tex_ab</Name>", "")).is_err());
}

#[test]
fn a_dictionary_embeds_each_drawables_textures() {
    let mut drawable = parse_ydr_xml(&with_dictionary()).unwrap();
    drawable.textures = vec![texture("MY_tex_ab")];
    let entries = [crate::ydr_xml::Entry { hash: 1, drawable }];
    let r = crate::ydr_xml::build_ydd_rdr2(&entries).unwrap();
    assert!(!r.graphics.is_empty());
    let pages = r.u64(Resource::ROOT + 0x08).unwrap();
    assert_eq!(r.bytes(pages + 8, 2).unwrap(), [1, 1]);
    let read = crate::drawable::parse_ydd_rdr2(&r).unwrap();
    assert_eq!(read[0].1.textures.as_ref().unwrap().textures, [texture("MY_tex_ab")]);
}

#[test]
fn embeds_the_collision_of_the_bounds_element() {
    let bounds = r#"<Bounds type="Composite"><Bounds><Item type="Box">
<BoxMin x="-1" y="-1" z="0" /><BoxMax x="1" y="1" z="2" /><Margin value="0.02" />
<TypeFlags>CF_MAP_TYPE_MOVER</TypeFlags></Item></Bounds></Bounds>"#;
    let xml = one_level().replace("</RDR2Drawable>", &format!("{bounds}</RDR2Drawable>"));
    let d = parse_ydr_xml(&xml).unwrap();
    assert!(d.ignored.is_empty(), "{:?}", d.ignored);
    let res = build_ydr_rdr2(&d).unwrap();
    let composite = res.u64(Resource::ROOT + 0xB8).unwrap();
    assert_eq!(res.u8(composite + 0x10).unwrap(), 6);
    assert_eq!(res.u16(composite + 0x9A).unwrap(), 1);
    let child = res.u64(res.u64(composite + 0x70).unwrap()).unwrap();
    assert_eq!(res.u8(child + 0x10).unwrap(), 3);
    let without = build_ydr_rdr2(&parse_ydr_xml(&one_level()).unwrap()).unwrap();
    assert_eq!(without.u64(Resource::ROOT + 0xB8).unwrap(), 0);
    let bad = xml.replace("type=\"Box\"", "type=\"Disc\"");
    assert!(build_ydr_rdr2(&parse_ydr_xml(&bad).unwrap()).err().unwrap().to_string().contains("Disc"));
}

/// What the writer builds from `xml`, checked to survive the trip through XML.
fn round_trip(xml: &str) -> Resource {
    let built = build_ydr_rdr2(&parse_ydr_xml(xml).unwrap()).unwrap();
    check_ydr_xml(&built).unwrap();
    built
}

fn skinned(model: &str, index: u32) -> String {
    let geometry = format!(
        "<Item><ShaderID value=\"0\" /><VertexLayout><Semantics>PWI</Semantics><Formats>356</Formats></VertexLayout>\
         <Vertices>\n0 0 0 255 0 0 0 {index} 0 0 0\n1 0 0 255 0 0 0 0 0 0 0\n0 1 0 255 0 0 0 0 0 0 0\n</Vertices>\
         <Indices>0 1 2</Indices></Item>"
    );
    document(&format!(
        "<LodHigh><Models><Item><HasSkin value=\"True\" />{model}<Geometries>{geometry}</Geometries></Item></Models></LodHigh>"
    ))
}

#[test]
fn a_drawable_and_a_dictionary_come_back_from_their_xml() {
    round_trip(&one_level());
    let drawable = parse_ydr_xml(&one_level()).unwrap();
    let entry = Entry { hash: joaat("test_prop"), drawable };
    check_ydd_xml(&build_ydd_rdr2(&[entry]).unwrap()).unwrap();
}

#[test]
fn reads_the_second_colour_of_a_shader_that_starts_one_slot_later() {
    let xml = one_level()
        .replacen("<ShaderID value=\"0\" />", "<ShaderID value=\"0\" /><ColourSemantic value=\"1\" />", 1)
        .replacen("PNXCT", "PNCCT", 1)
        .replacen("39952", "39552", 1)
        .replace("1 0 0 1\t255 128 0 255\t0 0", "1 2 3 4\t255 128 0 255\t0 0");
    let xml = xml.replacen("1 0 0 1\t255 128 0 255\t1 0", "1 2 3 4\t255 128 0 255\t1 0", 1).replacen(
        "1 0 0 1\t255 128 0 255\t0 1",
        "1 2 3 4\t255 128 0 255\t0 1",
        1,
    );
    let built = round_trip(&xml);
    let read = read_drawable(&built, Resource::ROOT).unwrap();
    assert_eq!(read.lods[0][0].geometries[0].colour_semantic, 1);
}

#[test]
fn reads_the_sampler_numbers_of_a_shader_without_slots() {
    let xml = one_level()
        .replace("<Item type=\"Texture\" name=\"diffusetex\" index=\"0\" texture=\"my_tex_ab\" />", "")
        .replace("<Item type=\"Texture\" name=\"bumptex\" index=\"1\" />", "");
    let mut built = round_trip(&xml);
    let shader = built.u64(built.u64(built.u64(Resource::ROOT + 0x10).unwrap() + 0x10).unwrap()).unwrap();
    let at = (shader - Resource::ROOT) as usize;
    // The game's own such shaders name no place for slots.
    built.system[at + 0x10..at + 0x20].fill(0);
    let read = read_drawable(&built, Resource::ROOT).unwrap();
    assert_eq!(read.shaders[0].params, parse_ydr_xml(&xml).unwrap().shaders[0].params);
}

#[test]
fn keeps_skinned_models_without_a_bone_list_and_the_index_of_no_bone() {
    let built = round_trip(&skinned("<BonesCount value=\"14\" />", 9));
    let model = &read_drawable(&built, Resource::ROOT).unwrap().lods[0][0];
    assert_eq!((model.unlisted_bones, model.bones.len()), (14, 0));
    round_trip(&skinned("<BoneMapping>5 6</BoneMapping>", 255));
    // Game clothes have indices past their list too.
    round_trip(&skinned("<BoneMapping>5 6</BoneMapping>", 53));
}

#[test]
fn keeps_the_weights_of_a_model_that_is_not_skinned() {
    // Game cloth has them.
    let cloth = skinned("", 3).replace("<HasSkin value=\"True\" />", "");
    let read = read_drawable(&round_trip(&cloth), Resource::ROOT).unwrap();
    assert_eq!(read.lods[0][0].geometries[0].layout.len(), 3);
}

#[test]
fn keeps_half_floats_binormals_and_a_third_colour() {
    let vertex = |x: u8| format!("{x} 0 0\t0.5 -0.25 1 2\t1 0 0 1\t1 2 3 4\t5 6 7 8\t9 10 11 12\t0.75 -2\n");
    let geometry = format!(
        "<Item><ShaderID value=\"0\" /><VertexLayout><Semantics>PXBCCCT</Semantics><Formats>3845557</Formats></VertexLayout>\
         <Vertices>\n{}{}{}</Vertices><Indices>0 1 2</Indices></Item>",
        vertex(0),
        vertex(1),
        vertex(2),
    );
    let xml =
        document(&format!("<LodHigh><Models><Item><Geometries>{geometry}</Geometries></Item></Models></LodHigh>"));
    let original = parse_ydr_xml(&xml).unwrap();
    let read = read_drawable(&round_trip(&xml), Resource::ROOT).unwrap();
    assert_eq!(read.lods[0][0].geometries[0].values, original.lods[0][0].geometries[0].values);
}

#[test]
fn a_name_loses_the_characters_xml_cannot_hold() {
    let mut drawable = parse_ydr_xml(&one_level()).unwrap();
    drawable.name = "a\u{1f}b".into();
    assert_eq!(parse_ydr_xml(&ydr_xml(&drawable, &[])).unwrap().name, "ab");
}
