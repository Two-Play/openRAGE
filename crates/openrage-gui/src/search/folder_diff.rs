//! Comparing a folder of a modded archive with the game's own copy, in the background, and marking its items.

use super::apply_folder_diff;
use crate::*;

/// A GTA IV archive folder in the update folder: its path, archive and folder, and the game folder.
type Gta4Folder = (String, Arc<rage_rpf::Gta4Archive>, rage_rpf::Gta4EntryId, Option<PathBuf>);

/// The GTA IV archive folder on show, when the mods are shown and it comes from them.
fn gta4_folder(a: &App) -> Option<Gta4Folder> {
    let l = a.listing.as_ref()?;
    let Location::Gta4(arc, dir) = &l.location else { return None };
    (a.overlay && l.origin == Origin::Mods).then(|| (l.vpath.clone(), Arc::clone(arc), *dir, a.game_dir.clone()))
}

/// Compares a GTA IV archive folder in the update folder with the game's copy; whether it was one.
pub(super) fn start_gta4(ui: &AppWindow) -> bool {
    let Some((vpath, arc, dir, Some(game_dir))) = with_app(|a| gta4_folder(a)) else { return false };
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let diff = match vfs::resolve(&game_dir, &vpath, None) {
            Ok(Node::Gta4Dir(base, bdir)) => {
                Some(rage_mods::compare_gta4_folders(&arc, dir, &base, bdir, CompareMode::Quick))
            }
            _ => None,
        };
        let _ = weak.upgrade_in_event_loop(move |ui| apply_folder_diff(&ui, &vpath, diff));
    });
    true
}

/// A folder of a modded GTA V archive to compare, and the count that tells whether a newer comparison started.
pub(super) struct ArchiveFolder {
    vpath: String,
    rpf: Arc<Rpf7>,
    dir: EntryId,
    game_dir: PathBuf,
    keys: Option<Arc<GtaVKeys>>,
    generation: u64,
    counter: Arc<AtomicU64>,
}

/// The archive folder on show, when the mods are shown and it comes from them; counts a new comparison.
pub(super) fn archive_folder(a: &mut App) -> Option<ArchiveFolder> {
    let l = a.listing.as_ref()?;
    let Location::Archive(rpf, dir) = &l.location else { return None };
    if !a.overlay || l.origin != Origin::Mods {
        return None;
    }
    let generation = a.diff_generation.fetch_add(1, Ordering::SeqCst) + 1;
    Some(ArchiveFolder {
        vpath: l.vpath.clone(),
        rpf: Arc::clone(rpf),
        dir: *dir,
        game_dir: a.game_dir.clone()?,
        keys: a.keys.clone(),
        generation,
        counter: Arc::clone(&a.diff_generation),
    })
}

/// Compares the folder with the game's copy and marks its items, unless a newer comparison started meanwhile.
pub(super) fn run_archive(job: ArchiveFolder, weak: slint::Weak<AppWindow>) {
    let ArchiveFolder { vpath, rpf, dir, game_dir, keys, generation, counter } = job;
    let diff = match vfs::resolve(&game_dir, &vpath, keys) {
        Ok(Node::ArchiveDir(base, bdir)) => {
            Some(rage_mods::compare_folders(&rpf, dir, &base, bdir, CompareMode::Quick))
        }
        _ => None, // not in the game at all: everything here is new
    };
    if counter.load(Ordering::SeqCst) != generation {
        return;
    }
    let _ = weak.upgrade_in_event_loop(move |ui| {
        if counter.load(Ordering::SeqCst) != generation {
            return;
        }
        apply_folder_diff(&ui, &vpath, diff);
    });
}

/// The item of an entry the mod removed from the folder.
fn removed_item(r: &rage_mods::RemovedEntry) -> Item {
    Item {
        name: r.name.clone(),
        kind: if r.is_archive {
            ItemKind::Archive
        } else if r.is_dir {
            ItemKind::Dir
        } else {
            ItemKind::File
        },
        size: r.size,
        info: String::new(),
        entry: None,
        vpath: None,
        mark: Some(Mark::Removed),
        detail: None,
    }
}

/// Marks the items as added or changed and lists the removed ones after them; without a comparison, all are new.
pub(super) fn mark_items(items: &mut Vec<Item>, diff: &Option<rage_mods::FolderDiff>) {
    let Some(d) = diff else {
        items.iter_mut().for_each(|i| i.mark = Some(Mark::New));
        return;
    };
    for item in items.iter_mut() {
        item.mark = match d.marks.get(&item.name.to_ascii_lowercase()) {
            Some(rage_mods::Mark::Added) => Some(Mark::Added),
            Some(rage_mods::Mark::Changed) => Some(Mark::Changed),
            _ => None,
        };
    }
    items.extend(d.removed.iter().map(removed_item));
}

/// Selects the row of the item named `name` again, or none when it is not visible.
pub(super) fn reselect(ui: &AppWindow, name: &str) {
    let row = with_app(|a| {
        let l = a.listing.as_ref()?;
        a.visible.iter().position(|&i| l.items[i].name == name)
    });
    ui.set_file_selected(row.map_or(-1, |r| r as i32));
}
