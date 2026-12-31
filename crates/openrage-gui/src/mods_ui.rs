//! Mods: the history of changes and installing OpenIV packages.

use crate::*;

/// The journal of the mods folder, newest first, or why it cannot be read.
pub(crate) fn journal_entries() -> Result<Vec<openrage_app::journal::Entry>, String> {
    let Some(mods) = with_app(|a| a.game_dir.clone()).and_then(|d| rage_mods::mods_dir(&d)) else {
        return Ok(Vec::new());
    };
    openrage_app::journal::Journal::new(&mods).entries().map_err(|e| format!("The history cannot be read: {e:#}"))
}

/// Shows the history in the file list (the alternative to its own window).
pub(crate) fn show_history_in_list(ui: &AppWindow) {
    show_history(ui, true);
}

pub(crate) fn show_history(ui: &AppWindow, record: bool) {
    let (entries, unreadable) = match journal_entries() {
        Ok(entries) => (entries, None),
        Err(e) => (Vec::new(), Some(e)),
    };
    let items: Vec<Item> = entries
        .iter()
        .map(|e| {
            let place = if e.kind.in_game() {
                format!("game folder: {}", e.archive)
            } else {
                format!("{}/{}", overlay_name(), e.archive)
            };
            Item {
                name: e.description.clone(),
                kind: if e.archive.to_ascii_lowercase().ends_with(".rpf") { ItemKind::Archive } else { ItemKind::File },
                size: 0,
                info: e.group.clone().unwrap_or_default(),
                entry: None,
                vpath: Some(e.archive.clone()),
                mark: None,
                detail: Some(place),
            }
        })
        .collect();
    let summary = unreadable.unwrap_or_else(|| format!("{} recorded changes", items.len()));
    let vpath = browser::HISTORY_PATH.to_owned();
    with_app(|a| {
        if record {
            a.history.push(&vpath);
        }
        a.listing = Some(Listing { vpath: vpath.clone(), origin: Origin::Base, location: Location::History, items });
        a.selected = None;
        a.filter.clear();
    });
    ui.set_filter(SharedString::new());
    set_location(ui, &vpath);
    ui.set_search_mode(true);
    ui.set_show_language(false);
    ui.set_search_summary(told(summary).into());
    ui.set_tree_selected(-1);
    refresh_files(ui, None);
    show_folder_info(ui);
    update_nav_buttons(ui);
}

pub(crate) fn after_mods_change(ui: &AppWindow, current: &str) {
    with_app(|a| a.overlay = true);
    ui.set_mods_available(true);
    ui.set_mods_overlay(true);
    rebuild_tree(ui);
    // At once: a folder that is shown later clears the message of what was done.
    show_again(ui, current);
    refresh_undo(ui);
}

pub(crate) fn pick_package(ui: &AppWindow) {
    let weak = ui.as_weak();
    let title = crate::file_types::text("Install OpenIV package");
    std::thread::spawn(move || {
        let Some(file) = rfd::FileDialog::new().set_title(title).add_filter("OpenIV package", &["oiv"]).pick_file()
        else {
            return;
        };
        let _ = weak.upgrade_in_event_loop(move |ui| open_package(&ui, file));
    });
}

/// Whether something is writing into the game's folders, so that no other change may start: a task holds the
/// busy state, or a package is being installed (which counts even if another task's end cleared that state).
/// Says so in the status bar and the history window. Menus, shortcuts and other windows reach the handlers
/// whatever the main window greys out, so they ask here.
pub(crate) fn refuse_while_writing(ui: &AppWindow) -> bool {
    let writing = with_app(|a| a.busy) || oiv_install_ui::installing();
    if writing {
        ui.set_status(told(WAIT_FOR_TASK).into());
        history::refresh(ui);
    }
    writing
}

pub(crate) const WAIT_FOR_TASK: &str = "Wait until the running task has finished, then try again.";

/// What another window does when its export is refused (`true`) or starts; the main window says it anyway.
pub(crate) type Notice = Box<dyn FnOnce(bool) + Send>;

/// For an export asked for in the main window.
pub(crate) fn main_only() -> Notice {
    Box::new(|_| {})
}

