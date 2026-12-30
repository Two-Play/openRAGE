//! "Import glTF…", "Import OBJ…" and "Export to OBJ…" of the context menu of models and collisions. What was chosen
//! is kept in [`Choice`]; the window (`replace_model.slint`) only shows its [`view`]. Making the new file and
//! writing it run in the background; the work itself is `openrage_app::obj::replace`, as for the command line.

use std::cell::RefCell;

use openrage_app::obj::replace::{self, MAX_FURTHER_LODS, Request};

use crate::*;

/// What the user chose for one file of the game.
#[derive(Clone, Default)]
pub(crate) struct Choice {
    vpath: String,
    rdr2: bool,
    file: Option<PathBuf>,
    levels: Vec<PathBuf>,
    textures: bool,
    drawables: Vec<String>,
    drawable: usize,
    collision: Option<PathBuf>,
    from_original: bool,
    running: bool,
    error: String,
    /// What was done, and what to know about it, once it is.
    done: Option<(String, String)>,
}

thread_local! {
    static CHOICE: RefCell<Option<Choice>> = const { RefCell::new(None) };
    /// The window, kept for the next time once it was opened.
    static WINDOW: RefCell<Option<ReplaceModelWindow>> = const { RefCell::new(None) };
}

fn with_choice<R>(f: impl FnOnce(&mut Choice) -> R) -> Option<R> {
    CHOICE.with(|c| c.borrow_mut().as_mut().map(f))
}

pub(crate) fn window() -> Option<ReplaceModelWindow> {
    WINDOW.with(|w| w.borrow().as_ref().map(ComponentHandle::clone_strong))
}

/// Whether the meshes of a listed file can be replaced from a model file.
pub(crate) fn applies(item: &Item) -> bool {
    item.kind == ItemKind::Resource && replace::can_replace(&item.name) && !file_types::imports(item).is_empty()
}

impl Choice {
    fn new(vpath: String, rdr2: bool) -> Self {
        Self { vpath, rdr2, textures: true, ..Self::default() }
    }

    fn ext(&self) -> String {
        self.vpath.rsplit('.').next().unwrap_or_default().to_ascii_lowercase()
    }

    fn is_collision(&self) -> bool {
        matches!(self.ext().as_str(), "ybn" | "wbn" | "wbd")
    }

    /// Red Dead Redemption 2 also takes descriptions in XML, and so do GTA V's collisions.
    fn takes_xml(&self) -> bool {
        self.rdr2 || self.ext() == "ybn"
    }

    /// The models whose collision is replaced along with them.
    fn can_collision(&self) -> bool {
        !self.rdr2 && matches!(self.ext().as_str(), "ydr" | "wft")
    }

    /// A model of another file: with it come the levels and the collision an export wrote beside it.
    fn set_file(&mut self, file: PathBuf) {
        self.levels = if self.is_collision() { Vec::new() } else { replace::sibling_levels(&file) };
        self.collision = self.can_collision().then(|| replace::sibling_collision(&file)).flatten();
        self.file = Some(file);
        self.error.clear();
    }

    fn add_levels(&mut self, files: Vec<PathBuf>) {
        self.levels.extend(files);
        self.levels.truncate(MAX_FURTHER_LODS);
    }

    /// The drawable the model goes to, where there are several. An XML description is the whole dictionary.
    fn one_drawable(&self, file: &Path) -> Option<&str> {
        let one = self.drawables.len() > 1 && !replace::is_drawable_xml(file);
        self.drawables.get(self.drawable).map(String::as_str).filter(|_| one)
    }

    /// Makes the new file and puts it into the game: what was done, the warnings, and whether an archive was
    /// copied for it.
    fn run(&self, game_dir: &Path, keys: Option<Arc<GtaVKeys>>, donor: &str) -> anyhow::Result<Outcome> {
        let file = self.file.as_deref().ok_or_else(|| anyhow::anyhow!("no file chosen"))?;
        let request = Request {
            game_dir,
            keys: keys.clone(),
            vpath: &self.vpath,
            file,
            lods: &self.levels,
            textures: self.textures && !self.rdr2,
            shader: None,
            drawable: self.one_drawable(file),
            collision: self.collision.as_deref(),
            donor: Some(donor.trim()).filter(|d| !d.is_empty()),
            from_original: self.from_original,
            out_name: None,
        };
        let made = replace::build(&request)?;
        let (_, copied) = made.install(game_dir, keys, &self.vpath, file)?;
        Ok(Outcome { result: summary(&made.lines), warnings: made.warnings.join("\n"), copied })
    }
}

