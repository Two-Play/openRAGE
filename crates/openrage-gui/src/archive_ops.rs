//! Changing archives: import, replace, delete, rename, undo, and editing textures.

use crate::*;

pub(crate) mod texture_edit;

/// Exports the selected textures, or all textures of the open dictionary, as DDS or PNG.
pub(crate) fn export_textures(ui: &AppWindow, png: bool) {
    let Some((dict, selected, dict_name)) = with_app(|a| {
        let l = a.listing.as_ref()?;
        let Location::Textures { dict, .. } = &l.location else { return None };
        let name = l.vpath.rsplit('/').next().unwrap_or("textures").trim_end_matches(".ytd").to_owned();
        Some((Arc::clone(dict), marks::picked(a), name))
    }) else {
        return;
    };
    let title = export_title(if png { Format::Png } else { Format::Dds });
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let Some(out) = rfd::FileDialog::new().set_title(title).pick_folder() else { return };
        let _ = weak.upgrade_in_event_loop(move |ui| {
            export_textures_into(&ui, dict, selected, dict_name, out, png);
        });
    });
}

/// Writes the textures into `out` in the background, unless a writer runs.
fn export_textures_into(
    ui: &AppWindow,
    dict: Arc<rage_formats::ytd::TextureDictionary>,
    selected: Vec<usize>,
    dict_name: String,
    out: PathBuf,
    png: bool,
) -> Option<std::thread::JoinHandle<()>> {
    mods_ui::start_export(ui, mods_ui::main_only(), move || {
        write_textures(&dict, (!selected.is_empty()).then_some(selected.as_slice()), &out, &dict_name, png)
    })
}

/// Writes textures of a dictionary into `out` as DDS or PNG files and says how that went. Without `picked`,
/// all of them go into a subfolder named after the dictionary, like OpenIV does.
pub(crate) fn write_textures(
    dict: &rage_formats::ytd::TextureDictionary,
    picked: Option<&[usize]>,
    out: &Path,
    dict_name: &str,
    png: bool,
) -> String {
    let (out, picked): (PathBuf, Vec<usize>) = match picked {
        Some(picked) => (out.to_path_buf(), picked.to_vec()),
        None => (out.join(dict_name), (0..dict.textures.len()).collect()),
    };
    let mut written = 0;
    let mut problems = Vec::new();
    if let Err(e) = std::fs::create_dir_all(&out) {
        problems.push(e.to_string());
    }
    for i in picked {
        let Some(t) = dict.textures.get(i) else { continue };
        let target = out.join(openrage_app::textures::export_name(&t.name, if png { "png" } else { "dds" }));
        let result = if png {
            match t.to_rgba() {
                Some(rgba) => rage_formats::png(t.width, t.height, &rgba)
                    .map_err(|e| e.to_string())
                    .and_then(|b| std::fs::write(&target, b).map_err(|e| e.to_string())),
                None => Err(format!("no PNG decoder for {}", t.format.name())),
            }
        } else {
            std::fs::write(&target, rage_formats::dds::to_dds(t)).map_err(|e| e.to_string())
        };
        match result {
            Ok(()) => written += 1,
            Err(e) => problems.push(format!("{}: {e}", t.name)),
        }
    }
    let mut msg = format!("Exported {written} texture(s) to {}", out.display());
    if let Some(first) = problems.first() {
        msg.push_str(&format!(" — {} problem(s), first: {first}", problems.len()));
    }
    msg
}

// ---------------------------------------------------------------------------
// Editing archives (always in the mods folder)

#[derive(Debug, Clone)]
pub(crate) enum Prompt {
    Rename {
        vpath: String,
    },
    NewFolder {
        dir: String,
    },
    /// An empty archive in the open folder or archive `dir`.
    NewArchive {
        dir: String,
    },
    /// An empty `.ymap` or `.ytyp` in the open folder `dir`.
    NewMap {
        dir: String,
        extension: &'static str,
    },
    /// A folder on disk: renaming the file or folder at `path`.
    DiskRename {
        path: PathBuf,
    },
    /// A folder on disk: a new folder in `dir`.
    DiskFolder {
        dir: PathBuf,
    },
}

/// Virtual path and name of the selected entry in an archive listing.
pub(crate) fn selected_entry() -> Option<(String, String)> {
    with_app(|a| {
        let l = a.listing.as_ref()?;
        let item = l.items.get(a.selected?)?;
        Some((entry_vpath(l, item)?, item.name.clone()))
    })
}