/// Shows [`WAIT_FOR_TASK`] in a status line of another window too, if it is still open. An export that starts
/// takes it away again, so that the text does not outlive what it was about.
pub(crate) fn also_in<W: ComponentHandle + 'static>(
    win: slint::Weak<W>,
    shown: fn(&W) -> SharedString,
    show: fn(&W, SharedString),
) -> Notice {
    Box::new(move |refused| {
        let Some(win) = win.upgrade() else { return };
        if refused {
            show(&win, WAIT_FOR_TASK.into());
        } else if shown(&win) == WAIT_FOR_TASK {
            show(&win, SharedString::new());
        }
    })
}

/// Runs an export in the background, unless another task runs: a writer may be rewriting the files the export
/// reads. It holds the busy state, so that no writer starts beside it either; what `job` returns is the main
/// window's status afterwards. Exports ask here after their file dialog, as a writer can start while that is open.
pub(crate) fn start_export(
    ui: &AppWindow,
    notice: Notice,
    job: impl FnOnce() -> String + Send + 'static,
) -> Option<std::thread::JoinHandle<()>> {
    let refused = refuse_while_writing(ui);
    notice(refused);
    if refused {
        return None;
    }
    set_busy(ui, true, "Exporting…".into());
    let weak = ui.as_weak();
    Some(std::thread::spawn(move || {
        // A panic must not leave the program busy for good.
        let message = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job))
            .unwrap_or_else(|_| failed("The export stopped unexpectedly (see the log).".into()));
        let _ = slint::invoke_from_event_loop(move || {
            // Released even when the window is gone.
            with_app(|a| a.busy = false);
            if let Some(ui) = weak.upgrade() {
                set_busy(&ui, false, message);
            }
        });
    }))
}

/// Reads a package, previews it and shows it in the install window.
pub(crate) fn open_package(ui: &AppWindow, file: PathBuf) {
    // The window keeps the package it is installing; another one must not take its place.
    if oiv_install_ui::installing() {
        ui.set_status(told("Wait until the package has been installed, then open the next one.").into());
        return;
    }
    let Some((game_dir, keys)) = with_app(|a| a.game_dir.clone().map(|d| (d, a.keys.clone()))) else { return };
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let _ = weak.upgrade_in_event_loop(|ui| ui.set_status(told("Reading package…").into()));
        let result = openrage_app::oiv::Package::open(&file).and_then(|mut pkg| {
            // One of several contents is shown first; the window lists the others.
            if let Some(first) = pkg.choices(&game_dir).first() {
                pkg.choose(*first)?;
            }
            openrage_app::oiv::install::preview(&game_dir, keys, &pkg).map(|r| (pkg, r))
        });
        let _ = weak.upgrade_in_event_loop(move |ui| match result {
            // An installation that started while this package was read keeps the window.
            Ok(_) if oiv_install_ui::installing() => {}
            Ok((pkg, report)) => {
                ui.set_status(SharedString::new());
                let offer = oiv_install_ui::offer(&pkg.metadata, &report);
                let contents = oiv_install_ui::contents(&pkg, &game_dir);
                with_app(|a| a.package = Some(Arc::new(pkg)));
                oiv_install_ui::show(&ui, offer);
                oiv_install_ui::set_contents(contents);
            }
            Err(e) => show_error(&ui, format!("Could not read the package: {e:#}")),
        });
    });
}

/// Chooses the `n`-th of the contents the window lists and shows what installing that one would do.
pub(crate) fn choose_content(ui: &AppWindow, n: usize) {
    let shown = with_app(|a| Some((a.game_dir.clone()?, a.keys.clone(), a.package.clone()?)));
    let Some((game_dir, keys, old)) = shown.filter(|_| !oiv_install_ui::installing()) else { return };
    let mut pkg = (*old).clone();
    let Some(&content) = pkg.choices(&game_dir).get(n) else { return };
    if pkg.choose(content).is_err() {
        return;
    }
    // Chosen at once, so that Install never means the content chosen before.
    let pkg = Arc::new(pkg);
    with_app(|a| a.package = Some(Arc::clone(&pkg)));
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let result = openrage_app::oiv::install::preview(&game_dir, keys, &pkg);
        let _ = weak.upgrade_in_event_loop(move |ui| {
            // Another content or package chosen meanwhile has its own preview.
            let current = with_app(|a| a.package.as_ref().is_some_and(|p| Arc::ptr_eq(p, &pkg)));
            if !current || oiv_install_ui::installing() {
                return;
            }
            match result {
                Ok(report) => oiv_install_ui::set_offer(oiv_install_ui::offer(&pkg.metadata, &report)),
                Err(e) => show_error(&ui, format!("Could not read the package: {e:#}")),
            }
        });
    });
}

