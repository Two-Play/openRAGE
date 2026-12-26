//! Drawables (`.ydr`) and drawable dictionaries (`.ydd`) of Red Dead Redemption 2 built from an `RDR2Drawable`
//! or `RDR2DrawableDictionary` XML file, not from a model on an existing one.

use std::path::Path;

use anyhow::{Context, Result, bail};
use rage_formats::drawable::{Drawable, parse_ydd_rdr2, parse_ydr_rdr2};
use rage_formats::ydr_xml;
use rage_resource::Resource;

use super::{Replacement, Request, ext_of};

/// Whether `file` is a drawable or dictionary description (`*.ydr.xml`, `*.ydd.xml`).
pub fn is_drawable_xml(file: &Path) -> bool {
    let name = file.to_string_lossy().to_ascii_lowercase();
    name.ends_with(".ydr.xml") || name.ends_with(".ydd.xml")
}

/// Whether the description is of a dictionary.
fn is_dictionary(xml: &Path) -> bool {
    xml.to_string_lossy().to_ascii_lowercase().ends_with(".ydd.xml")
}

fn check(r: &Request) -> Result<()> {
    let extension = if is_dictionary(r.file) { "ydd" } else { "ydr" };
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
    /// Says what of the description is not written.
    fn ignored(&mut self, drawable: &ydr_xml::Drawable) {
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

/// The resource the XML describes.
fn resource(r: &Request, out: &mut Replacement) -> Result<Resource> {
    let xml = r.file;
    let text = std::fs::read_to_string(xml).with_context(|| format!("reading {}", xml.display()))?;
    let invalid = |e: String| anyhow::anyhow!("{}: {e}", xml.display());
    let context = || format!("building {}", xml.display());
    if !is_dictionary(xml) {
        let drawable = ydr_xml::parse_ydr_xml(&text).map_err(invalid)?;
        out.ignored(&drawable);
        return ydr_xml::build_ydr_rdr2(&drawable).with_context(context);
    }
    let entries = ydr_xml::parse_ydd_xml(&text).map_err(invalid)?;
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

/// The file the XML describes, read back the way the game's files are read.
pub(super) fn build(r: &Request) -> Result<Replacement> {
    check(r)?;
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
