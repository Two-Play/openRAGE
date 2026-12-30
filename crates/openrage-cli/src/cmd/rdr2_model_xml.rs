//! Red Dead Redemption 2 models as XML: `openrage xml`.

use crate::*;
use openrage_app::rdr2::model_xml::{self, ModelKind};

/// The Red Dead Redemption 2 file at `path`: a loose resource file, else a path in the game.
fn read(game_dir: &Path, path: &str, keys: Option<Arc<GtaVKeys>>) -> Result<rage_resource::Resource> {
    // Said before the file is read, which another game's may not even be.
    let refused = || anyhow::anyhow!("{path}: only files of Red Dead Redemption 2 can be written as this XML");
    if !Path::new(path).is_file() {
        let node = rage_mods::resolve(game_dir, path, keys.clone())?.0;
        if !matches!(node, Node::Rpf8File(..) | Node::PlainFile(_)) {
            return Err(refused());
        }
    }
    let found = openrage_app::obj::replace::source_or_loose(game_dir, keys, path, false)?;
    found.rsc8.as_ref().ok_or_else(refused)?;
    Ok(found.resource)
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