/// What came of a replacement.
#[derive(Debug)]
struct Outcome {
    result: String,
    warnings: String,
    copied: bool,
}

/// The lines of a replacement for the window: what came of it, then what went where, without the padding
/// that makes columns of it in a terminal.
fn summary(lines: &[String]) -> String {
    let (went, came): (Vec<&String>, Vec<&String>) = lines.iter().partition(|l| l.contains(" → "));
    let plain = |l: &String| l.split_whitespace().collect::<Vec<_>>().join(" ");
    came.into_iter().chain(went).map(plain).collect::<Vec<_>>().join("\n")
}

/// A chosen file by its name: a whole path would be cut off before it.
fn text_of(path: &Path) -> SharedString {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default().into()
}

/// What the window shows of `c`.
fn view(c: &Choice) -> ReplaceModelView {
    let (result, warnings) = c.done.clone().unwrap_or_default();
    ReplaceModelView {
        path: c.vpath.as_str().into(),
        is_collision: c.is_collision(),
        takes_xml: c.takes_xml(),
        file: c.file.as_deref().map(text_of).unwrap_or_default(),
        levels: ModelRc::new(VecModel::from(c.levels.iter().map(|p| text_of(p)).collect::<Vec<_>>())),
        can_add_level: c.file.is_some() && c.levels.len() < MAX_FURTHER_LODS,
        can_textures: !c.is_collision() && !c.rdr2,
        textures: c.textures,
        drawables: ModelRc::new(VecModel::from(c.drawables.iter().map(SharedString::from).collect::<Vec<_>>())),
        drawable: c.drawable as i32,
        can_collision: c.can_collision(),
        collision: c.collision.as_deref().map(text_of).unwrap_or_default(),
        can_donor: c.rdr2 && c.is_collision(),
        from_original: c.from_original,
        can_replace: c.file.is_some() && !c.running,
        running: c.running,
        done: c.done.is_some(),
        result: result.into(),
        warnings: warnings.into(),
        error: c.error.as_str().into(),
    }
}

fn refresh() {
    if let (Some(v), Some(win)) = (with_choice(|c| view(c)), window()) {
        win.set_view(v);
    }
}

/// Opens the window for the selected file.
pub(crate) fn open(ui: &AppWindow) {
    let Some((vpath, _)) = selected_entry() else { return };
    if with_choice(|c| c.running) == Some(true) {
        if let Some(win) = window() {
            let _ = win.show();
        }
        return;
    }
    let win = match window() {
        Some(w) => w,
        None => {
            let Ok(win) = ReplaceModelWindow::new() else { return };
            wire(&win, ui);
            WINDOW.with(|w| *w.borrow_mut() = Some(win.clone_strong()));
            win
        }
    };
    let (game, keys) = with_app(|a| (a.game_dir.clone(), a.keys.clone()));
    let Some(game) = game else { return };
    CHOICE.with(|c| *c.borrow_mut() = Some(Choice::new(vpath.clone(), rage_mods::overlay::is_rdr2(&game))));
    win.set_donor(SharedString::new());
    win.set_theme_mode(ui.get_theme_mode());
    win.set_edit_mode(ui.get_edit_mode());
    win.set_overlay_folder(ui.get_overlay_folder());
    crate::accent::apply(&win);
    refresh();
    let _ = win.show();
    list_drawables(ui, game, keys, vpath);
}

