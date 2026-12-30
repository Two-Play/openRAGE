//! The "Export to …" and "Import …" entries of a file's context menu: which formats a file can be turned into and
//! taken back from, by the table of file types. The menu shows them in the table's order of formats, titled by
//! `ExportNames` in `windows/export_names.slint`.

use crate::*;

/// The format an action of the context menu (`export:png`, `import:xml`, …) is about.
pub(crate) fn format_of(action: &str, prefix: &str) -> Option<Format> {
    let key = action.strip_prefix(prefix)?.strip_prefix(':')?;
    Format::ALL.into_iter().find(|f| f.key() == key)
}

/// What a file of the list can be exported to. Folders and archives have none of their own (their "Export to"
/// menu converts what they hold); nor have files removed by a mod, the entries of an opened audio container (they have
/// their own export), or the history's packages.
pub(crate) fn of(listing: &Listing, item: &Item) -> Vec<Format> {
    match listing.location {
        Location::Textures { .. } => vec![Format::Png, Format::Dds],
        Location::Audio { .. } | Location::History => Vec::new(),
        // A person put together from the parts in a folder.
        _ if item.kind == ItemKind::Ped && item.mark != Some(Mark::Removed) => vec![Format::Gltf],
        _ => file_types::exports(item).to_vec(),
    }
}

/// What a file's contents can be imported from. Textures are replaced one by one in the opened file, as a picture does
/// not say which it is for; WAV files are named after the sounds they are for.
pub(crate) fn imports_of(listing: &Listing, item: &Item) -> Vec<Format> {
    if matches!(listing.location, Location::Textures { .. } | Location::Audio { .. } | Location::History) {
        return Vec::new();
    }
    imports_in(archive_ops::is_archive_folder(&listing.location), item)
}

/// What a file's contents can be imported from where it is: a new model is written into an archive.
pub(crate) fn imports_in(archive: bool, item: &Item) -> Vec<Format> {
    let offered = |f: &Format| match f {
        Format::Png | Format::Dds => false,
        Format::Wav => archive,
        _ => archive || import_as::of(item, *f).is_some(),
    };
    file_types::imports(item).iter().copied().filter(offered).collect()
}

/// The menu entries for `formats`: `prefix` is `export` or `import`.
fn actions(prefix: &str, formats: Vec<Format>) -> ModelRc<SharedString> {
    if formats.is_empty() {
        return ModelRc::default();
    }
    let actions: Vec<SharedString> = formats.into_iter().map(|f| format!("{prefix}:{}", f.key()).into()).collect();
    ModelRc::new(VecModel::from(actions))
}

/// The "Export to …" entries of the row of an item.
pub(crate) fn export_actions(listing: &Listing, item: &Item) -> ModelRc<SharedString> {
    actions("export", of(listing, item))
}

/// The "Import …" entries of the row of an item.
pub(crate) fn import_actions(listing: &Listing, item: &Item) -> ModelRc<SharedString> {
    actions("import", imports_of(listing, item))
}

#[cfg(test)]
mod tests;
