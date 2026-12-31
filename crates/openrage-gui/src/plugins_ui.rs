//! Plugins in the UI: installing packages, previews and actions.

use std::cell::RefCell;
use std::thread::JoinHandle;

use openrage_plugins::ModWrite;

use crate::*;

/// A finished run whose changes wait for the user's go-ahead in the confirmation dialog.
struct PendingWrites {
    plugin: String,
    title: String,
    writes: Vec<ModWrite>,
    game_dir: PathBuf,
    keys: Option<Arc<GtaVKeys>>,
    /// What became of the files the run saved and the ones it failed on ("" for none): part of the status
    /// text whether the changes are applied or not.
    saved: String,
    failures: String,
}

thread_local! {
    /// Only the UI thread touches this; at most one run waits at a time.
    static PENDING: RefCell<Option<PendingWrites>> = const { RefCell::new(None) };
}

/// Checks a plugin package (in the background) and shows the install dialog.
pub(crate) fn offer_plugin_package(ui: &AppWindow, path: PathBuf) {
    ui.set_status(told(format!("Checking {}…", path.display())).into());
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let offer = plugins::open_package(&path);
        let _ = weak.upgrade_in_event_loop(move |ui| match offer {
            Ok(o) => {
                ui.set_plugin_pkg_title(o.title.into());
                ui.set_plugin_pkg_subtitle(o.subtitle.into());
                ui.set_plugin_pkg_details(o.details.into());
                with_app(|a| a.plugin_package = Some(Arc::new(o.package)));
                ui.set_plugin_pkg_visible(true);
                ui.set_status(SharedString::new());
            }
            Err(e) => show_error(&ui, format!("Cannot install {}: {e}", path.display())),
        });
    });
}

/// Shows the installed plugins on the settings page.
pub(crate) fn refresh_plugin_rows(ui: &AppWindow) {
    let rows: Vec<PluginRow> = plugins::rows()
        .into_iter()
        .map(|r| PluginRow {
            id: r.id.into(),
            title: r.title.into(),
            description: r.description.into(),
            status: r.status.into(),
            permissions: r.permissions.into(),
            enabled: r.enabled,
            broken: r.broken,
            removable: r.removable,
        })
        .collect();
    ui.set_plugins(ModelRc::new(VecModel::from(rows)));
    let folder = plugins::user_folder().map(|d| format!("Plugin folder: {}", d.display())).unwrap_or_default();
    ui.set_plugin_folder(folder.into());
}

/// Plugins were turned on or off or reloaded: their type names, menu entries
/// and previews change.
pub(crate) fn after_plugins_change(ui: &AppWindow) {
    refresh_plugin_rows(ui);
    refresh_tool_menu(ui);
    if with_app(|a| a.listing.is_some()) {
        refresh_files(ui, None);
    }
}

/// Larger files are not handed to plugins for a preview.
const PREVIEW_MAX: u64 = 256 << 20;

/// A plugin's preview of a file, if it has one. A fallback plugin (`*`) is
/// only asked about binary files: text is shown as text.
pub(crate) fn plugin_preview(
    id: &str,
    specific: bool,
    game: &plugins::GameContext,
    vpath: &str,
) -> Option<plugins::PreviewResult> {
    let dir = game.dir.as_deref()?;
    let node = rage_mods::resolve(dir, vpath, game.keys.clone()).ok()?.0;
    let data = preview_bytes(node)?;
    if !specific && rage_core::text::decode_text(&data, 4096).is_some() {
        return None;
    }
    Some(plugins::preview(id, game, vpath, &data))
}

/// What a plugin makes of the file at `vpath` (its preview text), as a
/// document with OpenRAGE's own view to switch to, when a plugin previews
/// files of this type by name (not with `*`). `None` if none does, or it made no text.
pub(crate) fn plugin_document(vpath: &str) -> Option<editor::Document> {
    let name = vpath.rsplit('/').next().unwrap_or(vpath);
    let Some((id, true)) = plugins::previews(name) else { return None };
    let game = plugins::GameContext { dir: with_app(|a| a.game_dir.clone()), keys: with_app(|a| a.keys.clone()) };
    let text = plugin_preview(&id, true, &game, vpath).map(|p| p.text).filter(|t| !t.is_empty())?;
    Some(editor::Document::plugin_view(vpath.to_owned(), text, &id, docs::contents_text(vpath)))
}