/// How many changes of the package `group` the journal of the game's mods folder holds (callable from any thread).
fn recorded(game_dir: &Path, group: &str) -> usize {
    rage_mods::mods_dir(game_dir)
        .and_then(|m| openrage_app::journal::Journal::new(&m).entries().ok())
        .map_or(0, |entries| entries.iter().filter(|e| e.group.as_deref() == Some(group)).count())
}

pub(crate) fn install_package(ui: &AppWindow) {
    let Some((game_dir, keys, pkg, current)) = with_app(|a| {
        Some((
            a.game_dir.clone()?,
            a.keys.clone(),
            a.package.clone()?,
            a.listing.as_ref().map(|l| l.vpath.clone()).unwrap_or_default(),
        ))
    }) else {
        return;
    };
    // A second click while installing leaves the window as it is.
    let again = oiv_install_ui::installing();
    if refuse_while_writing(ui) {
        if !again {
            let error = WAIT_FOR_TASK.to_owned();
            oiv_install_ui::set_result(oiv_install_ui::Stage::Failed { error, kept: 0 });
        }
        return;
    }
    let name = openrage_app::oiv::install::group_name(&pkg);
    let before = recorded(&game_dir, &name);
    oiv_install_ui::set_installing();
    // Without Cancel: an installation cannot stop halfway.
    set_busy(ui, true, format!("Installing \"{name}\"…"));
    history::refresh(ui);
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let started = Instant::now();
        // A panic must not leave the program busy for good.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            openrage_app::oiv::install::install(&game_dir, keys, &pkg).map(drop)
        }))
        .unwrap_or_else(|_| Err(anyhow::anyhow!("the installation stopped unexpectedly (see the log)")));
        // Whatever an error left behind: the changes written before it stay in History.
        let kept = recorded(&game_dir, &name).saturating_sub(before);
        let seconds = started.elapsed().as_secs_f32();
        let _ = slint::invoke_from_event_loop(move || {
            // Released even when the window is gone.
            with_app(|a| a.busy = false);
            if let Some(ui) = weak.upgrade() {
                finish_install(&ui, &name, &current, seconds, kept, result);
            }
        });
    });
}

/// Ends the busy state of an installation and shows how it went.
fn finish_install(ui: &AppWindow, name: &str, current: &str, seconds: f32, kept: usize, result: anyhow::Result<()>) {
    set_busy(ui, false, String::new());
    match result {
        Ok(()) => {
            with_app(|a| a.package = None);
            after_mods_change(ui, current);
            ui.set_installed_notice(name.into());
            mod_loader_ui::refresh(ui);
            ui.set_status(told(format!("Installed \"{name}\" in {seconds:.1}s — uninstall it from History.")).into());
            // Only a long installation is worth its time.
            let seconds = if seconds >= 1.0 { format!("{seconds:.1}") } else { String::new() };
            oiv_install_ui::set_result(oiv_install_ui::Stage::Done { seconds });
        }
        Err(e) => {
            if kept > 0 {
                after_mods_change(ui, current);
            }
            ui.set_status(told(format!("Could not install \"{name}\": {e:#}")).into());
            history::refresh(ui);
            let error = openrage_app::mods::explain_error(&e);
            oiv_install_ui::set_result(oiv_install_ui::Stage::Failed { error, kept });
        }
    }
}

pub(crate) fn uninstall_selected_group(ui: &AppWindow) {
    let group = ui.get_history_group().to_string();
    let Some(game_dir) = with_app(|a| a.game_dir.clone()) else { return };
    if group.is_empty() || refuse_while_writing(ui) {
        return;
    }
    set_busy(ui, true, format!("Uninstalling \"{group}\"…"));
    history::refresh(ui);
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let result = openrage_app::oiv::install::uninstall(&game_dir, &group);
        let _ = weak.upgrade_in_event_loop(move |ui| {
            set_busy(&ui, false, String::new());
            ui.set_installed_notice(SharedString::new());
            after_mods_change(&ui, browser::HISTORY_PATH);
            ui.set_status(
                told(match result {
                    Ok(done) => format!("Uninstalled \"{group}\" ({} changes undone).", done.len()),
                    Err(e) => format!("Could not uninstall \"{group}\": {e:#}"),
                })
                .into(),
            );
        });
    });
}

#[cfg(test)]
mod tests;