/// Virtual paths and names of the entries an action on the selection works on: the marked ones, or the selected one.
pub(crate) fn picked_entries() -> Vec<(String, String)> {
    with_app(|a| {
        let Some(l) = a.listing.as_ref() else { return Vec::new() };
        let picked = marks::picked(a);
        picked
            .into_iter()
            .filter_map(|i| l.items.get(i))
            .filter_map(|it| Some((entry_vpath(l, it)?, it.name.clone())))
            .collect()
    })
}

/// Whether this is a folder of an archive whose files can be changed, in the archive or beside it.
pub(crate) fn is_archive_folder(location: &Location) -> bool {
    matches!(location, Location::Archive(..) | Location::Gta4(..) | Location::Rpf8(..) | Location::Rpf9(..))
}

/// The virtual path of an item that can be changed inside an archive listing.
pub(crate) fn entry_vpath(l: &Listing, item: &Item) -> Option<String> {
    match l.location {
        Location::Archive(..) => {
            item.entry?;
        }
        // GTA IV archives: every listed entry (removed ones are shown greyed out).
        Location::Gta4(..) if item.mark != Some(Mark::Removed) => {}
        // RDR2 archives: everything but the folder that stands for the files whose names are not known.
        Location::Rpf8(..) if item.kind != ItemKind::Dir || !item.name.eq_ignore_ascii_case("hash") => {}
        // GTA VI archives: files, and folders that files of the mods folder are in.
        Location::Rpf9(..) if item.kind != ItemKind::Dir || item.mark.is_some() => {}
        _ => return None,
    }
    Some(browser::join(&l.vpath, &item.name))
}

/// The overlay folder of the current game: `mods`, or `update` for GTA IV.
pub(crate) fn overlay_name() -> &'static str {
    with_app(|a| a.game_dir.as_deref().map(rage_mods::overlay::folder_name)).unwrap_or("mods")
}

/// Whether the open game is GTA VI, whose archives and folder are never changed.
pub(crate) fn is_gta6() -> bool {
    with_app(|a| a.game_dir.clone()).is_some_and(|d| openrage_app::gta6::install::is_gta6(&d))
}

/// Whether changes go into the game's own files (GTA IV, when chosen).
pub(crate) fn writes_in_game() -> bool {
    with_app(|a| a.game_dir.clone()).is_some_and(|d| install::write_target(&d) == install::WriteTarget::Game)
}

/// Where changes go, for status texts: the overlay folder's name, or `game`.
pub(crate) fn write_folder() -> &'static str {
    if writes_in_game() { "game" } else { overlay_name() }
}

/// Why the game does not show the changes: GTA IV's update folder without FusionFix, or GTA VI, which has no
/// loader.
pub(crate) fn overlay_note() -> Option<&'static str> {
    if writes_in_game() {
        return None;
    }
    if is_gta6() {
        return Some(openrage_app::gta6::install::NOT_LOADED);
    }
    with_app(|a| a.game_dir.clone()).and_then(|d| openrage_app::gta4::update_folder_note(&d))
}

/// `message` about a change, with what keeps the game from showing it.
pub(crate) fn noted(message: String) -> String {
    match overlay_note() {
        Some(note) => format!("{} — {}", told(&message), told(note)),
        None => told(&message),
    }
}

/// Shows the current write target in every window.
pub(crate) fn show_write_target(ui: &AppWindow) {
    let game = with_app(|a| a.game_dir.clone());
    ui.set_can_write_in_game(game.as_deref().is_some_and(install::can_write_in_game));
    ui.set_write_in_game(writes_in_game());
    editor::set_write_in_game(writes_in_game());
    history::refresh(ui);
}

/// Game files changed in place whose originals are kept.
pub(crate) fn kept_originals() -> Vec<String> {
    with_app(|a| a.game_dir.clone()).and_then(|d| install::originals(&d).ok()).unwrap_or_default()
}

/// Puts every kept original back (History → Restore game files).
pub(crate) fn restore_originals(ui: &AppWindow) {
    let Some(game_dir) = with_app(|a| a.game_dir.clone()) else { return };
    let mut done = 0;
    let mut failed = Vec::new();
    for rel in kept_originals() {
        match install::restore_original(&game_dir, &rel) {
            Ok(_) => done += 1,
            Err(e) => failed.push(format!("{rel}: {e:#}")),
        }
    }
    let current = with_app(|a| a.listing.as_ref().map(|l| l.vpath.clone())).unwrap_or_default();
    after_mods_change(ui, &current);
    let msg = if failed.is_empty() {
        format!("Restored {done} game files to their originals")
    } else {
        format!("Restored {done} game files; failed: {}", failed.join("; "))
    };
    ui.set_status(told(msg).into());
    history::refresh(ui);
}

