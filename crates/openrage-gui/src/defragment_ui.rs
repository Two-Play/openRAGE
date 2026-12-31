//! "Defragment" in the context menu of an archive in the overlay folder.

use openrage_app::defragment::{Defragmented, defragment};

use crate::*;

/// Whether "Defragment" is offered for an item: an archive that is a file of the overlay folder itself, not one
/// inside another archive (that one is done with the archive around it) or one of the game's own.
pub(crate) fn offered(listing: &Listing, item: &Item) -> bool {
    let own_file = matches!(listing.location, Location::Disk(_) | Location::Rpf8(..));
    own_file && item.kind == ItemKind::Archive && matches!(item.mark, Some(Mark::Replaced | Mark::New))
}

/// Writes the archive at `vpath` anew in the background, then shows its folder again.
pub(crate) fn start(ui: &AppWindow, vpath: String) {
    if mods_ui::refuse_while_writing(ui) {
        return;
    }
    let Some((game_dir, keys, current)) =
        with_app(|a| Some((a.game_dir.clone()?, a.keys.clone(), a.listing.as_ref()?.vpath.clone())))
    else {
        return;
    };
    let name = vpath.rsplit('/').next().unwrap_or(&vpath).to_owned();
    set_busy(ui, true, format!("Defragmenting {name}…"));
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let result = defragment(&game_dir, keys, &vpath, None);
        let _ = weak.upgrade_in_event_loop(move |ui| {
            set_busy(&ui, false, String::new());
            match result {
                Ok(done) => {
                    if done.saved() > 0 {
                        show_applied(&ui, &current, Some(&name));
                    }
                    ui.set_status(told(message(&done)).into());
                }
                Err(e) => show_error(&ui, format!("Cannot defragment {name}: {e:#}")),
            }
        });
    });
}

fn message(done: &Defragmented) -> String {
    let name = done.rel.rsplit('/').next().unwrap_or(&done.rel);
    if done.saved() == 0 {
        return format!("{name} has no unused space; nothing changed");
    }
    // Said at once, as someone short of disk space would look for it.
    format!(
        "Defragmented {name}: {} instead of {}. The old archive is kept for Undo and still takes its space.",
        human_size(done.new_len),
        human_size(done.old_len)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::test_support::*;

    #[test]
    fn only_archives_that_are_files_of_the_overlay_folder_are_offered() {
        let disk = listing("", Location::Disk("/game".into()), Vec::new());
        let archive = |mark| Item { mark, ..item("a.rpf", ItemKind::Archive) };
        assert!(offered(&disk, &archive(Some(Mark::Replaced))));
        assert!(offered(&disk, &archive(Some(Mark::New))));
        assert!(!offered(&disk, &archive(None)), "the game's own");
        assert!(!offered(&disk, &Item { mark: Some(Mark::New), ..item("a.txt", ItemKind::File) }));
        let results = listing("", Location::History, Vec::new());
        assert!(!offered(&results, &archive(Some(Mark::New))));
    }

    #[test]
    fn the_message_says_that_the_old_archive_still_takes_space() {
        let done = Defragmented { rel: "update/update.rpf".into(), old_len: 4096, new_len: 2048 };
        assert!(message(&done).starts_with("Defragmented update.rpf: 2"), "{}", message(&done));
        assert!(message(&done).contains("kept for Undo"));
        let same = Defragmented { new_len: 4096, ..done };
        assert_eq!(message(&same), "update.rpf has no unused space; nothing changed");
    }
}
