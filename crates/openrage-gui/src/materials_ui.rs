//! The materials of a model in a window of their own: numbers, textures, preset and when they are drawn. What was
//! typed is kept in [`Open`] until it is saved; the window (`materials.slint`) only shows its [`view`]. Reading and
//! writing run in the background; the work itself is `openrage_app::materials`, as for the command line.

use std::cell::RefCell;
use std::collections::BTreeMap;

use openrage_app::materials::{self, Materials, Presets, change, show};
use rage_formats::materials::{Change, Edit, Group, Layout, Material, Value};
use slint::Model;

use crate::*;

/// What of a material was changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum What {
    /// The preset comes first: a draw bucket chosen as well is the one that counts.
    Preset,
    Bucket,
    Param(usize),
}

/// The model in the window.
#[derive(Default)]
struct Open {
    vpath: String,
    found: Option<Materials>,
    presets: Presets,
    group: usize,
    material: usize,
    /// Changes not saved yet, as typed or chosen: by drawable and material.
    changed: BTreeMap<(usize, usize, What), String>,
    running: bool,
    /// The window closes once the changes are saved.
    closing: bool,
    /// Another model that was to be opened while changes here are not saved.
    waiting: String,
    said: String,
    error: String,
}

thread_local! {
    static OPEN: RefCell<Open> = RefCell::new(Open::default());
    /// The window, kept for the next time once it was opened.
    static WINDOW: RefCell<Option<MaterialsWindow>> = const { RefCell::new(None) };
}

fn with_open<R>(f: impl FnOnce(&mut Open) -> R) -> R {
    OPEN.with(|o| f(&mut o.borrow_mut()))
}

pub(crate) fn window() -> Option<MaterialsWindow> {
    WINDOW.with(|w| w.borrow().as_ref().map(ComponentHandle::clone_strong))
}

impl Open {
    fn groups(&self) -> &[Group] {
        self.found.as_ref().map_or(&[], |f| &f.groups)
    }

    fn shown(&self) -> Option<&Material> {
        self.groups().get(self.group)?.materials.get(self.material)
    }

    fn change_of(&self, what: What) -> Option<&str> {
        self.changed.get(&(self.group, self.material, what)).map(String::as_str)
    }

    /// Keeps `text` for the shown material, or forgets it when it is what the file has (`stored`).
    fn set(&mut self, what: What, text: String, stored: &str) {
        let key = (self.group, self.material, what);
        if text == stored {
            self.changed.remove(&key);
        } else {
            self.changed.insert(key, text);
        }
        self.said.clear();
        self.waiting.clear();
        self.error = self.edits().err().map(|e| format!("{e:#}")).unwrap_or_default();
    }

    fn typed(&mut self, param: usize, text: &str) {
        let Some(stored) = self.shown().and_then(|m| m.params.get(param)).map(|p| show(&p.value)) else { return };
        self.set(What::Param(param), text.to_owned(), &stored);
    }

    fn choose_bucket(&mut self, bucket: usize) {
        let Some(stored) = self.shown().map(|m| m.bucket.to_string()) else { return };
        self.set(What::Bucket, bucket.to_string(), &stored);
    }

    /// Another preset, which says when the material is drawn.
    fn choose_preset(&mut self, index: usize) {
        let Some(m) = self.shown() else { return };
        let Some(name) = self.presets.of(m).get(index).map(|p| p.name.clone()) else { return };
        let stored = m.preset.clone().unwrap_or_default().to_ascii_lowercase();
        self.changed.remove(&(self.group, self.material, What::Bucket));
        self.set(What::Preset, name, &stored);
    }

    /// The draw bucket the shown material will have.
    fn bucket(&self, m: &Material) -> u8 {
        let chosen = self.change_of(What::Bucket).and_then(|b| b.parse().ok());
        let preset = || self.presets.fitting(m, self.change_of(What::Preset)?).ok().map(|p| p.bucket);
        chosen.or_else(preset).unwrap_or(m.bucket)
    }

    /// What was changed, for the file; the first thing that cannot be written is the error.
    fn edits(&self) -> anyhow::Result<Vec<Edit>> {
        let mut out = Vec::new();
        for (&(group, material, what), text) in &self.changed {
            let m = self.groups().get(group).and_then(|g| g.materials.get(material));
            let m = m.ok_or_else(|| anyhow::anyhow!("material {material} is gone"))?;
            let change = match what {
                What::Preset => {
                    let preset = self.presets.fitting(m, text)?;
                    Change::Preset(preset.name.clone(), preset.bucket)
                }
                What::Bucket => Change::Bucket(materials::bucket(text)?),
                What::Param(i) => match m.params.get(i) {
                    Some(p) => change(i, p, text)?,
                    None => anyhow::bail!("material {material} has no parameter {i}"),
                },
            };
            out.push(Edit { group, material, change });
        }
        Ok(out)
    }
}