/// Opens [`plugin_document`] in a window; `false` if there is none.
pub(crate) fn open_plugin_view(ui: &AppWindow, vpath: &str) -> bool {
    plugin_document(vpath).map(|doc| editor::open(ui, doc)).is_some()
}

/// The file's bytes, unless it is too large to hand to a plugin.
fn preview_bytes(node: Node) -> Option<Vec<u8>> {
    match node {
        Node::PlainFile(p) => read_plain_for_preview(&p),
        Node::ArchiveFile(rpf, id) if rpf.entry(id).size() <= PREVIEW_MAX => rpf.read(id).ok(),
        Node::Rpf8File(rpf, i) => read_rpf8_for_preview(&rpf, i),
        Node::Gta4File(a, id) if a.entry(id).size() <= PREVIEW_MAX => a.read(id).ok(),
        Node::Rpf9File(rpf, i) => read_rpf9_for_preview(&rpf, i),
        _ => None,
    }
}

fn read_plain_for_preview(path: &Path) -> Option<Vec<u8>> {
    if std::fs::metadata(path).ok()?.len() > PREVIEW_MAX {
        return None;
    }
    std::fs::read(path).ok()
}

fn read_rpf8_for_preview(rpf: &rage_rpf::Rpf8, i: usize) -> Option<Vec<u8>> {
    let entry = rpf.entries()?.get(i)?;
    if entry.size() > PREVIEW_MAX {
        return None;
    }
    rpf.read(entry).ok()
}

fn read_rpf9_for_preview(rpf: &rage_rpf::Rpf9, i: usize) -> Option<Vec<u8>> {
    if rpf.entries().ok()?.get(i)?.size > PREVIEW_MAX {
        return None;
    }
    rpf.read_at(i).ok()
}

/// Runs a plugin's action on a file, folder or archive: asks for the files
/// it wants from disk, shows progress (cancellable), saves what it produces
/// (one file with a save dialog, several into a folder) and asks before its
/// changes are applied (see [`offer_plugin_writes`]).
pub(crate) fn run_plugin_action(ui: &AppWindow, action: plugins::ActionRef, vpath: String) {
    if action.modify && !ui.get_edit_mode() {
        ui.set_status(
            told(format!(
                "{} changes game files: unlock editing first (Read-only button in the toolbar).",
                action.title.trim_end_matches('…')
            ))
            .into(),
        );
        return;
    }
    if PENDING.with(|p| p.borrow().is_some()) {
        ui.set_status(told("Apply or cancel the waiting plugin changes first.").into());
        return;
    }
    if with_app(|a| a.busy) {
        return;
    }
    let game = with_app(|a| plugins::GameContext { dir: a.game_dir.clone(), keys: a.keys.clone() });
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let title = action.title.trim_end_matches('…').to_owned();
        let Some(picked) = pick_plugin_files(&action, &title, &weak) else { return };
        let _ = weak.upgrade_in_event_loop(move |ui| {
            start_plugin_run(&ui, action, vpath, picked, game);
        });
    });
}

/// Runs the action on the picked files in the background, unless another task runs.
fn start_plugin_run(
    ui: &AppWindow,
    action: plugins::ActionRef,
    vpath: String,
    picked: Vec<openrage_app::plugins::Picked>,
    game: plugins::GameContext,
) -> Option<JoinHandle<()>> {
    let title = action.title.trim_end_matches('…').to_owned();
    let cancel = begin_cancellable(ui, format!("{title}…"))?;
    let weak = ui.as_weak();
    Some(std::thread::spawn(move || {
        let mut last = Instant::now();
        let result = plugins::run(&action, &game, &vpath, &picked, &mut |done, total, path| {
            if last.elapsed() > Duration::from_millis(100) {
                last = Instant::now();
                let msg = format!("{title}: {done}/{total} — {path}");
                let _ = weak.upgrade_in_event_loop(move |ui| ui.set_status(told(msg).into()));
            }
            !cancel.load(Ordering::Relaxed)
        });
        let (msg, pending) = match result {
            Err(e) => (format!("{}: {e}", action.plugin_name), None),
            Ok(r) if r.cancelled => ("Cancelled; nothing was saved or changed.".to_owned(), None),
            Ok(r) => finish_plugin_run(&action, &title, r, game.dir.as_deref(), game.keys.clone()),
        };
        let _ = weak.upgrade_in_event_loop(move |ui| {
            set_busy(&ui, false, msg);
            if let Some(pending) = pending {
                offer_plugin_writes(&ui, pending);
            }
        });
    }))
}

