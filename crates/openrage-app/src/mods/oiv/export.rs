//! What goes into a new package: the changes of the mods folder, a folder laid
//! out like the game, or a DLC pack (see [`crate::dlc_pack`]).

use std::fs;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use rage_crypto::GtaVKeys;
use rage_mods::{Change, ChangeKind, CompareMode};
use rage_rpf::vfs::{self, Node};
use rage_rpf::{EntryId, Rpf7};

use super::build::PackageBuilder;
use super::package::Append;
use crate::batch::Game;

/// The list of DLC packs; new entries in it become XML additions, not a
/// replaced file, so the package does not undo other mods' packs.
const DLCLIST: &str = "update/update.rpf/common/data/dlclist.xml";
const DLCLIST_PATHS: &str = "/SMandatoryPacksData/Paths";
/// Files that file managers leave in folders.
const SKIPPED: [&str; 3] = ["desktop.ini", "thumbs.db", ".ds_store"];

/// The changes of the mods folder that a package can carry, for choosing
/// (redundant copies of game files are left out).
pub fn mod_changes(
    game_dir: &Path,
    keys: Option<Arc<GtaVKeys>>,
    progress: &mut dyn FnMut(usize, usize, &str),
) -> Result<Vec<Change>> {
    if Game::of(game_dir) != Game::Gta5 {
        bail!("packages can only be made for GTA V");
    }
    let mut changes = rage_mods::list_changes(game_dir, keys, CompareMode::Quick, progress);
    changes.retain(|c| c.kind != ChangeKind::IdenticalCopy);
    Ok(changes)
}

/// Puts `changes` (from [`mod_changes`]) into the package; returns warnings.
pub fn add_changes(
    builder: &mut PackageBuilder,
    game_dir: &Path,
    keys: Option<Arc<GtaVKeys>>,
    changes: &[Change],
) -> Result<Vec<String>> {
    let mods = rage_mods::mods_dir(game_dir).context("the game has no mods folder")?;
    let mut warnings = Vec::new();
    for change in changes {
        match change.kind {
            ChangeKind::IdenticalCopy => {}
            ChangeKind::Removed => builder.delete(&change.vpath)?,
            ChangeKind::Modified if change.vpath.eq_ignore_ascii_case(DLCLIST) => {
                add_list_change(builder, game_dir, &mods, keys.clone(), &mut warnings)?
            }
            ChangeKind::NewFile if is_archive(&change.vpath) => {
                // A new archive is created by the package, so it goes into the mods folder.
                builder.create_archive(&change.vpath)?;
                add_from(builder, &mods, &change.vpath, keys.clone())?
            }
            ChangeKind::NewFile | ChangeKind::ReplacedFile => add_whole_file(builder, &mods, &change.vpath)?,
            ChangeKind::Added | ChangeKind::Modified => add_from(builder, &mods, &change.vpath, keys.clone())?,
        }
    }
    Ok(warnings)
}

fn is_archive(vpath: &str) -> bool {
    vpath.to_ascii_lowercase().ends_with(".rpf")
}

/// A file of the mods folder as it is (an archive too, unopened).
fn add_whole_file(builder: &mut PackageBuilder, mods: &Path, rel: &str) -> Result<()> {
    let path = vfs::find_case_insensitive(mods, rel).with_context(|| format!("{rel} is not in the mods folder"))?;
    builder.add_file(rel, &path)
}

/// Adds what is at `vpath` in the mods folder: a file, or every file of a folder.
fn add_from(builder: &mut PackageBuilder, mods: &Path, vpath: &str, keys: Option<Arc<GtaVKeys>>) -> Result<()> {
    match vfs::resolve(mods, vpath, keys).with_context(|| format!("reading {vpath} in the mods folder"))? {
        Node::ArchiveFile(rpf, id) => builder.add(vpath, rpf.read(id)?),
        Node::ArchiveDir(rpf, id) => add_archive_dir(builder, &rpf, id, vpath),
        Node::PlainFile(path) => builder.add_file(vpath, &path),
        _ => Ok(()),
    }
}

fn add_archive_dir(builder: &mut PackageBuilder, rpf: &Rpf7, dir: EntryId, vpath: &str) -> Result<()> {
    for id in rpf.children(dir) {
        let path = format!("{vpath}/{}", rpf.entry(id).name);
        if rpf.entry(id).is_dir() {
            add_archive_dir(builder, rpf, id, &path)?;
        } else {
            builder.add(&path, rpf.read(id)?)?;
        }
    }
    Ok(())
}

