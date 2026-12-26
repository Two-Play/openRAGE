//! Red Dead Redemption 2 models as XML: `openrage xml`.

use crate::*;
use openrage_app::rdr2::model_xml::{self, ModelKind};

use super::rdr2_model::read_template;

/// The model at `path`: a loose resource file, else a path in the game.
fn read(game_dir: &Path, path: &str, keys: Option<Arc<GtaVKeys>>) -> Result<rage_resource::Resource> {
    let loose = Path::new(path);
    if loose.is_file() {
        let file = fs::read(loose).with_context(|| format!("reading {path}"))?;
        return rage_rpf::rpf8::parse_stream_file(&file).with_context(|| format!("{path} is not a resource file"));
    }
    let node = rage_mods::resolve(game_dir, path, keys)?.0;
    Ok(read_template(node, path)?.1)
}

/// The XML of a `.ydr`, `.ydd` or `.yft`. With `out`, textures of its own go into a folder next to it, named
/// like the file up to its first dot, where the XML's importers look for them.
pub(crate) fn cmd_model_xml(
    game_dir: &Path,
    path: &str,
    kind: ModelKind,
    out: Option<&Path>,
    keys: Option<Arc<GtaVKeys>>,
) -> Result<()> {
    let export = model_xml::export(&read(game_dir, path, keys)?, kind)?;
    export.left_out.iter().for_each(|note| eprintln!("warning: {note}"));
    let Some(file) = out else {
        if !export.textures.is_empty() {
            eprintln!("warning: {} textures of its own are only written with --out", export.textures.len());
        }
        outln!("{}", export.xml.trim_end());
        return Ok(());
    };
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let stem = name.split('.').next().unwrap_or_default();
    let problems = export.save(file, &file.with_file_name(stem))?;
    problems.iter().for_each(|e| eprintln!("warning: {e}"));
    outln!("Wrote {} ({}, {} textures)", file.display(), human(export.xml.len() as u64), export.textures.len());
    Ok(())
}