/// Finds out in the background what a dictionary holds.
fn list_drawables(ui: &AppWindow, game: PathBuf, keys: Option<Arc<GtaVKeys>>, vpath: String) {
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let found = replace::entries(&game, keys, &vpath);
        let _ = weak.upgrade_in_event_loop(move |_| {
            // Another file may have been chosen meanwhile.
            with_choice(|c| {
                if c.vpath == vpath {
                    match found {
                        Ok(names) => c.drawables = names,
                        Err(e) => c.error = format!("Cannot read the file: {e:#}"),
                    }
                }
            });
            refresh();
        });
    });
}

fn wire(win: &ReplaceModelWindow, ui: &AppWindow) {
    let main = ui.as_weak();
    win.on_action(move |what, value| with_ui(&main, |ui| action(ui, &what, value)));
    let main = ui.as_weak();
    win.on_set_edit_mode(move |on| with_ui(&main, |ui| ui.set_edit_mode(on)));
    win.window().on_close_requested(|| {
        if with_choice(|c| c.running) == Some(true) {
            return slint::CloseRequestResponse::KeepWindowShown;
        }
        slint::CloseRequestResponse::HideWindow
    });
}

/// The window follows the main window's edit mode, theme and accent.
pub(crate) fn set_edit_mode(on: bool) {
    if let Some(win) = window() {
        win.set_edit_mode(on);
    }
}

pub(crate) fn set_theme(mode: i32) {
    if let Some(win) = window() {
        win.set_theme_mode(mode);
    }
}

pub(crate) fn set_accent() {
    if let Some(win) = window() {
        crate::accent::apply(&win);
    }
}

/// The model file, as chosen in the file dialog.
pub(crate) fn choose_file(file: PathBuf) {
    with_choice(|c| c.set_file(file));
    refresh();
}

/// A button or choice of the window (see `ReplaceModelWindow`); `ui` is the main window.
pub(crate) fn action(ui: &AppWindow, what: &str, value: i32) {
    let index = usize::try_from(value).unwrap_or(0);
    match what {
        "file" => pick(ui, false, |mut files| choose_file(files.swap_remove(0))),
        "level" => pick(ui, true, |files| {
            with_choice(|c| c.add_levels(files));
            refresh();
        }),
        "collision" => pick(ui, false, |mut files| {
            with_choice(|c| c.collision = Some(files.swap_remove(0)));
            refresh();
        }),
        "replace" => start(ui),
        "cancel" => close(),
        _ => {
            with_choice(|c| match what {
                "level-remove" if index < c.levels.len() => {
                    c.levels.remove(index);
                }
                "textures" => c.textures = value != 0,
                "original" => c.from_original = value != 0,
                "drawable" => c.drawable = index,
                "collision-remove" => c.collision = None,
                _ => log::warn!("unknown action {what} of the replace window"),
            });
        }
    }
    refresh();
}

fn close() {
    if with_choice(|c| c.running) == Some(true) {
        return;
    }
    if let Some(win) = window() {
        let _ = win.hide();
    }
}

/// Asks for model files; `apply` gets them, at least one.
fn pick(ui: &AppWindow, several: bool, apply: fn(Vec<PathBuf>)) {
    let weak = ui.as_weak();
    let xml = with_choice(|c| !several && c.takes_xml()) == Some(true);
    let start = with_choice(|c| c.file.as_ref().and_then(|f| f.parent().map(Path::to_path_buf))).flatten();
    std::thread::spawn(move || {
        let mut kinds = vec!["glb", "gltf", "obj"];
        if xml {
            kinds.push("xml");
        }
        let mut dialog = rfd::FileDialog::new().set_title("Model file").add_filter("Models", &kinds);
        if let Some(dir) = start {
            dialog = dialog.set_directory(dir);
        }
        let files = if several { dialog.pick_files() } else { dialog.pick_file().map(|f| vec![f]) };
        if let Some(files) = files.filter(|f| !f.is_empty()) {
            let _ = weak.upgrade_in_event_loop(move |_| apply(files));
        }
    });
}

