//! Search hits and changes resolved the way their folder lists them: the same item (kind, details) and the same
//! preview source that selecting the file in its folder gives, so one preview path serves both.

use super::{PreviewSource, disk_source};
use crate::*;

/// What a hit is in its folder.
pub(super) struct Resolved {
    /// The folder's item for the file, with the hit's path.
    pub item: Item,
    /// Where its preview comes from; none for a folder.
    pub source: Option<PreviewSource>,
}

/// Looks the hit's file up in its folder (one path is resolved, the folder is not listed). `None` when the
/// folder cannot be resolved or does not have the file; the caller then falls back to the path alone.
pub(super) fn resolve(game_dir: &Path, vpath: &str, keys: Option<Arc<GtaVKeys>>, overlay: bool) -> Option<Resolved> {
    let vpath = browser::normalize(vpath);
    let parent = browser::parent(&vpath)?;
    let name = vpath.rsplit('/').next()?;
    let (node, origin) = browser::resolve(game_dir, &parent, keys, overlay).ok()?;
    let found = match node {
        Node::Dir(dir) => in_folder(game_dir, &vpath, (&dir, origin), overlay),
        Node::ArchiveDir(rpf, dir) => in_archive(rpf, dir, name),
        Node::Rpf8Dir(rpf, dir) => in_rpf8(rpf, &browser::join(&dir, name)),
        Node::Rpf9Dir(rpf, dir) => in_rpf9(rpf, &browser::join(&dir, name)),
        Node::Gta4Dir(a, dir) => in_gta4(a, dir, name),
        _ => None,
    };
    found.map(|(item, source)| Resolved { item: Item { vpath: Some(vpath), ..item }, source })
}

type Found = (Item, Option<PreviewSource>);

/// A file or folder on disk: the one in the mods folder when the overlay is on and it has one.
fn in_folder(game_dir: &Path, vpath: &str, (dir, origin): (&Path, Origin), overlay: bool) -> Option<Found> {
    let name = vpath.rsplit('/').next()?;
    let modded = (overlay && origin != Origin::Mods && !rage_mods::overlay::is_rdr2(game_dir))
        .then(|| rage_mods::mods_dir(game_dir).and_then(|mods| vfs::find_case_insensitive(&mods, vpath)))
        .flatten();
    let path = modded.or_else(|| vfs::match_case_insensitive(dir, name))?;
    let item =
        browser::disk_item(path.file_name()?.to_string_lossy().into_owned(), &std::fs::metadata(&path).ok()?, &path);
    let source = disk_source(path.parent()?, &item);
    Some((item, source))
}

fn in_archive(rpf: Arc<Rpf7>, dir: EntryId, name: &str) -> Option<Found> {
    let id = rpf.find_child(dir, name)?;
    let item = browser::archive_item(&rpf, id);
    let source = (item.kind != ItemKind::Dir).then(|| PreviewSource::Entry(rpf, id));
    Some((item, source))
}

fn in_rpf8(rpf: Arc<rage_rpf::Rpf8>, path: &str) -> Option<Found> {
    if let Some(i) = rpf.find(path) {
        return Some((browser::rpf8_item(&rpf, i)?, Some(PreviewSource::Rpf8(rpf, i))));
    }
    rpf.is_dir(path).then(|| (browser::dir_item(last(path)), None))
}

fn in_rpf9(rpf: Arc<rage_rpf::Rpf9>, path: &str) -> Option<Found> {
    let entries = rpf.entries().ok()?;
    if let Some(i) = rpf.find(&entries, path) {
        return Some((browser::rpf9_item(&rpf, entries.get(i)?), Some(PreviewSource::Rpf9(rpf, i))));
    }
    rpf.is_dir(&entries, path).then(|| (browser::dir_item(last(path)), None))
}

fn in_gta4(a: Arc<rage_rpf::Gta4Archive>, dir: rage_rpf::Gta4EntryId, name: &str) -> Option<Found> {
    let id = a.find_child(dir, name)?;
    let item = browser::gta4_item(&a, id);
    let source = (item.kind != ItemKind::Dir).then(|| PreviewSource::Gta4(a, id));
    Some((item, source))
}

fn last(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_owned()
}

/// The node a file source reads, to look for the matching line of a text hit.
pub(super) fn source_node(source: &PreviewSource) -> Option<Node> {
    match source {
        PreviewSource::Entry(rpf, id) => Some(Node::ArchiveFile(Arc::clone(rpf), *id)),
        PreviewSource::Rpf8(rpf, i) => Some(Node::Rpf8File(Arc::clone(rpf), *i)),
        PreviewSource::Rpf9(rpf, i) => Some(Node::Rpf9File(Arc::clone(rpf), *i)),
        PreviewSource::Gta4(a, id) => Some(Node::Gta4File(Arc::clone(a), *id)),
        PreviewSource::DiskFile(path) => Some(Node::PlainFile(path.clone())),
        _ => None,
    }
}
