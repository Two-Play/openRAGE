//! Changing the dictionary of a texture window: pictures for one or many textures, new names, removal; and new
//! dictionaries. What is in the game goes through its mods folder (or its files, as chosen) and can be undone; a
//! file elsewhere on disk is changed where it is, and its first version stays beside it.

use openrage_app::textures::{self, ImportOptions, Several, loose};
use rage_formats::ytd::Layout;
use rage_formats::ytd_write::{Edit, EditResult};

use super::*;
use crate::archive_ops::texture_edit::{options_for, written_message};

/// What the user wants changed, before anything is converted.
#[derive(Debug, Clone)]
pub(super) enum Change {
    /// Pictures and folders of them, each for the texture named like its file.
    Files(Vec<PathBuf>),
    /// A picture for the texture with this name.
    Replace(String, PathBuf),
    Rename(String, String),
    Remove(String),
}

/// The dictionary a change is for.
#[derive(Clone)]
struct Target {
    id: u64,
    vpath: String,
    on_disk: bool,
    dict: Arc<TextureDictionary>,
}

/// Sets what the window shows about editing.
fn refresh(ui: &AppWindow, win: &TextureWindow, state: &State) {
    win.set_edit_mode(ui.get_edit_mode());
    win.set_on_disk(state.on_disk);
    win.set_overlay_folder(overlay_name().into());
    win.set_write_in_game(writes_in_game());
    win.set_replace_only(is_gta6(state.on_disk, &state.vpath));
}

/// Whether the dictionary is one of GTA VI, where only the pixels of a texture can be changed.
fn is_gta6(on_disk: bool, vpath: &str) -> bool {
    if on_disk {
        return vpath.to_ascii_lowercase().ends_with(".#td");
    }
    with_app(|a| a.game_dir.as_deref().is_some_and(openrage_app::gta6::install::is_gta6))
}

pub(crate) fn set_edit_mode(on: bool) {
    OPEN.with(|o| o.borrow().iter().for_each(|(_, w, _)| w.set_edit_mode(on)));
}

fn target(state: &Shared) -> Option<Target> {
    let s = state.borrow();
    let dict = s.dict.clone().filter(|_| !s.read_only)?;
    Some(Target { id: s.id, vpath: s.vpath.clone(), on_disk: s.on_disk, dict })
}

/// The name of the picked texture.
fn picked(win: &TextureWindow, state: &Shared) -> Option<String> {
    let s = state.borrow();
    let index = usize::try_from(win.get_picked()).ok().and_then(|r| s.shown.get(r).copied())?;
    Some(s.dict.as_ref()?.textures.get(index)?.name.clone())
}

/// How pictures are to be stored, from the window's lists.
pub(super) fn options(win: &TextureWindow) -> ImportOptions {
    // 0 is the whole chain, else the number of levels.
    let levels = u32::try_from(win.get_import_mips()).ok().filter(|n| *n > 0);
    ImportOptions { levels, ..options_for(win.get_import_format(), win.get_import_size()) }
}

/// The edits that `change` stands for.
fn edits(dict: &TextureDictionary, change: Change, options: &ImportOptions, gta6: bool) -> anyhow::Result<Vec<Edit>> {
    Ok(match change {
        Change::Files(files) => {
            let Several { edits, .. } = textures::edits_from_files(Some(dict), &files, options, gta6)?;
            edits
        }
        Change::Replace(name, file) if gta6 => {
            let old = dict.textures.iter().find(|t| t.name.eq_ignore_ascii_case(&name));
            vec![Edit::Set(openrage_app::gta6::dictionary::texture_from_file(old, &name, &file, options)?)]
        }
        Change::Replace(name, file) => {
            vec![Edit::Set(textures::texture_for_dictionary(Some(dict), &name, &file, options)?)]
        }
        Change::Rename(from, to) => vec![Edit::Rename { from, to }],
        Change::Remove(name) => vec![Edit::Remove(name)],
    })
}