/// What the window shows of `o`.
fn view(o: &Open) -> MaterialsView {
    let list = |names: Vec<SharedString>| ModelRc::new(VecModel::from(names));
    let groups = o.groups();
    let gta6 = o.found.as_ref().is_some_and(|f| f.layout == Layout::Gta6);
    let entries = groups.get(o.group).map(|g| &g.materials[..]).unwrap_or_default().iter().enumerate();
    let entries: Vec<MaterialEntry> = entries
        .map(|(i, m)| MaterialEntry {
            shader: m.shader.as_str().into(),
            changed: o.changed.keys().any(|(g, n, _)| (*g, *n) == (o.group, i)),
        })
        .collect();
    let mut v = MaterialsView {
        path: o.vpath.as_str().into(),
        name: name_of(&o.vpath).into(),
        waiting: o.waiting.as_str().into(),
        loading: o.found.is_none() && o.error.is_empty(),
        running: o.running,
        drawables: list((0..groups.len()).map(|i| i.to_string().into()).collect()),
        drawable: o.group as i32,
        materials: ModelRc::new(VecModel::from(entries)),
        material: o.material as i32,
        changes: o.changed.len() as i32,
        said: o.said.as_str().into(),
        keys: gta6,
        note: if gta6 { openrage_app::gta6::install::NOT_LOADED.into() } else { SharedString::new() },
        error: o.error.as_str().into(),
        ..Default::default()
    };
    if let Some(m) = o.shown() {
        let presets = o.presets.of(m);
        let preset = o.change_of(What::Preset).or(m.preset.as_deref()).unwrap_or_default();
        v.preset = presets.iter().position(|p| p.name.eq_ignore_ascii_case(preset)).map_or(-1, |i| i as i32);
        v.presets = list(presets.iter().map(|p| p.name.as_str().into()).collect());
        v.bucket = i32::from(o.bucket(m));
        let params = m.params.iter().enumerate().map(|(i, p)| MaterialParam {
            name: p.name.as_str().into(),
            value: o.change_of(What::Param(i)).map_or_else(|| show(&p.value), str::to_owned).into(),
            texture: matches!(p.value, Value::Texture { .. }),
            inside: matches!(p.value, Value::Texture { inside: true, .. }) && o.change_of(What::Param(i)).is_none(),
        });
        v.params = ModelRc::new(VecModel::from(params.collect::<Vec<_>>()));
    }
    v
}

fn name_of(vpath: &str) -> &str {
    vpath.rsplit('/').next().unwrap_or(vpath)
}

fn refresh() {
    if let Some(win) = window() {
        win.set_view(with_open(|o| view(o)));
    }
}

/// While typing in a row: the list stays the same, or the cursor would jump. The row takes the text, so that it is
/// still there after scrolling.
fn refresh_but_rows(param: usize) {
    if let Some(win) = window() {
        let rows = win.get_view().params;
        let new = with_open(|o| view(o));
        if let Some(row) = new.params.row_data(param) {
            rows.set_row_data(param, row);
        }
        win.set_view(MaterialsView { params: rows, ..new });
    }
}

/// Opens the window for the model at `vpath`.
pub(crate) fn open(ui: &AppWindow, vpath: String) {
    let busy = with_open(|o| {
        let busy = o.running || !o.changed.is_empty();
        if busy {
            // What was changed there is not saved yet; the window says so.
            let other = !o.vpath.eq_ignore_ascii_case(&vpath);
            o.waiting = if other { name_of(&vpath).to_owned() } else { String::new() };
        }
        busy
    });
    if busy {
        refresh();
        if let Some(win) = window() {
            let _ = win.show();
        }
        return;
    }
    let (game, keys) = with_app(|a| (a.game_dir.clone(), a.keys.clone()));
    let Some(game) = game else { return };
    let win = match window() {
        Some(w) => w,
        None => {
            let Ok(win) = MaterialsWindow::new() else { return };
            wire(&win, ui);
            WINDOW.with(|w| *w.borrow_mut() = Some(win.clone_strong()));
            win
        }
    };
    with_open(|o| *o = Open { vpath: vpath.clone(), ..Open::default() });
    win.set_theme_mode(ui.get_theme_mode());
    win.set_edit_mode(ui.get_edit_mode());
    win.set_overlay_folder(ui.get_overlay_folder());
    crate::accent::apply(&win);
    refresh();
    let _ = win.show();
    load(ui, game, keys, vpath);
}

/// Reads the model and the game's presets in the background.
fn load(ui: &AppWindow, game: PathBuf, keys: Option<Arc<GtaVKeys>>, vpath: String) {
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let read = materials::read(&game, keys.clone(), &vpath).map(|found| {
            let presets = Presets::of_game(&game, keys, found.layout);
            (found, presets)
        });
        let _ = weak.upgrade_in_event_loop(move |_| {
            with_open(|o| {
                // Another model may have been opened meanwhile.
                if o.vpath != vpath {
                    return;
                }
                match read {
                    Ok((found, presets)) => (o.found, o.presets) = (Some(found), presets),
                    Err(e) => o.error = format!("Cannot read the materials: {e:#}"),
                }
            });
            refresh();
        });
    });
}