pub(crate) fn open_prompt(ui: &AppWindow, prompt: Prompt, title: &str, value: &str) {
    with_app(|a| a.prompt = Some(prompt));
    ui.set_prompt_title(told(title).into());
    ui.set_prompt_value(value.into());
    ui.set_prompt_visible(true);
}

pub(crate) fn valid_name(name: &str) -> bool {
    !name.is_empty() && !name.contains(['/', '\\', ':']) && name != "." && name != ".."
}

/// The path of a new folder as typed, which may have several levels (`a\b\c` or `a/b/c`).
fn folder_path(text: &str) -> Option<String> {
    let parts: Vec<&str> = text.trim_end_matches(['/', '\\']).split(['/', '\\']).map(str::trim).collect();
    parts.iter().all(|p| valid_name(p)).then(|| parts.join("/"))
}

pub(crate) fn prompt_accepted(ui: &AppWindow, text: &str) {
    let new_folder = with_app(|a| matches!(a.prompt, Some(Prompt::NewFolder { .. } | Prompt::DiskFolder { .. })));
    let name = if new_folder { folder_path(text) } else { valid_name(text).then(|| text.to_owned()) };
    let Some(name) = name else {
        ui.set_status(told(format!("\"{text}\" is not a valid name.")).into());
        return;
    };
    let text = name.as_str();
    ui.set_prompt_visible(false);
    match with_app(|a| a.prompt.take()) {
        Some(Prompt::Rename { vpath }) => {
            let to = browser::join(&browser::parent(&vpath).unwrap_or_default(), text);
            let what = format!("Renamed {} to {text}", vpath.rsplit('/').next().unwrap_or(&vpath));
            run_archive_ops(ui, vec![(vpath, OpTarget::Rename(to))], what, Some(text.to_owned()));
        }
        Some(Prompt::NewFolder { dir }) => {
            let path = browser::join(&dir, text);
            run_archive_ops(
                ui,
                vec![(path, OpTarget::Op(Op::CreateDir))],
                format!("Created folder {text}"),
                text.split('/').next().map(str::to_owned),
            );
        }
        Some(Prompt::NewArchive { dir }) => new_archive_ui::create_here(ui, &dir, text),
        Some(Prompt::NewMap { dir, extension }) => new_map_ui::create(ui, &dir, text, extension),
        Some(Prompt::DiskRename { path }) => disk_edit::rename(ui, &path, text),
        Some(Prompt::DiskFolder { dir }) => disk_edit::create_folder(ui, &dir, text),
        None => {}
    }
}

/// An operation on a virtual path; renames carry the full new virtual path.
pub(crate) enum OpTarget {
    Op(Op),
    Rename(String),
    /// Put the content of this file at the path (read in the background).
    /// Exported text, XML and Flash files (GTA VI: OBJ and pictures too) become the format of the file there.
    Read(PathBuf),
    /// Content that was read from this file before.
    Taken(Vec<u8>, PathBuf),
}

/// The lights in the XML files among `ops` that the game would put elsewhere.
fn lights_of(game_dir: &Path, ops: &[(String, OpTarget)]) -> Vec<openrage_app::rdr2::light_check::LightWarning> {
    let game = openrage_app::batch::game_of(game_dir);
    let of = |(vpath, op): &(String, OpTarget)| match op {
        OpTarget::Read(file) | OpTarget::Taken(_, file) => openrage_app::rdr2::light_check::of_file(game, vpath, file),
        _ => Vec::new(),
    };
    ops.iter().flat_map(of).collect()
}

/// The operation an [`OpTarget`] stands for (reads the file of [`OpTarget::Read`]).
fn resolve_op(
    game_dir: &Path,
    keys: Option<Arc<GtaVKeys>>,
    vpath: String,
    op: OpTarget,
) -> anyhow::Result<(String, Op)> {
    let op = match op {
        OpTarget::Op(op) => op,
        OpTarget::Taken(data, _) => Op::Set(data),
        OpTarget::Rename(to) => {
            let to = install::split(game_dir, &to).ok_or_else(|| anyhow::anyhow!("invalid target {to}"))?;
            Op::Rename(to.inner)
        }
        OpTarget::Read(path) => {
            let (vpath, data) = openrage_app::reimport::read_file(game_dir, keys, &vpath, &path)?;
            return Ok((vpath, Op::Set(data)));
        }
    };
    Ok((vpath, op))
}

