//! The editor of particle files (GTA IV's `.wpfl`, `.ypt` of GTA V and Red Dead Redemption 2, GTA VI's `.#pt`): effects,
//! their parts and the curves of each part as fields, with the effect played beside them. Saving writes the file into
//! the mods folder.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openrage_app::particles::file::{Curve, Part, ParticleFile, Side};
use rage_formats::particles::Key;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{AppWindow, ParticleItem, ParticleRow, ParticleWindow};

mod preview;
use preview::Preview;

struct State {
    vpath: String,
    name: String,
    file: ParticleFile,
    effect: usize,
    part: usize,
    side: Side,
    /// What the value rows stand for: (curve, point) of `shown`, `None` for a heading.
    rows: Vec<Option<(usize, usize)>>,
    shown: Vec<Curve>,
    preview: Preview,
}

thread_local! {
    static OPEN: RefCell<Vec<(u64, ParticleWindow)>> = const { RefCell::new(Vec::new()) };
    static NEXT: Cell<u64> = const { Cell::new(0) };
}

/// Opens the editor for a particle file (the whole resource file), or tells why it cannot.
pub(crate) fn open(ui: &AppWindow, vpath: String, data: Vec<u8>) -> Result<(), String> {
    let existing = OPEN.with(|o| {
        o.borrow().iter().find(|(_, w)| w.get_path().eq_ignore_ascii_case(&vpath)).map(|(_, w)| w.clone_strong())
    });
    if let Some(win) = existing {
        let _ = win.show();
        return Ok(());
    }
    let mut file = ParticleFile::open(data).map_err(|e| format!("{e:#}"))?;
    // Only for the picture: without it those textures are soft spots.
    if let Some(core) = file.borrows_from(&vpath) {
        let borrowed = crate::docs::read_file(ui, &core).and_then(|data| file.borrow_textures(&data));
        borrowed.unwrap_or_else(|e| log::info!("No textures from {core}: {e:#}"));
    }
    let name = vpath.rsplit('/').next().unwrap_or(&vpath).to_owned();
    let win = ParticleWindow::new().map_err(|e| e.to_string())?;
    win.set_overlay_folder(crate::overlay_name().into());
    win.set_write_in_game(crate::writes_in_game());
    win.set_theme_mode(ui.get_theme_mode());
    crate::accent::apply(&win);
    win.set_heading(name.clone().into());
    win.set_path(vpath.clone().into());
    win.set_editable(ui.get_edit_mode());
    win.set_can_copy(file.copies());
    let preview = Preview::new(file.preview(0));
    let st = Rc::new(RefCell::new(State {
        vpath,
        name,
        file,
        effect: 0,
        part: 0,
        side: Side::Particle,
        rows: Vec::new(),
        shown: Vec::new(),
        preview,
    }));
    fill_all(&win, &mut st.borrow_mut());
    win.set_status(
        crate::told(
            "Pick an effect, then one of its parts, then change the numbers. Nothing is written until you save.",
        )
        .into(),
    );
    wire(&win, ui, &st);
    // The picture of the effect moves: a step every 33 ms.
    let timer = Rc::new(slint::Timer::default());
    {
        let (w, s) = (win.as_weak(), Rc::clone(&st));
        timer.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(33), move || {
            let Some(win) = w.upgrade() else { return };
            s.borrow_mut().preview.draw(&win);
        });
    }
    let id = NEXT.with(|n| {
        n.set(n.get() + 1);
        n.get()
    });
    OPEN.with(|o| o.borrow_mut().push((id, win.clone_strong())));
    wire_close(&win, id, timer);
    win.show().map_err(|e| e.to_string())
}

/// Closing asks first when there are changes that were not saved.
fn wire_close(win: &ParticleWindow, id: u64, timer: Rc<slint::Timer>) {
    let forget = move || {
        timer.stop();
        OPEN.with(|o| o.borrow_mut().retain(|(i, _)| *i != id));
    };
    let forget = Rc::new(forget);
    let discard = Rc::clone(&forget);
    let w = win.as_weak();
    win.on_discard_and_close(move || {
        if let Some(win) = w.upgrade() {
            let _ = win.hide();
        }
        discard();
    });
    let w = win.as_weak();
    win.window().on_close_requested(move || {
        if let Some(win) = w.upgrade()
            && win.get_modified()
        {
            win.set_confirm_close(true);
            return slint::CloseRequestResponse::KeepWindowShown;
        }
        forget();
        slint::CloseRequestResponse::HideWindow
    });
}

