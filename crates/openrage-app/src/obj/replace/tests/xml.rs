//! Drawables from XML files.

use super::*;

const XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<RDR2Drawable version="1">
 <Name>cli_test</Name>
 <BoundingSphereCenter x="0" y="0" z="0" /><BoundingSphereRadius value="1" />
 <BoundingBoxMin x="0" y="0" z="0" /><BoundingBoxMax x="1" y="1" z="0" />
 <FlagsHigh value="15" />
 <ShaderGroup><Shaders><Item>
  <Name>standard</Name><DrawBucket value="0" />
  <Parameters><BufferSizes>16</BufferSizes><Items>
   <Item type="Texture" name="diffusetex" index="0" texture="cli_test_ab" />
   <Item type="Sampler" name="diffusesampler" index="0" sampler="2" />
   <Item type="CBuffer" name="bumpiness" buffer="0" offset="0" length="4" x="1" y="0" z="0" w="0" />
  </Items></Parameters>
 </Item></Shaders></ShaderGroup>
 <LodHigh><Models><Item><Geometries><Item>
  <ShaderID value="0" />
  <VertexLayout><Semantics>PNT</Semantics><Formats>392</Formats></VertexLayout>
  <Vertices>
0 0 0	0 0 1 0	0 0
1 0 0	0 0 1 0	1 0
0 1 0	0 0 1 0	0 1
  </Vertices>
  <Indices>0 1 2</Indices>
 </Item></Geometries></Item></Models></LodHigh>
</RDR2Drawable>"#;

/// The file made from `xml` for `vpath`, to be saved under the same name.
fn built(vpath: &str, xml: &Path) -> Result<Vec<u8>> {
    Ok(build(&Request { out_name: Some(vpath), ..request(Path::new(""), vpath, xml) })?.file)
}