/// Applies operations (grouped per top-level archive) in the background, then refreshes the view.
pub(crate) fn run_archive_ops(
    ui: &AppWindow,
    ops: Vec<(String, OpTarget)>,
    description: String,
    select: Option<String>,
) {
    run_archive_ops_to(ui, ops, description, select, None);
}

/// Like [`run_archive_ops`], at `dest` instead of the write target chosen for the game (`None`):
/// [`install::Dest::Game`] changes the game's own archive in place.
pub(crate) fn run_archive_ops_to(
    ui: &AppWindow,
    ops: Vec<(String, OpTarget)>,
    description: String,
    select: Option<String>,
    dest: Option<install::Dest>,
) {
    // Every change of an archive comes through here, also from a dialog that was opened before another
    // task started: two writers on one archive and its journal would damage both.
    if mods_ui::refuse_while_writing(ui) {
        return;
    }
    let Some((game_dir, keys, current)) =
        with_app(|a| Some((a.game_dir.clone()?, a.keys.clone(), a.listing.as_ref()?.vpath.clone())))
    else {
        return;
    };
    let dest = dest.unwrap_or_else(|| install::Dest::chosen(&game_dir));
    let place = if matches!(dest, install::Dest::Game { .. }) { "game" } else { write_folder() };
    set_busy(ui, true, format!("Writing into the {place} folder…"));
    copy_notice::show(ui, copy_notice::first_copies(&game_dir, ops.iter().map(|(v, _)| v.as_str()), dest));
    let sounds = ops.iter().any(|(vpath, _)| browser::is_audio(vpath));
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let started = Instant::now();
        let lights = lights_of(&game_dir, &ops);
        let result = apply_grouped(&game_dir, keys, ops, &description, dest);
        let _ = weak.upgrade_in_event_loop(move |ui| {
            set_busy(&ui, false, String::new());
            match result {
                Ok(applied) => {
                    show_applied(&ui, &current, select.as_deref());
                    if sounds {
                        sound_window::reload();
                    }
                    let message = applied_message(&description, started, applied.created);
                    match editor::check::with_lights(&message, &lights) {
                        Some(warning) => show_warning(&ui, warning),
                        None => ui.set_status(told(message).into()),
                    }
                }
                Err(e) => show_error(&ui, format!("{description} failed: {e:#}")),
            }
        });
    });
}

/// Applies the operations, grouped per top-level archive (on the calling thread).
fn apply_grouped(
    game_dir: &Path,
    keys: Option<Arc<GtaVKeys>>,
    ops: Vec<(String, OpTarget)>,
    description: &str,
    dest: install::Dest,
) -> anyhow::Result<install::Applied> {
    let mut grouped: Vec<(String, Vec<(String, Op)>)> = Vec::new();
    for (vpath, op) in ops {
        let (vpath, op) = resolve_op(game_dir, keys.clone(), vpath, op)?;
        let t = install::split(game_dir, &vpath).ok_or_else(|| anyhow::anyhow!("{vpath} is not inside an archive"))?;
        match grouped.iter_mut().find(|(a, _)| a.eq_ignore_ascii_case(&t.archive)) {
            Some((_, list)) => list.push((t.inner, op)),
            None => grouped.push((t.archive, vec![(t.inner, op)])),
        }
    }
    let mut last = None;
    for (archive, list) in grouped {
        last = Some(install::apply_to(game_dir, keys.clone(), &archive, &list, description, dest)?);
    }
    last.ok_or_else(|| anyhow::anyhow!("nothing to do"))
}

/// After a change: the folder again with the mods overlay on, and `select` selected if it is there.
pub(crate) fn show_applied(ui: &AppWindow, current: &str, select: Option<&str>) {
    with_app(|a| a.overlay = true);
    ui.set_mods_available(true);
    ui.set_mods_overlay(true);
    rebuild_tree(ui);
    // (Not by its path: that opens an archive or a container of sounds or textures.)
    navigate_now(ui, current, false);
    if select.is_some() {
        refresh_files(ui, select);
    }
    refresh_undo(ui);
}