/// Makes the change and writes the dictionary, in the background, unless another task writes.
fn write(ui: &AppWindow, win: &TextureWindow, target: Target, change: Change) -> Option<std::thread::JoinHandle<()>> {
    if !ui.get_edit_mode() {
        return None;
    }
    if mods_ui::refuse_while_writing(ui) {
        win.set_status(crate::told(mods_ui::WAIT_FOR_TASK).into());
        return None;
    }
    let game = with_app(|a| a.game_dir.clone().map(|d| (d, a.keys.clone())));
    if game.is_none() && !target.on_disk {
        return None;
    }
    let gta6 = is_gta6(target.on_disk, &target.vpath);
    let options = options(win);
    let status = match change {
        Change::Files(_) | Change::Replace(..) => "Converting the pictures…".to_owned(),
        _ => "Writing the changed dictionary…".to_owned(),
    };
    win.set_status(crate::told(status.as_str()).into());
    win.set_busy(true);
    set_busy(ui, true, status);
    let owner = browser::texture_owner(&target.vpath).to_owned();
    if let Some((dir, _)) = game.as_ref().filter(|_| !target.on_disk) {
        copy_notice::show(ui, copy_notice::first_copies(dir, [owner.as_str()], install::Dest::chosen(dir)));
    }
    let select = match &change {
        Change::Rename(_, to) => Some(to.clone()),
        Change::Replace(name, _) => Some(name.clone()),
        _ => None,
    };
    let weak = ui.as_weak();
    Some(std::thread::spawn(move || {
        let started = Instant::now();
        let job = || {
            let edits = edits(&target.dict, change, &options, gta6)?;
            match game.filter(|_| !target.on_disk) {
                Some((dir, keys)) => textures::edit_textures(&dir, keys, &owner, &edits),
                None => loose::edit_on_disk(Path::new(&target.vpath), &edits).map(|r| (r, target.vpath.clone().into())),
            }
        };
        // A panic must not leave the program busy for good.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job))
            .unwrap_or_else(|_| Err(anyhow::anyhow!("the change stopped unexpectedly (see the log)")));
        let _ = weak.upgrade_in_event_loop(move |ui| done(&ui, &target, &result, started, select));
    }))
}

/// Ends the busy state; what was written is read again, here and in the file list if it shows the same place.
fn done(
    ui: &AppWindow,
    target: &Target,
    result: &anyhow::Result<(EditResult, PathBuf)>,
    started: Instant,
    select: Option<String>,
) {
    let mut message = told(written_message(result, started));
    set_busy(ui, false, String::new());
    if result.is_ok() && !target.on_disk {
        // The change lives in the mods folder: show the game as it sees itself.
        let shown = with_app(|a| {
            a.overlay = true;
            a.listing.as_ref().map(|l| l.vpath.clone())
        });
        ui.set_mods_available(true);
        ui.set_mods_overlay(true);
        rebuild_tree(ui);
        if let Some(shown) = shown.filter(|s| s == &target.vpath || Some(s) == browser::parent(&target.vpath).as_ref())
        {
            // At once: a list that is shown later clears the message below.
            show_again(ui, &shown);
        }
        refresh_undo(ui);
        message = noted(message);
    }
    ui.set_status(crate::told(message.as_str()).into());
    let open = OPEN
        .with(|o| o.borrow().iter().find(|(i, ..)| *i == target.id).map(|(_, w, s)| (w.clone_strong(), Rc::clone(s))));
    let Some((win, state)) = open else { return };
    win.set_busy(false);
    win.set_status(crate::told(message).into());
    if result.is_ok() {
        win.set_renaming(false);
        let kept = select.or_else(|| picked(&win, &state));
        state.borrow_mut().select = kept;
        read(ui, &win, target.id, &target.vpath, target.on_disk);
    }
}

/// Asks for the pictures in the background, then makes the change.
fn ask(ui: &AppWindow, state: &Shared, pick: impl FnOnce() -> Option<Change> + Send + 'static) {
    let Some(target) = target(state) else { return };
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let Some(change) = pick() else { return };
        let _ = weak.upgrade_in_event_loop(move |ui| {
            let win =
                OPEN.with(|o| o.borrow().iter().find(|(i, ..)| *i == target.id).map(|(_, w, _)| w.clone_strong()));
            if let Some(win) = win {
                write(&ui, &win, target, change);
            }
        });
    });
}

fn pictures(title: String) -> rfd::FileDialog {
    rfd::FileDialog::new().set_title(title).add_filter("Pictures and DDS textures", &textures::PICTURE_EXTENSIONS)
}

/// The dictionaries a new one can be made for: the name in the file dialog, and the extension. `None` for GTA VI.
pub(super) fn layout_of(game_dir: Option<&Path>) -> Option<(Layout, &'static str)> {
    let game = game_dir.and_then(|d| detect::game_of(d, &["rdr2", "gta5", "gta4", "gta6"]));
    let enhanced = || game_dir.is_some_and(|d| d.join("GTA5_Enhanced.exe").is_file());
    match game {
        Some(Game::Gta4) => Some((Layout::Gta4, "wtd")),
        Some(Game::Rdr2) => Some((Layout::Rdr2, "ytd")),
        Some(Game::Gta6) => None,
        _ if enhanced() => Some((Layout::Enhanced, "ytd")),
        _ => Some((Layout::Legacy, "ytd")),
    }
}