#[test]
fn writes_a_drawable_from_xml_that_reads_back() {
    let dir = scratch("xml-drawable");
    let xml = dir.join("a.ydr.xml");
    fs::write(&xml, XML).unwrap();
    let file = built("new_prop.ydr", &xml).unwrap();
    let resource = rage_rpf::rpf8::parse_resource_file(&file).unwrap();
    let drawable = rage_formats::drawable::parse_ydr_rdr2(&resource).unwrap();
    assert_eq!((drawable.shaders.len(), drawable.meshes.len(), drawable.meshes[0].positions.len()), (1, 1, 3));
    assert_eq!(drawable.shaders[0].textures, vec!["cli_test_ab".to_string()]);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn embeds_the_dds_files_of_the_folder_named_like_the_xml() {
    use rage_formats::texture::{Dimension, Format};
    let dir = scratch("xml-textures");
    let (xml, folder) = (dir.join("c.ydr.xml"), dir.join("c"));
    fs::create_dir_all(&folder).unwrap();
    let listed = "<ShaderGroup><TextureDictionary><Textures><Item><Name>cli_test_ab</Name></Item></Textures></TextureDictionary>";
    fs::write(&xml, XML.replace("<ShaderGroup>", listed)).unwrap();
    let missing = built("p.ydr", &xml).unwrap_err();
    assert!(format!("{missing:#}").contains("cli_test_ab.dds"), "{missing:#}");
    let texture = Texture {
        name: "cli_test_ab".into(),
        width: 4,
        height: 4,
        depth: 1,
        levels: 1,
        format: Format::BC1_UNORM,
        dimension: Dimension::Texture2D,
        usage: 0,
        data: vec![0x33; 8],
    };
    fs::write(folder.join("cli_test_ab.dds"), rage_formats::dds::to_dds(&texture)).unwrap();
    let resource = rage_rpf::rpf8::parse_resource_file(&built("p.ydr", &xml).unwrap()).unwrap();
    let drawable = rage_formats::drawable::parse_ydr_rdr2(&resource).unwrap();
    assert_eq!(drawable.textures.unwrap().textures[0].data, texture.data);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_loose_model_comes_back_as_xml() {
    use crate::rdr2::model_xml::{ModelKind, export};
    let dir = scratch("xml-export");
    let (xml, model) = (dir.join("x.ydr.xml"), dir.join("x.ydr"));
    fs::write(&xml, XML).unwrap();
    fs::write(&model, built("p.ydr", &xml).unwrap()).unwrap();
    let read = source_or_loose(Path::new(""), None, model.to_str().unwrap(), false).unwrap();
    assert!(export(&read.resource, ModelKind::Drawable).unwrap().xml.contains("texture=\"cli_test_ab\""));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_fragment_description_needs_a_fragment() {
    let dir = scratch("xml-fragment");
    let xml = dir.join("f.yft.xml");
    let drawable = XML.replace("RDR2Drawable", "Drawable").replace(" version=\"1\"", "");
    let drawable = drawable.split_once("?>").unwrap().1;
    fs::write(&xml, format!("<RDR2Fragment>{drawable}</RDR2Fragment>")).unwrap();
    assert!(is_drawable_xml(&xml));
    assert!(built("p.ydr", &xml).unwrap_err().to_string().contains(".yft"));
    assert!(built("p.yft", &xml).is_err());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn refuses_what_does_not_apply() {
    let dir = scratch("xml-refused");
    let xml = dir.join("b.ydr.xml");
    fs::write(&xml, XML).unwrap();
    assert!(built("p.ydd", &xml).is_err());
    assert!(built("p.ydr", &xml).is_ok());
    // Into a game that is not Red Dead Redemption 2.
    assert!(build(&request(&dir, "p.ydr", &xml)).is_err());
    let shader = Request { shader: Some(1), out_name: Some("p.ydr"), ..request(&dir, "p.ydr", &xml) };
    assert!(build(&shader).is_err());
    assert!(is_drawable_xml(Path::new("a/B.YDR.XML")) && !is_drawable_xml(Path::new("a/b.obj")));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_xml_drawable_goes_into_the_overlay_and_is_undone() {
    let game = scratch("xml-overlay");
    fs::write(game.join("RDR2.exe"), b"").unwrap();
    fs::write(game.join("levels.rpf"), archive("x.ydr", &resource(0))).unwrap();
    let xml = game.join("x.ydr.xml");
    fs::write(&xml, XML).unwrap();
    let vpath = "levels.rpf/x.ydr";
    build(&request(&game, vpath, &xml)).unwrap().install(&game, None, vpath, &xml).unwrap();
    let changed = source(&game, None, vpath, false).unwrap();
    assert_eq!(rdr2::read_at(&changed.resource, w::Place::Main).unwrap().triangle_count(), 1);
    install::undo_last(&game).unwrap();
    assert_eq!(source(&game, None, vpath, false).unwrap().resource.system, vec![0; 16]);
    fs::remove_dir_all(&game).unwrap();
}

#[test]
fn writes_a_skinned_dictionary_from_xml() {
    let item = XML.split_once("<RDR2Drawable version=\"1\">").unwrap().1.strip_suffix("</RDR2Drawable>").unwrap();
    let item = item
        .replace("<Geometries>", "<HasSkin value=\"True\" /><BoneMapping>100 200</BoneMapping><Geometries>")
        .replace(
            "<Semantics>PNT</Semantics><Formats>392</Formats>",
            "<Semantics>PNWIT</Semantics><Formats>39562</Formats>",
        )
        .replace("0 0 1 0\t", "0 0 1 0\t255 0 0 0\t1 0 0 0\t");
    let dictionary =
        format!("<RDR2DrawableDictionary><Drawables><Item>{item}</Item></Drawables></RDR2DrawableDictionary>");
    let dir = scratch("xml-dictionary");
    let xml = dir.join("c.ydd.xml");
    fs::write(&xml, &dictionary).unwrap();
    let file = built("cli_test.ydd", &xml).unwrap();
    let resource = rage_rpf::rpf8::parse_resource_file(&file).unwrap();
    let entries = rage_formats::drawable::parse_ydd_rdr2(&resource).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].0, rage_core::hash::joaat("cli_test"));
    let mesh = &entries[0].1.meshes[0];
    assert_eq!(mesh.bone_tags, [100, 200]);
    assert_eq!((mesh.bone_indices[0], mesh.bone_weights[0]), ([1, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]));

    // The game has bones past the list and skins without HasSkin: only warnings.
    for odd in [dictionary.replace("1 0 0 0\t", "2 0 0 0\t"), dictionary.replace("True", "False")] {
        fs::write(&xml, odd).unwrap();
        let r = Request { out_name: Some("cli_test.ydd"), ..request(Path::new(""), "cli_test.ydd", &xml) };
        assert_eq!(build(&r).unwrap().warnings.len(), 1);
    }
    assert!(built("cli_test.ydr", &xml).is_err());

    // Weights and indices that do not take four bytes each, and a second I without a second W.
    let wide = dictionary.replace("39562", "39442");
    let unpaired =
        dictionary.replace("PNWIT", "PNWIIT").replace("39562", "395662").replace("1 0 0 0\t", "1 0 0 0\t1 0 0 0\t");
    for (bad, message) in [(wide, "four bytes"), (unpaired, "as many")] {
        fs::write(&xml, bad).unwrap();
        let error = built("cli_test.ydd", &xml).unwrap_err();
        assert!(format!("{error:#}").contains(message), "{error:#}");
    }
    fs::remove_dir_all(&dir).unwrap();
}
