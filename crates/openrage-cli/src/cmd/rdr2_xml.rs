//! `replace-model` with an `RDR2Drawable` XML file: a Red Dead Redemption 2
//! drawable (`.ydr`) built from the description, not from an OBJ on an
//! existing one.

use crate::*;

use super::edit::ReplaceOptions;

/// Whether `file` is a drawable description (`*.ydr.xml`).
pub(super) fn is_drawable_xml(file: &Path) -> bool {
    file.to_string_lossy().to_ascii_lowercase().ends_with(".ydr.xml")
}

fn check_options(vpath: &str, o: &ReplaceOptions) -> Result<()> {
    if !vpath.to_ascii_lowercase().ends_with(".ydr") {
        bail!("{vpath}: an XML drawable description can only become a drawable (.ydr)");
    }
    if o.mods {
        bail!("--mods is not available for XML drawables yet: write the file with --out");
    }
    if !o.lods.is_empty() || o.shader.is_some() || o.collision.is_some() || o.drawable.is_some() || o.donor.is_some() {
        bail!("--lod, --shader, --collision, --drawable and --donor do not apply to an XML drawable: the XML has them");
    }
    Ok(())
}

/// The drawable the XML describes, as a file.
fn build_file(xml: &Path) -> Result<Vec<u8>> {
    let text = fs::read_to_string(xml).with_context(|| format!("reading {}", xml.display()))?;
    let drawable =
        rage_formats::ydr_xml::parse_ydr_xml(&text).map_err(|e| anyhow::anyhow!("{}: {e}", xml.display()))?;
    if !drawable.ignored.is_empty() {
        eprintln!(
            "warning: {} has parts the writer does not use yet and leaves out: {}",
            xml.display(),
            drawable.ignored.join(", ")
        );
    }
    let resource =
        rage_formats::ydr_xml::build_ydr_rdr2(&drawable).with_context(|| format!("building {}", xml.display()))?;
    let bytes = rage_rpf::rpf8::stream_file(&resource, false).context("building the resource file")?;
    let back = rage_rpf::rpf8::parse_resource_file(&bytes).context("the written file does not read back")?;
    let read = rage_formats::drawable::parse_ydr_rdr2(&back)?;
    outln!(
        "{} shader(s), {} mesh(es), {} vertices, {} triangles after reading back",
        read.shaders.len(),
        read.meshes.len(),
        read.vertex_count(),
        read.triangle_count()
    );
    Ok(bytes)
}

pub(crate) fn replace_rdr2_drawable_from_xml(vpath: &str, xml: &Path, o: &ReplaceOptions) -> Result<()> {
    check_options(vpath, o)?;
    let Some(out) = o.out else { bail!("--out is needed") };
    let bytes = build_file(xml)?;
    fs::write(out, &bytes).with_context(|| format!("writing {}", out.display()))?;
    outln!("Saved {} ({})", out.display(), human(bytes.len() as u64));
    Ok(())
}

#[cfg(test)]
mod tests {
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

    fn scratch(name: &str) -> PathBuf {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/openrage-cli-rdr2-xml");
        fs::create_dir_all(&dir).unwrap();
        dir.join(format!("{}-{name}", std::process::id()))
    }

    fn options(out: Option<&Path>) -> ReplaceOptions<'_> {
        ReplaceOptions {
            out,
            mods: false,
            shader: None,
            lods: &[],
            textures: true,
            drawable: None,
            collision: None,
            donor: None,
        }
    }

    #[test]
    fn writes_a_drawable_from_xml_that_reads_back() {
        let (xml, out) = (scratch("a.ydr.xml"), scratch("a.ydr"));
        fs::write(&xml, XML).unwrap();
        replace_rdr2_drawable_from_xml("new_prop.ydr", &xml, &options(Some(&out))).unwrap();
        let file = fs::read(&out).unwrap();
        let resource = rage_rpf::rpf8::parse_resource_file(&file).unwrap();
        let drawable = rage_formats::drawable::parse_ydr_rdr2(&resource).unwrap();
        assert_eq!((drawable.shaders.len(), drawable.meshes.len(), drawable.meshes[0].positions.len()), (1, 1, 3));
        assert_eq!(drawable.shaders[0].textures, vec!["cli_test_ab".to_string()]);
        let _ = (fs::remove_file(&xml), fs::remove_file(&out));
    }

    #[test]
    fn refuses_what_does_not_apply() {
        let out = scratch("b.ydr");
        let xml = scratch("b.ydr.xml");
        assert!(replace_rdr2_drawable_from_xml("p.ydd", &xml, &options(Some(&out))).is_err());
        let mods = ReplaceOptions { mods: true, ..options(None) };
        assert!(replace_rdr2_drawable_from_xml("p.ydr", &xml, &mods).is_err());
        assert!(replace_rdr2_drawable_from_xml("p.ydr", &xml, &options(None)).is_err());
        assert!(is_drawable_xml(Path::new("a/B.YDR.XML")) && !is_drawable_xml(Path::new("a/b.obj")));
    }
}