/// Asks for the files the action wants from disk (none: an empty list); `None` when
/// the user cancelled the dialog or a file could not be read.
fn pick_plugin_files(
    action: &plugins::ActionRef,
    title: &str,
    weak: &Weak<AppWindow>,
) -> Option<Vec<openrage_app::plugins::Picked>> {
    let mut picked = Vec::new();
    if action.pick.is_empty() {
        return Some(picked);
    }
    let exts: Vec<&str> = action.pick.iter().map(String::as_str).collect();
    let dialog_title = if action.pick_title.is_empty() { title.to_owned() } else { action.pick_title.clone() };
    let paths = rfd::FileDialog::new().set_title(dialog_title).add_filter(exts.join(", "), &exts).pick_files()?;
    for path in paths {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match std::fs::read(&path) {
            Ok(data) => picked.push(openrage_app::plugins::Picked { name, data }),
            Err(e) => {
                let msg = format!("Cannot read {}: {e}", path.display());
                let _ = weak.upgrade_in_event_loop(move |ui| ui.set_status(told(msg).into()));
                return None;
            }
        }
    }
    Some(picked)
}

/// Saves the outputs of a finished run; returns the status text and, if the run wants to change files, those
/// changes, which are not applied yet.
fn finish_plugin_run(
    action: &plugins::ActionRef,
    title: &str,
    r: openrage_app::plugins::RunResult,
    game_dir: Option<&Path>,
    keys: Option<Arc<GtaVKeys>>,
) -> (String, Option<PendingWrites>) {
    let saved = if r.outputs.is_empty() { String::new() } else { save_plugin_outputs(title, &r.outputs) };
    let failures = match r.failures.first() {
        Some((path, error)) => format!("{} of {} files failed ({path}: {error})", r.failures.len(), r.files),
        None => String::new(),
    };
    if !r.writes.is_empty() {
        let Some(game_dir) = game_dir else {
            return (status_of(&[&saved, "No game is open to change", &failures]), None);
        };
        let message = status_of(&[&saved, &failures]);
        let pending = PendingWrites {
            plugin: action.plugin_name.clone(),
            title: title.to_owned(),
            writes: r.writes,
            game_dir: game_dir.to_owned(),
            keys,
            saved,
            failures,
        };
        return (message, Some(pending));
    }
    let mut message = status_of(&[&saved, &failures]);
    if message.is_empty() && r.outputs.is_empty() {
        let last = r.log.last().map(|l| format!(": {}", l.message)).unwrap_or_default();
        message = format!("{}: nothing to save or change{last}", action.plugin_name);
    }
    (message, None)
}

/// The parts of a run's status text that there are.
fn status_of(parts: &[&str]) -> String {
    parts.iter().copied().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" · ")
}

/// Whether the open game is still the one `pending` was run on.
fn same_game_open(pending: &PendingWrites) -> bool {
    with_app(|a| a.game_dir.as_deref() == Some(pending.game_dir.as_path()))
}

/// Lists a finished run's changes and asks whether to apply them. A run that is already waiting is not
/// replaced: the user has to decide about exactly the list on screen.
fn offer_plugin_writes(ui: &AppWindow, pending: PendingWrites) {
    let refusal = if PENDING.with(|p| p.borrow().is_some()) {
        Some(format!("{}: other plugin changes are still waiting; nothing was changed.", pending.plugin))
    } else if !same_game_open(&pending) {
        Some("The game changed; nothing was changed.".to_owned())
    } else {
        None
    };
    if let Some(refusal) = refusal {
        ui.set_status(told(status_of(&[&pending.saved, &refusal, &pending.failures])).into());
        return;
    }
    let files: Vec<InfoRow> = pending
        .writes
        .iter()
        .map(|w| InfoRow { key: w.vpath.as_str().into(), value: human_size(w.data.len() as u64).into() })
        .collect();
    ui.set_plugin_writes_title(format!("{}: {}", pending.plugin, pending.title).into());
    ui.set_plugin_writes_files(ModelRc::new(VecModel::from(files)));
    ui.set_plugin_writes_visible(true);
    PENDING.with(|p| *p.borrow_mut() = Some(pending));
}

/// Closes the confirmation dialog and hands out the run it was about.
fn close_plugin_writes(ui: &AppWindow) -> Option<PendingWrites> {
    let pending = PENDING.with(|p| p.borrow_mut().take())?;
    ui.set_plugin_writes_visible(false);
    ui.set_plugin_writes_files(ModelRc::default());
    Some(pending)
}

