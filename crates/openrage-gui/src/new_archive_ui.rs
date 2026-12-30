//! File → New archive… and Pack folder into archive…: an empty RPF archive, or
//! one packed from a folder; for GTA IV an image archive (`.img`). In the game's folder it goes into the mods folder
//! (and can be undone); anywhere else it is written as a standalone file.
//! New archive here… puts an empty one into the open folder or archive.

use openrage_app::new_archive::{self, Created};

use crate::*;

/// Asks where to save an empty archive, then creates it.
pub(crate) fn archive_new(ui: &AppWindow) {
    let game = game_dir();
    let start = start_dir_now();
    let weak = ui.as_weak();
    let title = crate::file_types::text("New archive");
    std::thread::spawn(move || {
        let Some(dest) = save_dialog(title, start.as_deref(), &format!("new.{}", extension(game.as_deref()))) else {
            return;
        };
        let _ = weak.upgrade_in_event_loop(move |ui| create_empty(&ui, game, dest));
    });
}

/// New archive here…: asks for the name of an empty archive in the folder or archive that is open.
pub(crate) fn ask_here(ui: &AppWindow) {
    let open = with_app(|a| {
        let l = a.listing.as_ref()?;
        (disk_edit::shown_folder_of(l).is_some() || archive_ops::is_archive_folder(&l.location))
            .then(|| l.vpath.clone())
    });
    let Some(dir) = open else {
        return ui.set_status("Open a folder or an archive to create an archive in it.".into());
    };
    let name = format!("new.{}", extension(game_dir().as_deref()));
    archive_ops::open_prompt(ui, archive_ops::Prompt::NewArchive { dir }, "New archive name", &name);
}

/// Creates the archive `name` (`.rpf`, for GTA IV `.img`, is added if missing) in the open folder `dir`.
pub(crate) fn create_here(ui: &AppWindow, dir: &str, name: &str) {
    if !ui.get_edit_mode() {
        return ui.set_status("Unlock editing first.".into());
    }
    if mods_ui::refuse_while_writing(ui) {
        return;
    }
    let is_archive = openrage_app::install::is_archive_name(name);
    let name = if is_archive { name.to_owned() } else { format!("{name}.{}", extension(game_dir().as_deref())) };
    let found = with_app(|a| {
        let folder = disk_edit::shown_folder_of(a.listing.as_ref().filter(|l| l.vpath == dir)?);
        Some((a.game_dir.clone()?, a.keys.clone(), folder))
    });
    let Some((game, keys, folder)) = found else { return };
    let description = format!("Created archive {name}");
    if let Some(folder) = folder {
        return show_created(ui, new_archive::create_in_folder(&game, &folder, &name, &description), None);
    }
    let vpath = browser::join(dir, &name);
    match new_archive::empty_inside(&game, &vpath, keys) {
        Ok(bytes) => {
            let ops = vec![(vpath, archive_ops::OpTarget::Op(Op::Set(bytes)))];
            archive_ops::run_archive_ops(ui, ops, description, Some(name));
        }
        Err(e) => show_error(ui, format!("Creating the archive failed: {e:#}")),
    }
}

/// Writes an empty archive at `dest` in the background.
fn create_empty(ui: &AppWindow, game: Option<PathBuf>, dest: PathBuf) {
    // Another task may have started while the save dialog was open.
    if mods_ui::refuse_while_writing(ui) {
        return;
    }
    let name = file_name(&dest);
    set_busy(ui, true, format!("Creating {name}…"));
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let result = new_archive::create(game.as_deref(), &dest, None, true, &format!("Created archive {name}"));
        let _ = weak.upgrade_in_event_loop(move |ui| {
            set_busy(&ui, false, String::new());
            show_created(&ui, result, None);
        });
    });
}

/// Asks for a folder and where to save the archive, then packs it (in the background).
pub(crate) fn archive_pack_folder(ui: &AppWindow) {
    if mods_ui::refuse_while_writing(ui) {
        return;
    }
    let game = game_dir();
    let start = start_dir_now();
    let weak = ui.as_weak();
    let title = crate::file_types::text("Folder to pack into an archive");
    let save_title = crate::file_types::text("Save the archive as");
    std::thread::spawn(move || {
        let mut pick = rfd::FileDialog::new().set_title(title);
        if let Some(dir) = &start {
            pick = pick.set_directory(dir);
        }
        let Some(source) = pick.pick_folder() else { return };
        let dir = source.parent().map(Path::to_path_buf).or(start);
        let Some(dest) = save_dialog(save_title, dir.as_deref(), &packed_name(&source, extension(game.as_deref())))
        else {
            return;
        };
        let _ = weak.upgrade_in_event_loop(move |ui| pack(&ui, game, source, dest));
    });
}

/// Packs `source` into the archive `dest` in the background.
fn pack(ui: &AppWindow, game: Option<PathBuf>, source: PathBuf, dest: PathBuf) {
    // Another task may have started while the dialogs were open.
    if mods_ui::refuse_while_writing(ui) {
        return;
    }
    let name = file_name(&dest);
    let started = Instant::now();
    set_busy(ui, true, format!("Packing {} into {name}…", source.display()));
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let description = format!("Packed {} into {name}", file_name(&source));
        let result = new_archive::create(game.as_deref(), &dest, Some(&source), true, &description);
        let _ = weak.upgrade_in_event_loop(move |ui| {
            set_busy(&ui, false, String::new());
            show_created(&ui, result, Some(started));
        });
    });
}

