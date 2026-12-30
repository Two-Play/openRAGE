//! Drawables (`.ydr`) and drawable dictionaries (`.ydd`) of Red Dead Redemption 2 built from an `RDR2Drawable`
//! or `RDR2DrawableDictionary` XML file, not from a model on an existing one. An `RDR2Fragment` XML file goes into
//! a fragment (`.yft`) that exists.

use std::path::Path;

use anyhow::{Context, Result, bail};
use rage_formats::drawable::{Drawable, parse_fragment_rdr2, parse_ydd_rdr2, parse_ydr_rdr2};
use rage_formats::texture::Texture;
use rage_formats::ydr_xml;
use rage_resource::Resource;

use super::{Replacement, Request, ext_of, source_or_loose};

/// Whether `file` is a description (`*.ydr.xml`, `*.ydd.xml`, `*.yft.xml`).
pub fn is_drawable_xml(file: &Path) -> bool {
    let name = file.to_string_lossy().to_ascii_lowercase();
    [".ydr.xml", ".ydd.xml", ".yft.xml"].iter().any(|end| name.ends_with(end))
}

/// Whether the description is of a fragment, which needs one to go into.
fn is_fragment(xml: &Path) -> bool {
    xml.to_string_lossy().to_ascii_lowercase().ends_with(".yft.xml")
}

/// Whether the description is of a dictionary.
fn is_dictionary(xml: &Path) -> bool {
    xml.to_string_lossy().to_ascii_lowercase().ends_with(".ydd.xml")
}

fn check(r: &Request) -> Result<()> {
    let extension = match (is_dictionary(r.file), is_fragment(r.file)) {
        (true, _) => "ydd",
        (_, true) => "yft",
        _ => "ydr",
    };
    if ext_of(r.vpath) != extension {
        bail!("{}: a .{extension}.xml description can only become a .{extension}", r.vpath);
    }
    if !r.lods.is_empty() || r.shader.is_some() || r.collision.is_some() || r.drawable.is_some() || r.donor.is_some() {
        bail!(
            "detail levels, shader, collision, drawable and donor (--lod, --shader, --collision, --drawable, --donor) \
             do not apply to an XML drawable: the XML has them"
        );
    }
    if r.out_name.is_none() && !rage_mods::overlay::is_rdr2(r.game_dir) {
        bail!("an XML drawable is a Red Dead Redemption 2 one: the game here is another");
    }
    Ok(())
}

impl Replacement {
    /// Says what of the description is not written, and what looks like a mistake.
    fn ignored(&mut self, drawable: &ydr_xml::Drawable) {
        let odd = ydr_xml::skin_warnings(drawable);
        self.warnings.extend(odd.into_iter().map(|w| format!("{w}; it is written as it is")));
        if !drawable.ignored.is_empty() {
            let parts = drawable.ignored.join(", ");
            self.warnings.push(format!("the XML has parts the writer does not use yet and leaves out: {parts}"));
        }
    }

    fn read_back(&mut self, drawable: &Drawable) {
        self.lines.push(format!(
            "{} shader(s), {} mesh(es), {} vertices, {} triangles after reading back",
            drawable.shaders.len(),
            drawable.meshes.len(),
            drawable.vertex_count(),
            drawable.triangle_count()
        ));
    }
}

/// The DDS files of the textures a drawable embeds, in the folder named as the XML file without `.ydr.xml` /
/// `.ydd.xml`.
fn load_textures(xml: &Path, names: &[String]) -> Result<Vec<Texture>> {
    let file = xml.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let folder = xml.with_file_name(&file[..file.len().saturating_sub(".ydr.xml".len())]);
    let load = |name: &String| {
        if name.contains(['/', '\\', ':']) || name == ".." {
            bail!("{name:?} is no name for a texture");
        }
        let path = folder.join(format!("{name}.dds"));
        let data = std::fs::read(&path).with_context(|| format!("reading the embedded texture {}", path.display()))?;
        rage_formats::dds::from_dds(name, &data).with_context(|| format!("reading {}", path.display()))
    };
    names.iter().map(load).collect()
}

/// The resource the XML describes.
fn resource(r: &Request, out: &mut Replacement) -> Result<Resource> {
    let xml = r.file;
    let text = std::fs::read_to_string(xml).with_context(|| format!("reading {}", xml.display()))?;
    let invalid = |e: String| anyhow::anyhow!("{}: {e}", xml.display());
    let context = || format!("building {}", xml.display());
    if !is_dictionary(xml) {
        let mut drawable = ydr_xml::parse_ydr_xml(&text).map_err(invalid)?;
        drawable.textures = load_textures(xml, &drawable.embedded)?;
        out.ignored(&drawable);
        return ydr_xml::build_ydr_rdr2(&drawable).with_context(context);
    }
    let mut entries = ydr_xml::parse_ydd_xml(&text).map_err(invalid)?;
    for e in &mut entries {
        e.drawable.textures = load_textures(xml, &e.drawable.embedded)?;
    }
    entries.iter().for_each(|e| out.ignored(&e.drawable));
    let stem = Path::new(r.out_name.unwrap_or(r.vpath)).file_stem();
    let stem = stem.map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    if let [only] = entries.as_slice()
        && only.hash != rage_core::hash::joaat(&stem)
    {
        out.warnings.push(format!("the drawable is not named {stem}; the game finds a ped part by its file's name"));
    }
    ydr_xml::build_ydd_rdr2(&entries).with_context(context)
}

/// The fragment at the request's path with the drawable the XML describes, read back.
fn fragment(r: &Request) -> Result<Replacement> {
    let xml = r.file;
    let text = std::fs::read_to_string(xml).with_context(|| format!("reading {}", xml.display()))?;
    let drawable = ydr_xml::parse_yft_xml(&text).map_err(|e| anyhow::anyhow!("{}: {e}", xml.display()))?;
    let mut out = Replacement::default();
    out.ignored(&drawable);
    let template = source_or_loose(r.game_dir, r.keys.clone(), r.vpath, r.from_original)?;
    let Some(file) = &template.rsc8 else { bail!("{} is not a fragment of Red Dead Redemption 2", r.vpath) };
    let written = ydr_xml::replace_yft_rdr2(&template.resource, &drawable)
        .with_context(|| format!("building {}", xml.display()))?;
    let bytes = rage_rpf::rpf8::resource_file_with_pages(file, &written).context("building the resource file")?;
    let back = rage_rpf::rpf8::parse_resource_file(&bytes).context("the written file does not read back")?;
    out.read_back(&parse_fragment_rdr2(&back)?.drawable);
    out.file = bytes;
    Ok(out)
}

/// The file the XML describes, read back the way the game's files are read.
pub(super) fn build(r: &Request) -> Result<Replacement> {
    check(r)?;
    if is_fragment(r.file) {
        return fragment(r);
    }
    let mut out = Replacement::default();
    let resource = resource(r, &mut out)?;
    let bytes = rage_rpf::rpf8::stream_file(&resource, false).context("building the resource file")?;
    let back = rage_rpf::rpf8::parse_resource_file(&bytes).context("the written file does not read back")?;
    if is_dictionary(r.file) {
        parse_ydd_rdr2(&back)?.iter().for_each(|(_, d)| out.read_back(d));
    } else {
        out.read_back(&parse_ydr_rdr2(&back)?);
    }
    out.file = bytes;
    Ok(out)
}
