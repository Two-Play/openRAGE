//! Every GTA IV model and texture dictionary as openFormats and back.

use std::collections::HashMap;

use super::*;
use openrage_app::openformats::{ImportOptions, Kind, export, gta4_file, import_with};
use rage_resource::ResourceError;

check_stats! {
    OpenFormatsStats {
        files: usize,
        text: usize,
        written: usize,
        refused: usize,
    }
}

fn check(a: &Gta4Archive, id: Gta4EntryId, p: &str, s: &mut OpenFormatsStats) {
    let name = &a.entry(id).name;
    if a.entry(id).resource_type().is_none() || Kind::of_game_file(name).is_none() {
        return;
    }
    s.files += 1;
    let result = a.read(id).map_err(Into::into).and_then(|raw| round_trip(&raw, name, s));
    if let Err(e) = result {
        s.errors.push(format!("{p}: {e:#}"));
    }
}

/// The files read back must change nothing. Imported anyway, with every mesh
/// written anew, they must change nothing about the new file either.
fn round_trip(raw: &[u8], name: &str, s: &mut OpenFormatsStats) -> Result<()> {
    let (res, flags) = gta4_file(raw, name)?;
    let files = export(&res, name)?;
    let map: HashMap<&str, &[u8]> = files.iter().map(|f| (f.path.as_str(), f.data.as_slice())).collect();
    let src = |p: &str| -> Result<Vec<u8>, ResourceError> {
        map.get(p).map(|d| d.to_vec()).ok_or_else(|| ResourceError::Format(format!("{p} was not written")))
    };
    let main = files.last().context("nothing was written")?.path.as_str();
    let same = import_with(&res, flags, name, &src, main, ImportOptions::default())?;
    if same.file.is_some() {
        bail!("the text is not the model: {}", same.notes.join("; "));
    }
    s.text += 1;
    if Kind::of_game_file(name) == Some(Kind::Textures) {
        return Ok(());
    }
    let anew = match import_with(&res, flags, name, &src, main, ImportOptions { always_rebuild_meshes: true }) {
        Ok(anew) => anew,
        // What the model writer says it cannot do is no error, but counted.
        Err(e) if format!("{e:#}").contains("cannot be written") || format!("{e:#}").contains("not numbers") => {
            s.refused += 1;
            return Ok(());
        }
        Err(e) => return Err(e.context("imported")),
    };
    // A model without meshes has nothing to write.
    let Some(file) = anew.file else { return Ok(()) };
    let (new, flags) = gta4_file(&file, name)?;
    let again = import_with(&new, flags, name, &src, main, ImportOptions::default())?;
    if again.file.is_some() {
        bail!("the model written anew is another one: {}", again.notes.join("; "));
    }
    s.written += 1;
    Ok(())
}

/// `openrage verify --models --openformats` for GTA IV.
pub(crate) fn cmd_verify_gta4_openformats(game_dir: &Path, within: &str) -> Result<()> {
    let (starts, open_errors) = gta4_starts(game_dir, within)?;
    let started = Instant::now();
    let (t, errors) = check_gta4_entries(&starts, open_errors, not_dir, check);
    print_failures(&errors, 50);
    outln!(
        "{} models and texture dictionaries: {} as openFormats and back the same, {} models written anew from the text \
         and the same, {} beyond the model writer, {} errors ({:.1}s)",
        t.files,
        t.text,
        t.written,
        t.refused,
        errors.len(),
        started.elapsed().as_secs_f32()
    );
    fail_on_errors(&errors)
}