/// The window opened last.
#[cfg(debug_assertions)]
pub(crate) fn newest() -> Option<ParticleWindow> {
    OPEN.with(|o| o.borrow().last().map(|(_, w)| w.clone_strong()))
}

/// The edit mode of the main window changed.
pub(crate) fn set_editable(editable: bool) {
    OPEN.with(|o| o.borrow().iter().for_each(|(_, w)| w.set_editable(editable)));
}

fn wire(win: &ParticleWindow, ui: &AppWindow, st: &Rc<RefCell<State>>) {
    wire_picks(win, st);
    wire_edits(win, st);
    wire_save(win, ui, st);
    wire_window(win, ui);
}

fn wire_picks(win: &ParticleWindow, st: &Rc<RefCell<State>>) {
    let (w, s) = (win.as_weak(), Rc::clone(st));
    win.on_pick_effect(move |i| {
        let Some(win) = w.upgrade() else { return };
        let mut st = s.borrow_mut();
        st.effect = i.max(0) as usize;
        st.part = 0;
        win.set_effect(st.effect as i32);
        play(&mut st);
        fill_parts(&win, &st);
        fill_rows(&win, &mut st);
    });
    let (w, s) = (win.as_weak(), Rc::clone(st));
    win.on_pick_part(move |i| {
        let Some(win) = w.upgrade() else { return };
        let mut st = s.borrow_mut();
        st.part = i.max(0) as usize;
        win.set_part(i);
        fill_rows(&win, &mut st);
    });
    let (w, s) = (win.as_weak(), Rc::clone(st));
    win.on_pick_kind(move |k| {
        let Some(win) = w.upgrade() else { return };
        let mut st = s.borrow_mut();
        st.side = if k == 1 { Side::Emitter } else { Side::Particle };
        win.set_kind(k);
        fill_rows(&win, &mut st);
    });
}

fn wire_edits(win: &ParticleWindow, st: &Rc<RefCell<State>>) {
    let (w, s) = (win.as_weak(), Rc::clone(st));
    win.on_edit_cell(move |row, col, text| {
        let Some(win) = w.upgrade() else { return false };
        let mut st = s.borrow_mut();
        // The preview shows the value at once, so it goes into the file's data here.
        let edited = edit_cell(&mut st, row as usize, col as usize, text.as_str());
        match &edited {
            Ok(changed) => {
                if *changed {
                    win.set_modified(true);
                    play(&mut st);
                }
            }
            Err(e) => win.set_status(crate::told(e).into()),
        }
        fill_rows(&win, &mut st);
        edited.is_ok()
    });
    let (w, s) = (win.as_weak(), Rc::clone(st));
    win.on_duplicate(move |new| {
        let Some(win) = w.upgrade() else { return };
        let mut st = s.borrow_mut();
        match duplicate(&mut st, new.trim()) {
            Ok(msg) => {
                win.set_modified(true);
                win.set_copy_name(SharedString::new());
                play(&mut st);
                fill_all(&win, &mut st);
                win.set_status(crate::told(msg).into());
            }
            Err(e) => win.set_status(crate::told(format!("Cannot make the copy: {e}")).into()),
        }
    });
    let s = Rc::clone(st);
    win.on_restart(move || s.borrow_mut().preview.restart());
    let s = Rc::clone(st);
    win.on_orbit(move |dx, dy| s.borrow_mut().preview.orbit(dx, dy));
    let s = Rc::clone(st);
    win.on_zoom(move |delta| s.borrow_mut().preview.zoom(delta));
}

fn wire_save(win: &ParticleWindow, ui: &AppWindow, st: &Rc<RefCell<State>>) {
    let (w, s, main) = (win.as_weak(), Rc::clone(st), ui.as_weak());
    win.on_save(move || {
        let (Some(win), Some(ui)) = (w.upgrade(), main.upgrade()) else { return };
        let bytes = match s.borrow().file.bytes() {
            Ok(b) => b,
            Err(e) => return win.set_status(crate::told(format!("Cannot save: {e:#}")).into()),
        };
        win.set_saving(true);
        win.set_status(crate::told(format!("Saving into the {} folder…", crate::write_folder())).into());
        let (vpath, name) = {
            let st = s.borrow();
            (st.vpath.clone(), st.name.clone())
        };
        let w2 = w.clone();
        crate::save_file(&ui, vpath, bytes, format!("Edited {name}"), move |result| {
            let Some(win) = w2.upgrade() else { return };
            win.set_saving(false);
            match result {
                Ok(msg) => {
                    win.set_modified(false);
                    win.set_status(crate::told(msg).into());
                }
                Err(e) => win.set_status(crate::told(format!("Saving failed: {e}")).into()),
            }
        });
    });
}