/// Makes the new file and writes it, in the background.
fn start(ui: &AppWindow) {
    if mods_ui::refuse_while_writing(ui) {
        with_choice(|c| c.error = mods_ui::WAIT_FOR_TASK.to_owned());
        return;
    }
    let (game, keys) = with_app(|a| (a.game_dir.clone(), a.keys.clone()));
    let Some(game) = game else { return };
    let ready = with_choice(|c| {
        (c.file.is_some() && !c.running && c.done.is_none()).then(|| {
            c.running = true;
            c.error.clear();
            c.clone()
        })
    });
    let Some(choice) = ready.flatten() else { return };
    let donor = window().map(|w| w.get_donor().to_string()).unwrap_or_default();
    set_busy(ui, true, format!("Writing into the {} folder…", write_folder()));
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        // A panic must not leave the program busy for good.
        let run = std::panic::AssertUnwindSafe(|| choice.run(&game, keys, &donor));
        let result = std::panic::catch_unwind(run)
            .unwrap_or_else(|_| Err(anyhow::anyhow!("the replacement stopped unexpectedly (see the log)")));
        let _ = weak.upgrade_in_event_loop(move |ui| {
            set_busy(&ui, false, String::new());
            finish(&ui, &choice, result);
        });
    });
}

/// After replacing: the list and preview again, and the outcome in the window.
fn finish(ui: &AppWindow, choice: &Choice, result: anyhow::Result<Outcome>) {
    let name = choice.vpath.rsplit('/').next().unwrap_or(&choice.vpath).to_owned();
    match result {
        Ok(done) => {
            let folder = browser::parent(&choice.vpath).unwrap_or_default();
            let current = with_app(|a| a.listing.as_ref().map(|l| l.vpath.clone())).unwrap_or_default();
            // Only where the file is shown; the user may have gone elsewhere.
            let here = current.eq_ignore_ascii_case(&folder);
            show_applied(ui, &current, here.then_some(name.as_str()));
            let mut said = format!("Replaced the meshes of {name}");
            if done.copied {
                said.push_str(&format!(" (archive copied into the {} folder first)", write_folder()));
            }
            if let Some(note) = overlay_note() {
                said.push_str(&format!(" — {note}"));
            }
            ui.set_status(said.into());
            with_choice(|c| {
                c.running = false;
                c.done = Some((done.result, done.warnings));
            });
        }
        Err(e) => {
            log::error!("Replacing the meshes of {} failed: {e:#}", choice.vpath);
            ui.set_status(failed(format!("{name} was not changed: {e:#}")).into());
            with_choice(|c| {
                c.running = false;
                c.error = format!("Nothing was changed: {e:#}");
            });
        }
    }
    refresh();
}

/// Asks for a folder and writes the model or collision there as OBJ, with its materials and pictures.
pub(crate) fn export_obj(ui: &AppWindow, vpath: String) {
    let title = export_title(Format::Obj);
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let name = vpath.rsplit('/').next().unwrap_or(&vpath).to_owned();
        let Some(dir) = rfd::FileDialog::new().set_title(title).pick_folder() else { return };
        let _ = weak.upgrade_in_event_loop(move |ui| {
            export_obj_into(&ui, vpath, name, dir);
        });
    });
}

/// Writes the OBJ files into `dir` in the background, unless a writer runs.
fn export_obj_into(ui: &AppWindow, vpath: String, name: String, dir: PathBuf) -> Option<std::thread::JoinHandle<()>> {
    let (game, keys) = with_app(|a| (a.game_dir.clone(), a.keys.clone()));
    let game = game?;
    mods_ui::start_export(ui, mods_ui::main_only(), move || {
        let stem = name.split('.').next().unwrap_or(&name);
        let result = openrage_app::obj::export::export(&game, keys, &vpath, stem)
            .and_then(|made| Ok((made.save_beside(&dir)?, made)));
        match result {
            Ok((main, made)) => {
                let mut said = format!(
                    "Exported {} ({} triangles, {} detail level(s))",
                    main.display(),
                    made.triangles,
                    made.levels.max(1)
                );
                made.notes.iter().for_each(|n| said.push_str(&format!(" — {n}")));
                said
            }
            Err(e) => failed(format!("Cannot export {name} as OBJ: {e:#}")),
        }
    })
}

#[cfg(test)]
mod tests;
