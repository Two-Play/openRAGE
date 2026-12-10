//! Reading every archive of a GTA V game once for a catalogue: each archive
//! on its own thread, base game first and updates last (their entries win).

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use rage_crypto::GtaVKeys;
use rage_rpf::{EntryId, Rpf7, vfs};
use rayon::prelude::*;

/// What one archive file adds to a catalogue's findings.
pub(super) type Visit<T> = dyn Fn(&Rpf7, EntryId, &str, &mut T) + Sync;

/// What every archive of the game holds, one finding per archive, in the
/// order the game reads them.
pub(super) fn archives<T: Default + Send>(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, visit: &Visit<T>) -> Vec<T> {
    let mut rpfs = Vec::new();
    crate::detect::collect_rpfs(game_dir, &mut rpfs);
    rpfs.sort_by_key(|p| (p.strip_prefix(game_dir).is_ok_and(|r| r.starts_with("update")), p.clone()));
    rpfs.par_iter()
        .map(|path| {
            let rel = path.strip_prefix(game_dir).unwrap_or(path).to_string_lossy().replace('\\', "/");
            let mut found = T::default();
            if let Ok(rpf) = Rpf7::open(path, keys.clone()) {
                vfs::walk(&rpf, Rpf7::ROOT, &rel, true, &mut |a, id, p| visit(a, id, p, &mut found), &mut |_| {});
            }
            found
        })
        .collect()
}

/// A metadata file of an archive as XML (`.meta` as it is, `.ymt` converted).
pub(super) fn xml(a: &Rpf7, id: EntryId) -> Option<String> {
    let data = a.read(id).ok()?;
    crate::metadata::from_bytes(&data).ok().map(|x| x.text)
}

/// Adds the English text labels of a `.gxt2` to `texts`.
pub(super) fn add_texts(a: &Rpf7, id: EntryId, path: &str, texts: &mut HashMap<u32, String>) {
    if !path.to_ascii_lowercase().ends_with(".gxt2") || !super::vehicles::english_text(path) {
        return;
    }
    if let Ok(entries) = a.read(id).map_err(anyhow::Error::from).and_then(|d| Ok(rage_formats::gxt2::parse(&d)?)) {
        texts.extend(entries.into_iter().map(|e| (e.hash, e.text)));
    }
}

/// The file name and the name of the archive or folder it lies in, lower case:
/// `…/weapons.rpf/w_pi_pistol.ydr` → (`w_pi_pistol.ydr`, `weapons.rpf`).
pub(super) fn file_and_parent(path: &str) -> (String, String) {
    let lower = path.to_ascii_lowercase();
    let mut segments = lower.rsplit('/');
    let file = segments.next().unwrap_or_default().to_owned();
    (file, segments.next().unwrap_or_default().to_owned())
}

/// Model paths by name, in reading order: the last is the newest, the others
/// come after it, newest first.
pub(super) fn newest(paths: Option<&[String]>) -> (Option<String>, Vec<String>) {
    let Some(paths) = paths else { return (None, Vec::new()) };
    (paths.last().cloned(), paths.iter().rev().skip(1).cloned().collect())
}

/// Joins the model paths of `other` into `into`, keeping the reading order.
pub(super) fn merge_models(into: &mut HashMap<String, Vec<String>>, other: HashMap<String, Vec<String>>) {
    for (name, paths) in other {
        into.entry(name).or_default().extend(paths);
    }
}