fn wire_window(win: &ParticleWindow, ui: &AppWindow) {
    let main = ui.as_weak();
    win.on_set_edit_mode(move |on| {
        if let Some(ui) = main.upgrade() {
            ui.set_edit_mode(on);
        }
    });
    let w = win.as_weak();
    win.on_copy_path(move || {
        if let Some(win) = w.upgrade() {
            let _ = crate::copy_to_clipboard(&win.get_path());
        }
    });
}

fn fill_all(win: &ParticleWindow, st: &mut State) {
    let item = |(name, parts): (&str, usize)| ParticleItem {
        title: name.into(),
        detail: crate::told(if parts == 1 { "1 part".to_owned() } else { format!("{parts} parts") }).into(),
    };
    let items: Vec<ParticleItem> = st.file.effects().into_iter().map(item).collect();
    win.set_effects(ModelRc::new(VecModel::from(items)));
    win.set_effect(st.effect as i32);
    fill_parts(win, st);
    win.set_kind(i32::from(st.side == Side::Emitter));
    fill_rows(win, st);
}

/// Plays the chosen effect from its start, seen as before.
fn play(st: &mut State) {
    let effect = st.file.preview(st.effect);
    st.preview.show(effect);
}

fn fill_parts(win: &ParticleWindow, st: &State) {
    let item = |(i, part): (usize, Part)| {
        let name = |rule: Option<String>| rule.unwrap_or_else(|| "?".into());
        ParticleItem {
            title: format!("{}. {}", i + 1, name(part.particle)).into(),
            detail: crate::told(format!("spawned by {}", name(part.emitter))).into(),
        }
    };
    let items: Vec<ParticleItem> = st.file.parts(st.effect).into_iter().enumerate().map(item).collect();
    win.set_parts(ModelRc::new(VecModel::from(items)));
    win.set_part(st.part as i32);
}

fn fill_rows(win: &ParticleWindow, st: &mut State) {
    let mut table = Table::default();
    let mut curves = st.file.curves(st.effect, st.part, st.side);
    // Colour first, then size and glow, then the rest: what people come to change.
    curves.sort_by_key(|c| match c.name.to_ascii_lowercase() {
        n if n.contains("rgba") || n.starts_with("colour") => 0,
        n if n.contains("size") || n.contains("emissive") => 1,
        _ => 2,
    });
    curves.into_iter().for_each(|c| table.push(c));
    let note = match (st.file.rule(st.effect, st.part, st.side), st.side) {
        (None, _) => String::new(),
        (Some(rule), Side::Emitter) => {
            format!("{rule}: how many particles are made, how long they live, how fast they go.")
        }
        (Some(rule), Side::Particle) => format!("{rule}: colour, size, movement and look of each particle."),
    };
    win.set_kind_help(crate::told(note).into());
    win.set_rows(ModelRc::new(VecModel::from(table.rows)));
    st.rows = table.refs;
    st.shown = table.shown;
}

/// The value rows as they are built.
#[derive(Default)]
struct Table {
    rows: Vec<ParticleRow>,
    /// What each row stands for, see [`State::rows`].
    refs: Vec<Option<(usize, usize)>>,
    shown: Vec<Curve>,
}

impl Table {
    /// A heading for the list, then one row per key.
    fn push(&mut self, list: Curve) {
        let (title, hint, colour) = describe(&list.name);
        let (title, hint, time) = (crate::told(title), crate::told(hint), crate::told("time"));
        self.rows.push(ParticleRow {
            heading: true,
            title: if list.index > 0 { format!("{title} ({})", list.index + 1).into() } else { title.into() },
            hint: format!("{hint}   [{time} · {}]", if colour { "R G B A" } else { "x y z w" }).into(),
            ..Default::default()
        });
        self.refs.push(None);
        for (ki, key) in list.keys.iter().enumerate() {
            self.rows.push(key_row(key, colour));
            self.refs.push(Some((self.shown.len(), ki)));
        }
        self.shown.push(list);
    }
}