/// Cancel in the confirmation dialog: the changes are dropped.
pub(crate) fn cancel_plugin_writes(ui: &AppWindow) {
    if let Some(p) = close_plugin_writes(ui) {
        ui.set_status(told(status_of(&[&p.saved, "Nothing was changed.", &p.failures])).into());
    }
}

/// Drops waiting changes when another game was opened: they were made for the files of the previous one.
pub(crate) fn drop_stale_plugin_writes(ui: &AppWindow) {
    let stale = PENDING.with(|p| p.borrow().as_ref().is_some_and(|p| !same_game_open(p)));
    if stale {
        cancel_plugin_writes(ui);
    }
}

/// The run to apply now; `None` if there is none, it is for another game, or another task is running (then
/// it keeps waiting).
fn take_confirmed_writes(ui: &AppWindow) -> Option<PendingWrites> {
    drop_stale_plugin_writes(ui);
    if PENDING.with(|p| p.borrow().is_none()) {
        return None;
    }
    // A package install counts even if another task's end cleared the busy state.
    if with_app(|a| a.busy) || oiv_install_ui::installing() {
        ui.set_status(told("Wait for the running task to finish, then apply the changes.").into());
        return None;
    }
    close_plugin_writes(ui)
}

/// Applies confirmed changes; returns the status text and whether the mods folder may have changed.
fn apply_confirmed(p: &PendingWrites) -> (String, bool) {
    let description = format!("{}: {}", p.plugin, p.title);
    let group = openrage_app::plugins::group_name(&description);
    let result = openrage_app::plugins::apply_writes(&p.game_dir, p.keys.clone(), &p.writes, &description, &group);
    let changed = match &result {
        Ok(done) => format!("Changed {} (undo in History)", done.join(", ")),
        Err(e) => format!("Changing files failed: {e:#}"),
    };
    // A failure may come after some files were already changed, so the views are read again then too, unless
    // the run was refused before there even was a mods folder.
    let mods_changed = result.is_ok() || rage_mods::mods_dir(&p.game_dir).is_some();
    (status_of(&[&p.saved, &changed, &p.failures]), mods_changed)
}

/// Apply in the confirmation dialog.
pub(crate) fn apply_plugin_writes(ui: &AppWindow) {
    let Some(pending) = take_confirmed_writes(ui) else { return };
    set_busy(ui, true, format!("{}: applying changes…", pending.plugin));
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let (msg, mods_changed) = apply_confirmed(&pending);
        let _ = weak.upgrade_in_event_loop(move |ui| {
            if mods_changed {
                let current = with_app(|a| a.listing.as_ref().map(|l| l.vpath.clone())).unwrap_or_default();
                after_mods_change(&ui, &current);
            }
            set_busy(&ui, false, msg);
        });
    });
}

/// Saves the files an action produced; returns the status text ("" if the
/// user cancelled the dialog).
pub(crate) fn save_plugin_outputs(title: &str, outputs: &[openrage_plugins::OutputFile]) -> String {
    let write = |dir: &Path, o: &openrage_plugins::OutputFile| -> anyhow::Result<PathBuf> {
        // The host has checked that the names stay inside the folder.
        let rel = vfs::safe_relative_path(&o.name).ok_or_else(|| anyhow::anyhow!("bad file name {}", o.name))?;
        let path = dir.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&path, &o.data)?;
        Ok(path)
    };
    match outputs {
        [] => String::new(),
        [one] => {
            let name = one.name.rsplit('/').next().unwrap_or(&one.name);
            let Some(path) = rfd::FileDialog::new().set_title(title).set_file_name(name).save_file() else {
                return String::new();
            };
            match std::fs::write(&path, &one.data) {
                Ok(()) => format!("Saved {}", path.display()),
                Err(e) => format!("Saving failed: {e}"),
            }
        }
        many => {
            let dialog = format!("{title}: choose a folder for {} files", many.len());
            let Some(dir) = rfd::FileDialog::new().set_title(dialog).pick_folder() else { return String::new() };
            match many.iter().map(|o| write(&dir, o)).collect::<anyhow::Result<Vec<_>>>() {
                Ok(paths) => format!("Saved {} files in {}", paths.len(), dir.display()),
                Err(e) => format!("Saving failed: {e:#}"),
            }
        }
    }
}

#[cfg(test)]
mod tests;