/// Makes an empty dictionary for the open game at a place the user chooses, and opens it in a window.
pub(crate) fn new_dictionary(ui: &AppWindow) {
    let Some((layout, extension)) = with_app(|a| layout_of(a.game_dir.as_deref())) else {
        show_error(ui, "OpenRAGE cannot make texture dictionaries for GTA VI yet.".to_owned());
        return;
    };
    let weak = ui.as_weak();
    let title = crate::file_types::text("New texture dictionary");
    std::thread::spawn(move || {
        let Some(path) = rfd::FileDialog::new()
            .set_title(title)
            .add_filter("Texture dictionary", &[extension])
            .set_file_name(format!("textures.{extension}"))
            .save_file()
        else {
            return;
        };
        let made = create(layout, &path, extension);
        let _ = weak.upgrade_in_event_loop(move |ui| match made {
            Ok(path) => open_file(&ui, &path),
            Err(e) => show_error(&ui, format!("Cannot make the texture dictionary: {e:#}")),
        });
    });
}

/// Writes an empty dictionary to `path` (with the extension of its kind), never over another file.
pub(super) fn create(layout: Layout, path: &Path, extension: &str) -> anyhow::Result<PathBuf> {
    let mut path = path.to_owned();
    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case(extension)) {
        path.as_mut_os_string().push(format!(".{extension}"));
    }
    loose::write_new(&path, &textures::new_dictionary(layout, &[])?)?;
    Ok(path)
}

/// Opens a dictionary or a model with textures that the user picks on disk.
fn open_picked(ui: &AppWindow) {
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let file = rfd::FileDialog::new()
            .add_filter("Texture dictionary", &["ytd", "wtd", "#td", "ypt"])
            .add_filter("Models", &["ydr", "yft", "ydd", "wdr"])
            .pick_file();
        if let Some(path) = file {
            let _ = weak.upgrade_in_event_loop(move |ui| open_file(&ui, &path));
        }
    });
}

pub(super) fn wire(ui: &AppWindow, win: &TextureWindow, state: &Shared) {
    refresh(ui, win, &state.borrow());
    // Runs `run` while the main window, this one and its dictionary are there.
    macro_rules! on {
        ($set:ident, |$ui:ident, $win:ident, $state:ident $(, $arg:ident)?| $run:expr) => {
            let (main, weak, shared) = (ui.as_weak(), win.as_weak(), Rc::downgrade(state));
            win.$set(move |$($arg)?| {
                if let (Some($ui), Some($win), Some($state)) = (main.upgrade(), weak.upgrade(), shared.upgrade()) {
                    $run
                }
            });
        };
    }
    on!(on_import_files, |ui, _win, state| {
        let title = crate::file_types::text("Import textures");
        ask(&ui, &state, || pictures(title).pick_files().map(Change::Files));
    });
    on!(on_import_folder, |ui, _win, state| {
        let title = crate::file_types::text("Import textures");
        ask(&ui, &state, || pictures(title).pick_folder().map(|f| Change::Files(vec![f])));
    });
    on!(on_replace, |ui, win, state| {
        if let Some(name) = picked(&win, &state) {
            let title = crate::file_types::text("Replace texture");
            ask(&ui, &state, move || pictures(title).pick_file().map(|f| Change::Replace(name, f)));
        }
    });
    on!(on_remove, |ui, win, state| {
        if let Some((name, target)) = picked(&win, &state).zip(target(&state)) {
            write(&ui, &win, target, Change::Remove(name));
        }
    });
    on!(on_rename, |ui, win, state, to| {
        let to = to.trim().to_owned();
        if let Some((name, target)) = picked(&win, &state).zip(target(&state)).filter(|(n, _)| *n != to) {
            write(&ui, &win, target, Change::Rename(name, to));
        }
    });
    let main = ui.as_weak();
    win.on_new_dictionary(move || with_ui(&main, new_dictionary));
    let main = ui.as_weak();
    win.on_open_file(move || with_ui(&main, open_picked));
    let main = ui.as_weak();
    win.on_set_edit_mode(move |on| with_ui(&main, |ui| ui.set_edit_mode(on)));
}

#[cfg(test)]
mod tests;