fn key_row(key: &Key, colour: bool) -> ParticleRow {
    let [a, b, c, d] = key.value.map(fmt);
    let [r, g, blue, alpha] = key.value.map(|v| v.clamp(0.0, 1.0));
    ParticleRow {
        time: fmt(key.time).into(),
        a: a.into(),
        b: b.into(),
        c: c.into(),
        d: d.into(),
        has_colour: colour,
        colour: slint::Color::from_argb_f32(alpha, r, g, blue),
        ..Default::default()
    }
}

fn fmt(v: f32) -> String {
    let s = format!("{v:.4}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn describe(name: &str) -> (String, String, bool) {
    let (class, prop) = name.split_once(':').unwrap_or(("", name));
    let colour = prop.contains("rgba") || prop.starts_with("colour");
    if let Some((_, title, hint)) = KNOWN.iter().find(|(names, ..)| names.contains(&prop)) {
        return ((*title).to_owned(), (*hint).to_owned(), colour);
    }
    if prop.len() == 8 && prop.bytes().all(|b| b.is_ascii_hexdigit()) {
        return (format!("Unnamed value ({prop})"), name.to_owned(), colour);
    }
    let class = class.trim_start_matches("ptxu_").trim_start_matches("ptx");
    let title = if class.is_empty() { words(prop) } else { format!("{class} — {}", words(prop)) };
    (title, name.to_owned(), colour)
}

/// Properties with a name people understand: what the games call them, title, hint.
const KNOWN: &[(&[&str], &str, &str)] = &[
    (&["m_rgbaMinKFP", "colour_min"], "Colour (lower end)", "each particle picks a colour between the two ends"),
    (&["m_rgbaMaxKFP", "colour_max"], "Colour (upper end)", "each particle picks a colour between the two ends"),
    (&["m_emissiveIntensityKFP"], "Glow", "how much light the particle gives off"),
    (&["alpha"], "Opacity", "how solid the particle is (min, max)"),
    (&["m_spawnRateOverTimeKFP", "spawn_rate"], "Particles per second", "how many are made each second (min, max)"),
    (&["m_spawnRateOverDistKFP", "spawn_per_metre"], "Particles per metre", "how many are made while it moves"),
    (&["m_particleLifeKFP", "life"], "Life", "seconds a particle lives (min, max)"),
    (&["m_speedScalarKFP", "speed"], "Speed", "how fast particles leave (min, max)"),
    (&["m_sizeScalarKFP", "size_scale"], "Size scale", "makes the particles larger or smaller, in percent"),
    (&["m_whdMinKFP"], "Size (lower end)", "width, height and depth in metres"),
    (&["m_whdMaxKFP"], "Size (upper end)", "width, height and depth in metres"),
    (&["size"], "Size", "smallest width and height, largest width and height, in metres"),
];

/// `m_xyzMinKFP` as "xyz min", `start_position` as "start position".
fn words(property: &str) -> String {
    let mut out = String::new();
    for c in property.trim_start_matches("m_").trim_end_matches("KFP").chars() {
        if c.is_uppercase() && !out.is_empty() {
            out.push(' ');
        }
        out.extend(c.to_lowercase());
    }
    out.replace('_', " ")
}

/// Takes the text of a cell into the file; whether that changed something.
fn edit_cell(st: &mut State, row: usize, col: usize, text: &str) -> Result<bool, String> {
    let Some(Some((curve, point))) = st.rows.get(row).copied() else { return Ok(false) };
    let value = number(text)?;
    let mut curve = st.shown.get(curve).ok_or("the list changed")?.clone();
    let key = curve.keys.get_mut(point).ok_or("the list changed")?;
    match col {
        0 => key.time = value.clamp(0.0, 1.0),
        1..=4 => key.value[col - 1] = value,
        _ => return Ok(false),
    }
    let set = st.file.set(st.effect, st.part, st.side, &curve);
    set.map(|()| true).map_err(|e| format!("Cannot apply the value: {e:#}"))
}

fn number(text: &str) -> Result<f32, String> {
    let value: f32 = text.trim().replace(',', ".").parse().map_err(|_| format!("'{}' is not a number", text.trim()))?;
    if value.is_finite() { Ok(value) } else { Err("the value must be a finite number".into()) }
}

fn duplicate(st: &mut State, new: &str) -> Result<String, String> {
    let old = st.file.effects().get(st.effect).ok_or("no effect selected")?.0.to_owned();
    st.effect = st.file.copy(st.effect, new).map_err(|e| format!("{e:#}"))?;
    st.part = 0;
    Ok(format!("Made the copy '{new}' of '{old}'; edit its parts, then save. Start it in game by that name."))
}

#[cfg(test)]
mod tests;