/// The `<Item>` texts of a list such as `dlclist.xml`.
fn items(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<Item>") {
        let after = &rest[start + 6..];
        let Some(end) = after.find("</Item>") else { break };
        out.push(after[..end].trim().to_owned());
        rest = &after[end + 7..];
    }
    out
}

fn read_text(root: &Path, vpath: &str, keys: Option<Arc<GtaVKeys>>) -> Result<String> {
    match vfs::resolve(root, vpath, keys)? {
        Node::ArchiveFile(rpf, id) => Ok(String::from_utf8_lossy(&rpf.read(id)?).into_owned()),
        _ => bail!("{vpath} is not a file in an archive"),
    }
}

/// The changed `dlclist.xml`: its new packs as XML additions; replaced as a
/// whole if packs were also taken out.
fn add_list_change(
    builder: &mut PackageBuilder,
    game_dir: &Path,
    mods: &Path,
    keys: Option<Arc<GtaVKeys>>,
    warnings: &mut Vec<String>,
) -> Result<()> {
    let ours = items(&read_text(mods, DLCLIST, keys.clone())?);
    let game = items(&read_text(game_dir, DLCLIST, keys.clone())?);
    let lower = |v: &[String]| v.iter().map(|s| s.to_ascii_lowercase()).collect::<Vec<_>>();
    let (ours_lower, game_lower) = (lower(&ours), lower(&game));
    if game_lower.iter().any(|g| !ours_lower.contains(g)) {
        warnings.push("dlclist.xml also lost packs of the game, so the package replaces the whole list".to_owned());
        return add_from(builder, mods, DLCLIST, keys);
    }
    for (item, lower) in ours.iter().zip(&ours_lower) {
        if !game_lower.contains(lower) {
            builder.xml_add(DLCLIST, DLCLIST_PATHS, Append::Last, &format!("<Item>{item}</Item>"))?;
        }
    }
    Ok(())
}

/// Puts a folder laid out like the game into the package: `update/update.rpf/
/// common/data/x.meta` goes into that file of that archive. A folder named
/// `*.rpf` stands for an archive, which the package creates if the game (when
/// known) does not have it; a file named `*.rpf` is put in as it is.
pub fn add_folder(builder: &mut PackageBuilder, folder: &Path, game_dir: Option<&Path>) -> Result<usize> {
    if !folder.is_dir() {
        bail!("{} is not a folder", folder.display());
    }
    let count = walk(builder, folder, "", game_dir)?;
    if count == 0 {
        bail!("{} has no files", folder.display());
    }
    Ok(count)
}

fn walk(builder: &mut PackageBuilder, dir: &Path, prefix: &str, game_dir: Option<&Path>) -> Result<usize> {
    let mut items: Vec<_> =
        fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))?.collect::<Result<_, _>>()?;
    items.sort_by_key(|e| e.file_name());
    let mut count = 0;
    for item in items {
        let path = item.path();
        let name = item.file_name();
        let name = name.to_str().with_context(|| format!("{}: the name is not valid UTF-8", path.display()))?;
        if SKIPPED.contains(&name.to_ascii_lowercase().as_str()) {
            continue;
        }
        let rel = if prefix.is_empty() { name.to_owned() } else { format!("{prefix}/{name}") };
        if !path.is_dir() {
            builder.add_file(&rel, &path)?;
            count += 1;
            continue;
        }
        if name.to_ascii_lowercase().ends_with(".rpf") && !archive_in_game(game_dir, &rel) {
            builder.create_archive(&rel)?;
        }
        count += walk(builder, &path, &rel, game_dir)?;
    }
    Ok(count)
}

/// Whether the game has the archive at `rel`; `false` without a game.
fn archive_in_game(game_dir: Option<&Path>, rel: &str) -> bool {
    let rel = rel.strip_prefix("mods/").unwrap_or(rel);
    game_dir.is_some_and(|g| matches!(vfs::resolve(g, rel, None), Ok(Node::ArchiveDir(..))))
}

#[cfg(test)]
mod tests {
    use super::items;

    #[test]
    fn list_items_are_read_in_order() {
        let xml = "<Paths>\n\t<Item>dlcpacks:/a/</Item>\n\t<Item> dlcpacks:/b/ </Item><Item>x";
        assert_eq!(items(xml), ["dlcpacks:/a/", "dlcpacks:/b/"]);
    }
}