/// The status line after a change: what was done, how long it took, and what to know about it.
pub(crate) fn applied_message(description: &str, started: Instant, created: bool) -> String {
    let mut msg = format!("{} — {:.2}s", told(description), started.elapsed().as_secs_f32());
    if created {
        msg.push_str(&text_with(" (archive copied into the {} folder first)", overlay_name()));
    }
    noted(msg)
}

pub(crate) fn archive_import(ui: &AppWindow, dropped: Option<Vec<PathBuf>>) {
    if dropped.is_none() && disk_edit::active() {
        return disk_edit::import(ui);
    }
    if dropped.is_none() && audio_replace_ui::active() {
        return audio_replace_ui::import(ui);
    }
    let Some(dir) = with_app(|a| {
        let l = a.listing.as_ref()?;
        is_archive_folder(&l.location).then(|| l.vpath.clone())
    }) else {
        ui.set_status(told("Open a folder inside an archive to import files.").into());
        return;
    };
    if let Some(files) = dropped {
        return import_files(ui, dir, files);
    }
    let weak = ui.as_weak();
    let title = crate::file_types::text("Import files into the archive");
    std::thread::spawn(move || {
        let picked = rfd::FileDialog::new().set_title(title).pick_files();
        let Some(files) = picked else { return };
        let _ = weak.upgrade_in_event_loop(move |ui| import_files(&ui, dir, files));
    });
}

/// Imports `files` into the archive folder `dir`; audio for a container is converted instead (see
/// [`audio_replace_ui`]).
fn import_files(ui: &AppWindow, dir: String, files: Vec<PathBuf>) {
    if audio_replace_ui::dropped(ui, &drop_ui::collect(&files).files) {
        return;
    }
    let Some((game_dir, keys)) = with_app(|a| Some((a.game_dir.clone()?, a.keys.clone()))) else { return };
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let mut ops = Vec::new();
        let mut problems = Vec::new();
        for f in files.iter().filter(|f| f.is_file()) {
            let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            match openrage_app::reimport::read_file(&game_dir, keys.clone(), &browser::join(&dir, &name), f) {
                Ok((vpath, data)) => ops.push((vpath, OpTarget::Taken(data, f.clone()))),
                Err(e) => problems.push(format!("{name}: {e:#}")),
            }
        }
        let description = match ops.len() {
            1 => format!("Imported {}", ops[0].0.rsplit('/').next().unwrap_or_default()),
            n => format!("Imported {n} files"),
        };
        let select = (ops.len() == 1).then(|| ops[0].0.rsplit('/').next().unwrap_or_default().to_owned());
        let _ = weak.upgrade_in_event_loop(move |ui| {
            if let Some(p) = problems.first() {
                let message = format!("Could not read {p}");
                show_error(&ui, message);
            }
            if !ops.is_empty() {
                run_archive_ops(&ui, ops, description, select);
            }
        });
    });
}

pub(crate) fn archive_replace(ui: &AppWindow) {
    if disk_edit::active() {
        return disk_edit::replace(ui);
    }
    if audio_replace_ui::active() {
        return audio_replace_ui::replace_selected(ui);
    }
    let Some((vpath, name)) = selected_entry() else { return };
    if gta4_sounds_ui::replace(ui, &vpath, &name) {
        return;
    }
    pick_replacement(ui, vpath, name, &[]);
}

/// "Import …" of an export in `format`, which writing the entry turns back into the game's own format.
pub(crate) fn import_export(ui: &AppWindow, vpath: String, name: String, format: Format) {
    let extensions: &[&str] = match format {
        Format::Obj => &["obj"],
        Format::Gltf => &["glb", "gltf"],
        Format::Xml => &["xml"],
        Format::Swf => &["swf"],
        Format::OpenFormats => &["oac"],
        _ => &[],
    };
    pick_replacement(ui, vpath, name, extensions);
}

/// Asks for a file with one of the `extensions` (any without) and puts it in the place of the entry at `vpath`.
fn pick_replacement(ui: &AppWindow, vpath: String, name: String, extensions: &'static [&'static str]) {
    let title = text_with(if extensions.is_empty() { "Replace {}" } else { "Import into {}" }, &name);
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let mut dialog = rfd::FileDialog::new().set_title(title);
        if let Some(first) = extensions.first() {
            dialog = dialog.add_filter(first.to_ascii_uppercase(), extensions);
        }
        let Some(file) = dialog.pick_file() else { return };
        let _ = weak.upgrade_in_event_loop(move |ui| replace_entry(&ui, vpath, name, file));
    });
}