fn wire(win: &MaterialsWindow, ui: &AppWindow) {
    let main = ui.as_weak();
    win.on_action(move |what, value| with_ui(&main, |ui| action(ui, &what, value)));
    win.on_typed(|param, text| {
        let param = usize::try_from(param).unwrap_or(usize::MAX);
        with_open(|o| o.typed(param, &text));
        refresh_but_rows(param);
    });
    let main = ui.as_weak();
    win.on_set_edit_mode(move |on| with_ui(&main, |ui| ui.set_edit_mode(on)));
    win.window().on_close_requested(|| match may_close() {
        true => {
            with_open(|o| *o = Open::default());
            slint::CloseRequestResponse::HideWindow
        }
        false => slint::CloseRequestResponse::KeepWindowShown,
    });
}

/// Whether nothing is lost when the window closes; if changes are not saved, it comes to the front and asks.
pub(crate) fn may_close() -> bool {
    let (running, changed) = with_open(|o| (o.running, !o.changed.is_empty()));
    if let Some(win) = window().filter(|_| running || changed) {
        win.set_confirm_close(!running);
        let _ = win.show();
    }
    !running && !changed
}

/// Closes the window and forgets the model with everything changed in it.
fn close() {
    with_open(|o| *o = Open::default());
    if let Some(win) = window() {
        win.set_confirm_close(false);
        let _ = win.hide();
    }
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

/// A button or choice of the window (see `MaterialsWindow`); `ui` is the main window.
fn action(ui: &AppWindow, what: &str, value: i32) {
    let index = usize::try_from(value).unwrap_or(0);
    match what {
        "save" => save(ui),
        "save-and-close" => {
            with_open(|o| o.closing = true);
            save(ui);
            // Not started: the window says why and stays.
            with_open(|o| o.closing &= o.running);
        }
        "close" => {
            if may_close() {
                close();
            }
        }
        "discard-and-close" => close(),
        _ => with_open(|o| match what {
            "drawable" => (o.group, o.material) = (index, 0),
            "material" => o.material = index,
            "preset" => o.choose_preset(index),
            "bucket" => o.choose_bucket(index),
            "revert" => {
                o.changed.clear();
                o.error.clear();
                o.waiting.clear();
            }
            _ => log::warn!("unknown action {what} of the materials window"),
        }),
    }
    refresh();
}

/// Writes what was changed, in the background.
fn save(ui: &AppWindow) {
    if mods_ui::refuse_while_writing(ui) {
        with_open(|o| o.error = mods_ui::WAIT_FOR_TASK.to_owned());
        return;
    }
    let (game, keys) = with_app(|a| (a.game_dir.clone(), a.keys.clone()));
    let Some(game) = game else { return };
    let ready = with_open(|o| {
        if o.running || o.changed.is_empty() {
            return None;
        }
        match o.edits() {
            Ok(edits) => {
                o.running = true;
                o.error.clear();
                Some((o.vpath.clone(), o.presets.clone(), edits))
            }
            Err(e) => {
                o.error = format!("{e:#}");
                None
            }
        }
    });
    let Some((vpath, presets, edits)) = ready else { return };
    set_busy(ui, true, format!("Writing into the {} folder…", write_folder()));
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        // A panic must not leave the program busy for good.
        let run = std::panic::AssertUnwindSafe(|| {
            let path = materials::apply(&game, keys.clone(), &vpath, &presets, &edits)?;
            Ok((path, materials::read(&game, keys, &vpath)?))
        });
        let result = std::panic::catch_unwind(run)
            .unwrap_or_else(|_| Err(anyhow::anyhow!("saving stopped unexpectedly (see the log)")));
        let _ = weak.upgrade_in_event_loop(move |ui| {
            set_busy(&ui, false, String::new());
            finish(&ui, &vpath, result);
        });
    });
}

/// After saving: the list and preview again, and the materials as they are now.
fn finish(ui: &AppWindow, vpath: &str, result: anyhow::Result<(PathBuf, Materials)>) {
    let name = name_of(vpath);
    match result {
        Ok((path, found)) => {
            let current = with_app(|a| a.listing.as_ref().map(|l| l.vpath.clone())).unwrap_or_default();
            // Only where the file is shown; the user may have gone elsewhere.
            let here = browser::parent(vpath).is_some_and(|p| p.eq_ignore_ascii_case(&current));
            show_applied(ui, &current, here.then_some(name));
            let note = overlay_note().map(|n| format!(" — {n}")).unwrap_or_default();
            ui.set_status(format!("Changed the materials of {name}{note}").into());
            if with_open(|o| o.closing) {
                close();
                return refresh();
            }
            with_open(|o| {
                o.running = false;
                o.changed.clear();
                o.waiting.clear();
                o.found = Some(found);
                o.said = format!("Saved in {}. Undo (or History) brings the file back as it was.", path.display());
            });
        }
        Err(e) => {
            log::error!("Changing the materials of {vpath} failed: {e:#}");
            ui.set_status(failed(format!("{name} was not changed: {e:#}")).into());
            with_open(|o| {
                (o.running, o.closing) = (false, false);
                o.error = format!("Nothing was changed: {e:#}");
            });
        }
    }
    refresh();
}

#[cfg(test)]
mod tests;