/// The extension of the game's new archives.
fn extension(game: Option<&Path>) -> &'static str {
    match game.map(openrage_app::batch::game_of) {
        Some(openrage_app::batch::Game::Gta4) => "img",
        _ => "rpf",
    }
}

/// The save dialog for an archive; `None` when cancelled.
fn save_dialog(title: String, dir: Option<&Path>, name: &str) -> Option<PathBuf> {
    let (kind, extension) =
        if new_archive::is_img(Path::new(name)) { ("Image archive", "img") } else { ("RPF archive", "rpf") };
    let mut dialog = rfd::FileDialog::new().set_title(title).add_filter(kind, &[extension]).set_file_name(name);
    if let Some(dir) = dir {
        dialog = dialog.set_directory(dir);
    }
    dialog.save_file().map(|path| with_extension(path, extension))
}

/// `path` with `extension` added when the name has no extension (some dialogs do not add the filter's), unless
/// that file exists: the dialog only asked about replacing the name as typed.
pub(crate) fn with_extension(path: PathBuf, extension: &str) -> PathBuf {
    if path.extension().is_some() {
        return path;
    }
    let with = path.with_extension(extension);
    if with.exists() { path } else { with }
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// The default name of an archive packed from `folder`: its name with `extension`,
/// unless it already ends in it.
pub(crate) fn packed_name(folder: &Path, extension: &str) -> String {
    let name = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if name.is_empty() {
        format!("new.{extension}")
    } else if name.to_ascii_lowercase().ends_with(&format!(".{extension}")) {
        name
    } else {
        format!("{name}.{extension}")
    }
}

/// [`start_dir`] for what is listed now.
fn start_dir_now() -> Option<PathBuf> {
    let (game, vpath) = with_app(|a| (a.game_dir.clone(), a.listing.as_ref().map(|l| l.vpath.clone())));
    Some(start_dir(&game?, vpath.as_deref().unwrap_or("")))
}

/// Where the dialogs start: the real folder of the listed `vpath` (its
/// counterpart in the mods folder if there is one), or, inside an archive, the
/// folder holding that archive; the game (or mods) folder for anything else.
pub(crate) fn start_dir(game_dir: &Path, vpath: &str) -> PathBuf {
    let mods = rage_mods::mods_dir(game_dir);
    let overlay = rage_mods::overlay::folder_name(game_dir);
    let mut segs: Vec<&str> = vpath.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
    let in_mods = segs.first().is_some_and(|s| s.eq_ignore_ascii_case(overlay)) && mods.is_some();
    if in_mods {
        segs.remove(0);
    }
    let dir_in = |root: &Path, rel: &str| vfs::find_case_insensitive(root, rel).filter(|p| p.is_dir());
    for n in (1..=segs.len()).rev() {
        let rel = segs[..n].join("/");
        if let Some(dir) = mods.as_deref().and_then(|m| dir_in(m, &rel)).or_else(|| dir_in(game_dir, &rel)) {
            return dir;
        }
    }
    match mods {
        Some(mods) if in_mods => mods,
        _ => game_dir.to_path_buf(),
    }
}

/// The status after creating an archive; one in the mods folder is shown in the list.
fn show_created(ui: &AppWindow, result: anyhow::Result<Created>, started: Option<Instant>) {
    let created = match result {
        Ok(c) => c,
        Err(e) => {
            let what = if started.is_some() { "Packing the folder" } else { "Creating the archive" };
            show_error(ui, format!("{what} failed: {e:#}"));
            return;
        }
    };
    if let Some(rel) = created.mods_path() {
        show_in_list(ui, rel);
    }
    ui.set_status(created_message(&created, started).into());
}

/// The status line for a created archive.
pub(crate) fn created_message(created: &Created, started: Option<Instant>) -> String {
    let what = match started {
        Some(_) => format!(
            "Packed {} file(s) and {} folder(s) into {} ({})",
            created.files,
            created.folders,
            created.path.display(),
            human_size(created.bytes)
        ),
        None => format!("Created {}", created.path.display()),
    };
    let mut msg = match created.mods_path() {
        Some(_) => what,
        None => format!("{what} — outside the game folder, so it is not shown here"),
    };
    if created.mods_path().is_some() && new_archive::is_img(&created.path) {
        msg.push_str(". The game opens it once common/data/images.txt names it");
    }
    if let Some(started) = started {
        msg.push_str(&format!(" — {:.2}s", started.elapsed().as_secs_f32()));
    }
    msg
}

/// Shows the folder of a new archive in the mods folder (`rel`), with the archive selected.
pub(crate) fn show_in_list(ui: &AppWindow, rel: &str) {
    if with_app(|a| a.game_dir.is_none()) {
        return;
    }
    with_app(|a| a.overlay = true);
    ui.set_mods_available(true);
    ui.set_mods_overlay(true);
    rebuild_tree(ui);
    let folder = browser::parent(rel).unwrap_or_default();
    navigate_now(ui, &folder, true);
    let name = rel.rsplit('/').next().unwrap_or(rel);
    if with_app(|a| a.listing.as_ref().is_some_and(|l| l.vpath.eq_ignore_ascii_case(&folder))) {
        refresh_files(ui, Some(name));
    }
    refresh_undo(ui);
}

#[cfg(test)]
mod tests;