/// Puts `file` in the place of the entry at `vpath`: a sound into an audio container, an export turned back.
pub(crate) fn replace_entry(ui: &AppWindow, vpath: String, name: String, file: PathBuf) {
    if audio_replace_ui::replaces_sounds(&name, &file) {
        return audio_replace_ui::replace_entry(ui, &vpath, &name, file);
    }
    run_archive_ops(ui, vec![(vpath, OpTarget::Read(file))], format!("Replaced {name}"), Some(name));
}

/// Deletes the marked entries (or the selected one) as one change: one journal entry, undone at once.
pub(crate) fn archive_delete(ui: &AppWindow) {
    if audio_replace_ui::active() {
        return audio_replace_ui::delete_selected(ui);
    }
    let Some((ops, description)) = delete_ops(picked_entries()) else { return };
    run_archive_ops(ui, ops, description, None);
}

/// The operations deleting `entries` (virtual path, name) and what the change is called.
pub(crate) fn delete_ops(entries: Vec<(String, String)>) -> Option<(Vec<(String, OpTarget)>, String)> {
    let description = match entries.as_slice() {
        [] => return None,
        [(_, name)] => format!("Deleted {name}"),
        many => format!("Deleted {} items", many.len()),
    };
    Some((entries.into_iter().map(|(vpath, _)| (vpath, OpTarget::Op(Op::Remove))).collect(), description))
}

/// Shows or hides the Undo button with the newest journal entry.
pub(crate) fn refresh_undo(ui: &AppWindow) {
    history::refresh(ui);
    let newest = with_app(|a| a.game_dir.clone())
        .and_then(|d| rage_mods::mods_dir(&d))
        .and_then(|m| openrage_app::journal::Journal::new(&m).entries().ok())
        .and_then(|e| e.into_iter().next());
    ui.set_can_undo(newest.is_some());
    ui.set_undo_label(newest.map(|e| told(&e.description)).unwrap_or_default().into());
}

pub(crate) fn start_undo(ui: &AppWindow) {
    // The shortcut reaches this whatever the window greys out: an undo must not run beside another writer.
    if mods_ui::refuse_while_writing(ui) {
        return;
    }
    let Some((game_dir, current)) =
        with_app(|a| Some((a.game_dir.clone()?, a.listing.as_ref().map(|l| l.vpath.clone()).unwrap_or_default())))
    else {
        return;
    };
    set_busy(ui, true, "Undoing…".into());
    ui.set_installed_notice(SharedString::new());
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let result = install::undo_last(&game_dir);
        let _ = weak.upgrade_in_event_loop(move |ui| {
            set_busy(&ui, false, String::new());
            let msg = match result {
                Ok(Some(e)) => format!("Undone: {}", e.description),
                Ok(None) => "Nothing to undo.".into(),
                Err(e) => failed(format!("Undo failed: {e:#}")),
            };
            rebuild_tree(&ui);
            // The current folder may no longer exist after undoing.
            show_again(&ui, &current);
            refresh_undo(&ui);
            sound_window::reload();
            ui.set_status(told(&msg).into());
        });
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TextureAction {
    Replace,
    Add,
    Remove,
}

/// Replaces, adds or removes a texture of the open dictionary and writes the
/// result into the mods folder (in the background).
pub(crate) fn edit_texture(ui: &AppWindow, action: TextureAction) {
    if texture_edit::read_only_textures() {
        let particles = with_app(|a| a.listing.as_ref().is_some_and(|l| browser::is_particles(&l.vpath)));
        ui.set_status(
            told(if particles {
                "Textures inside particle dictionaries (.ypt) can be viewed and extracted, not changed yet."
            } else {
                "These textures can be viewed and extracted, not changed yet."
            })
            .into(),
        );
        return;
    }
    let Some(open) = texture_edit::open_dictionary() else {
        return;
    };
    if action != TextureAction::Add && open.3.is_none() {
        ui.set_status(told("Select a texture first.").into());
        return;
    }
    if mods_ui::refuse_while_writing(ui) {
        return;
    }
    let weak = ui.as_weak();
    let options = texture_edit::import_options(ui);
    let title = if action == TextureAction::Replace {
        crate::file_types::text("Replace texture")
    } else {
        crate::file_types::text("Add texture")
    };
    std::thread::spawn(move || {
        let Some(picked) = texture_edit::pick(action, title, &open) else { return };
        let _ = weak.upgrade_in_event_loop(move |ui| texture_edit::write(&ui, open, picked, options));
    });
}

#[cfg(test)]
mod tests;
