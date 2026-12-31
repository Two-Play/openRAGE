//! A texture dictionary in a window of its own: its textures listed with their size and format, a search,
//! the picked texture large (fitted or at its own size, over a checkerboard for its alpha), all of them side by
//! side, export, and changing them ([`edit`]).

use std::rc::Rc;

use rage_formats::texture::Texture;
use rage_formats::ytd::TextureDictionary;

use crate::*;

pub(crate) mod edit;

type Shared = Rc<RefCell<State>>;

/// The longest side of a picture in the grid view.
const THUMB: u32 = 128;

thread_local! {
    static OPEN: RefCell<Vec<(u64, TextureWindow, Shared)>> = const { RefCell::new(Vec::new()) };
    static NEXT_ID: Cell<u64> = const { Cell::new(0) };
    /// Original size, alpha background and grid view as last chosen, for the next window.
    static VIEW: Cell<(bool, bool, bool)> = const { Cell::new((false, false, false)) };
}

#[derive(Default)]
struct State {
    id: u64,
    /// Its place in the game, or the path of a file on disk that is not in the file list.
    vpath: String,
    on_disk: bool,
    read_only: bool,
    dict: Option<Arc<TextureDictionary>>,
    /// The textures the search lets through, as indices into the dictionary.
    shown: Vec<usize>,
    /// The pictures of the grid view, by texture.
    thumbs: Vec<Option<slint::Image>>,
    /// Counts the picks: a picture decoded late does not replace that of a newer pick.
    generation: u64,
    /// The texture to pick once the dictionary is read (by name), else the first.
    select: Option<String>,
}

/// "64 × 64, BC1_UNORM, 7 mip maps".
pub(crate) fn summary(t: &Texture) -> String {
    let mips = if t.levels == 1 { "1 mip map".to_owned() } else { format!("{} mip maps", t.levels) };
    format!("{} × {}, {}, {mips}", t.width, t.height, t.format.name())
}

/// "Width: 64 · Height: 64 · Pixel format: … · Mip maps: 7 · Usage: … · Data: …".
pub(crate) fn details(t: &Texture) -> String {
    let mut parts = vec![
        format!("Width: {}", t.width),
        format!("Height: {}", t.height),
        format!("Pixel format: {}", t.format.name()),
        format!("Mip maps: {}", t.levels),
    ];
    parts.extend(preview::texture_info(t).into_iter().skip(3).map(|(k, v)| format!("{k}: {v}")));
    parts.join(" · ")
}

/// The textures whose name holds `query` (any case), as indices into the dictionary.
pub(crate) fn matching(dict: &TextureDictionary, query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    (0..dict.textures.len()).filter(|&i| dict.textures[i].name.to_lowercase().contains(&query)).collect()
}

/// A picture scaled down so its longest side is at most `max` (never up).
pub(crate) fn shrink((w, h, rgba): Rgba, max: u32) -> Rgba {
    let longest = w.max(h);
    if longest <= max || w == 0 || h == 0 {
        return (w, h, rgba);
    }
    let (sw, sh) = ((w * max / longest).max(1), (h * max / longest).max(1));
    let mut out = Vec::with_capacity((sw * sh * 4) as usize);
    for y in 0..sh {
        for x in 0..sw {
            let (sx, sy) = ((x * w / sw) as usize, (y * h / sh) as usize);
            let src = (sy * w as usize + sx) * 4;
            out.extend_from_slice(&rgba[src..src + 4]);
        }
    }
    (sw, sh, out)
}

/// A small checkerboard, repeated behind a texture to show its transparent parts.
fn checker() -> slint::Image {
    const SIDE: u32 = 16;
    let mut buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(SIDE, SIDE);
    for (i, px) in buffer.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = (i as u32 % SIDE, i as u32 / SIDE);
        let v = if (x < SIDE / 2) == (y < SIDE / 2) { 0xcc } else { 0x99 };
        *px = slint::Rgba8Pixel { r: v, g: v, b: v, a: 0xff };
    }
    slint::Image::from_rgba8(buffer)
}

pub(crate) fn image((w, h, rgba): &Rgba) -> slint::Image {
    slint::Image::from_rgba8(slint::SharedPixelBuffer::clone_from_slice(rgba, *w, *h))
}

/// Opens the texture dictionary at `vpath` in a window (or brings its window to the front).
pub(crate) fn open(ui: &AppWindow, vpath: &str) {
    open_at(ui, vpath, None);
}

/// [`open`], with the texture named `select` picked (when the dictionary has it).
pub(crate) fn open_at(ui: &AppWindow, vpath: &str, select: Option<&str>) {
    open_from(ui, vpath, select, false);
}

/// Opens a dictionary (or model) on disk, wherever it is.
pub(crate) fn open_file(ui: &AppWindow, path: &Path) {
    open_from(ui, &path.to_string_lossy(), None, true);
}

fn open_from(ui: &AppWindow, vpath: &str, select: Option<&str>, on_disk: bool) {
    let open = OPEN.with(|o| {
        o.borrow().iter().find(|(.., s)| s.borrow().vpath == vpath).map(|(_, w, s)| (w.clone_strong(), Rc::clone(s)))
    });
    if let Some((win, state)) = open {
        let _ = win.show();
        if let Some(row) = select.and_then(|name| row_named(&state.borrow(), name)) {
            pick(&win, &state, row);
        }
        return;
    }
    let Ok(win) = TextureWindow::new() else { return };
    win.set_theme_mode(ui.get_theme_mode());
    accent::apply(&win);
    win.set_heading(container_window::file_name(vpath).into());
    win.set_checker(checker());
    let (original, alpha, grid) = VIEW.with(Cell::get);
    win.set_original_size(original);
    win.set_alpha_background(alpha);
    win.set_grid(grid);
    let id = NEXT_ID.with(|n| {
        n.set(n.get() + 1);
        n.get()
    });
    let select = select.map(str::to_owned);
    let state = Rc::new(RefCell::new(State { id, vpath: vpath.to_owned(), on_disk, select, ..State::default() }));
    wire(ui, &win, &state);
    OPEN.with(|o| o.borrow_mut().push((id, win.clone_strong(), Rc::clone(&state))));
    if let Err(e) = win.show() {
        show_error(ui, format!("Cannot open the texture window: {e}"));
        forget(id);
        return;
    }
    read(ui, &win, id, vpath, on_disk);
}

/// Reads the dictionary at `vpath` into the window `id`, in the background.
fn read(ui: &AppWindow, win: &TextureWindow, id: u64, vpath: &str, on_disk: bool) {
    win.set_loading(true);
    let list = container_window::list(vpath);
    let path = PathBuf::from(vpath);
    let loading = loading::file(ui, vpath);
    let weak = win.as_weak();
    std::thread::spawn(move || {
        let dict = if on_disk {
            let dict = openrage_app::textures::loose_dictionary(&path);
            dict.map(|d| (Arc::new(d), false)).map_err(|e| format!("{e:#}"))
        } else {
            list().and_then(|listing| match listing.location {
                Location::Textures { dict, read_only } => Ok((dict, read_only)),
                _ => Err("This file is not a texture dictionary.".to_owned()),
            })
        };
        let thumbs_of = dict.as_ref().ok().map(|(d, _)| Arc::clone(d));
        let _ = weak.upgrade_in_event_loop(move |win| {
            loaded(&win, id, dict);
            drop(loading);
        });
        // The pictures of the grid view come after the list.
        let Some(dict) = thumbs_of else { return };
        let thumbs: Vec<Option<Rgba>> =
            dict.textures.iter().map(|t| preview::texture_image(t).map(|p| shrink(p, THUMB))).collect();
        let _ = weak.upgrade_in_event_loop(move |win| {
            // Not those of a dictionary that was changed meanwhile.
            if let Some(state) = state_of(id)
                && state.borrow().dict.as_ref().is_some_and(|d| Arc::ptr_eq(d, &dict))
            {
                state.borrow_mut().thumbs = thumbs.iter().map(|t| t.as_ref().map(image)).collect();
                show_rows(&win, &state);
            }
        });
    });
}

/// The state of the window `id`, while it is open.
fn state_of(id: u64) -> Option<Shared> {
    OPEN.with(|o| o.borrow().iter().find(|(i, ..)| *i == id).map(|(.., s)| Rc::clone(s)))
}

/// The dictionary is read (or could not be).
fn loaded(win: &TextureWindow, id: u64, dict: Result<(Arc<TextureDictionary>, bool), String>) {
    let Some(state) = state_of(id) else { return };
    win.set_loading(false);
    match dict {
        Ok((dict, read_only)) => {
            win.set_error(SharedString::new());
            win.set_can_change(!read_only);
            win.set_total(dict.textures.len() as i32);
            {
                let mut s = state.borrow_mut();
                s.shown = matching(&dict, &win.get_query());
                s.thumbs.clear();
                s.read_only = read_only;
                s.dict = Some(dict);
            }
            show_rows(win, &state);
            let row = state.borrow().select.as_deref().and_then(|name| row_named(&state.borrow(), name));
            let none = state.borrow().shown.is_empty();
            pick(win, &state, if none { -1 } else { row.unwrap_or(0) });
        }
        Err(e) => {
            win.set_can_change(false);
            win.set_error(told(e).into());
        }
    }
}

/// Where "Show in the file list" goes: the dictionary, with the picked texture selected (`…/x.ytd/name`).
fn list_path(s: &State, row: i32) -> String {
    let index = usize::try_from(row).ok().and_then(|r| s.shown.get(r).copied());
    let picked = s.dict.as_ref().zip(index).and_then(|(d, i)| d.textures.get(i));
    picked.map_or_else(|| s.vpath.clone(), |t| browser::join(&s.vpath, &t.name))
}

/// The list's row of the texture named `name` (any case), if the search lets it through.
fn row_named(s: &State, name: &str) -> Option<i32> {
    let dict = s.dict.as_ref()?;
    let row = s.shown.iter().position(|&i| dict.textures.get(i).is_some_and(|t| t.name.eq_ignore_ascii_case(name)))?;
    i32::try_from(row).ok()
}

/// Shows the textures the search lets through.
fn show_rows(win: &TextureWindow, state: &Shared) {
    let s = state.borrow();
    let Some(dict) = &s.dict else { return };
    let rows: Vec<TextureRow> = s
        .shown
        .iter()
        .map(|&i| {
            let t = &dict.textures[i];
            let thumb = s.thumbs.get(i).cloned().flatten();
            TextureRow {
                index: i as i32,
                name: t.name.as_str().into(),
                info: summary(t).into(),
                has_thumb: thumb.is_some(),
                thumb: thumb.unwrap_or_default(),
            }
        })
        .collect();
    win.set_rows(ModelRc::new(VecModel::from(rows)));
}

/// Shows the texture of the list's row `row` large (none for -1).
fn pick(win: &TextureWindow, state: &Shared, row: i32) {
    let (texture, generation, id) = {
        let mut s = state.borrow_mut();
        s.generation += 1;
        let index = usize::try_from(row).ok().and_then(|r| s.shown.get(r).copied());
        let texture = index.and_then(|i| s.dict.as_ref().map(|d| (Arc::clone(d), i)));
        (texture, s.generation, s.id)
    };
    win.set_picture_note(SharedString::new());
    let Some((dict, i)) = texture else {
        win.set_has_picture(false);
        win.set_picked(-1);
        win.set_name(SharedString::new());
        win.set_details(SharedString::new());
        return;
    };
    let t = &dict.textures[i];
    win.set_picked(row);
    win.set_name(t.name.as_str().into());
    win.set_details(details(t).into());
    // The small picture of the grid view stands in while the texture is decoded.
    let thumb = state.borrow().thumbs.get(i).cloned().flatten();
    win.set_has_picture(thumb.is_some());
    if let Some(thumb) = thumb {
        win.set_picture_width(t.width as i32);
        win.set_picture_height(t.height as i32);
        win.set_picture(thumb);
    }
    let weak = win.as_weak();
    std::thread::spawn(move || {
        let t = &dict.textures[i];
        let picture = preview::texture_image(t);
        let note = format!("OpenRAGE cannot show textures in {} yet.", t.format.name());
        let _ = weak.upgrade_in_event_loop(move |win| {
            let Some(state) = state_of(id) else { return };
            if state.borrow().generation != generation {
                return;
            }
            match picture {
                Some(p) => {
                    win.set_picture_width(p.0 as i32);
                    win.set_picture_height(p.1 as i32);
                    win.set_picture(image(&p));
                    win.set_has_picture(true);
                }
                None => win.set_picture_note(crate::told(note).into()),
            }
        });
    });
}

/// Narrows the list to the textures whose name holds `query`; the picked texture stays picked if it is still listed.
fn search(win: &TextureWindow, state: &Shared, query: &str) {
    let (row, changed) = {
        let mut s = state.borrow_mut();
        let Some(dict) = s.dict.clone() else { return };
        let before = usize::try_from(win.get_picked()).ok().and_then(|r| s.shown.get(r).copied());
        s.shown = matching(&dict, query);
        let row = before.and_then(|b| s.shown.iter().position(|&i| i == b));
        (row.map_or(0, |r| r as i32), row.is_none())
    };
    show_rows(win, state);
    if changed {
        let row = if state.borrow().shown.is_empty() { -1 } else { row };
        pick(win, state, row);
    } else {
        win.set_picked(row);
    }
}

/// Exports all textures, or the picked one, into a folder the user chooses.
fn export(main: &slint::Weak<AppWindow>, win: &TextureWindow, state: &Shared, all: bool) {
    let (dict, vpath, picked) = {
        let s = state.borrow();
        let Some(dict) = s.dict.clone() else { return };
        let picked = usize::try_from(win.get_picked()).ok().and_then(|r| s.shown.get(r).copied());
        (dict, s.vpath.clone(), picked)
    };
    if !all && picked.is_none() {
        return;
    }
    let png = win.get_export_format() == 1;
    let title = export_title(if png { Format::Png } else { Format::Dds });
    let (main, weak) = (main.clone(), win.as_weak());
    std::thread::spawn(move || {
        let Some(out) = rfd::FileDialog::new().set_title(title).pick_folder() else { return };
        let picked = if all { None } else { picked };
        let _ = main.upgrade_in_event_loop(move |ui| {
            export_into(&ui, weak, dict, picked, container_window::stem(&vpath), out, png);
        });
    });
}

/// Writes all textures, or the picked one, into `out` in the background, unless a writer runs.
fn export_into(
    ui: &AppWindow,
    win: slint::Weak<TextureWindow>,
    dict: Arc<TextureDictionary>,
    picked: Option<usize>,
    stem: String,
    out: PathBuf,
    png: bool,
) -> Option<std::thread::JoinHandle<()>> {
    mods_ui::start_export(
        ui,
        mods_ui::also_in(win.clone(), TextureWindow::get_status, TextureWindow::set_status),
        move || {
            let one = picked.map(|i| [i]);
            let msg = write_textures(&dict, one.as_ref().map(|i| i.as_slice()), &out, &stem, png);
            let shown = msg.clone();
            let _ = win.upgrade_in_event_loop(move |win| win.set_status(told(shown).into()));
            msg
        },
    )
}

fn wire(ui: &AppWindow, win: &TextureWindow, state: &Shared) {
    let (weak, shared) = (win.as_weak(), Rc::downgrade(state));
    win.on_pick(move |row| {
        if let (Some(win), Some(state)) = (weak.upgrade(), shared.upgrade()) {
            pick(&win, &state, row);
        }
    });
    let (weak, shared) = (win.as_weak(), Rc::downgrade(state));
    win.on_query_edited(move |query| {
        if let (Some(win), Some(state)) = (weak.upgrade(), shared.upgrade()) {
            search(&win, &state, &query);
        }
    });
    for all in [true, false] {
        let (main, weak, shared) = (ui.as_weak(), win.as_weak(), Rc::downgrade(state));
        let run = move || {
            if let (Some(win), Some(state)) = (weak.upgrade(), shared.upgrade()) {
                export(&main, &win, &state, all);
            }
        };
        if all {
            win.on_export_all(run);
        } else {
            win.on_export_selected(run);
        }
    }
    let (main, weak, shared) = (ui.as_weak(), win.as_weak(), Rc::downgrade(state));
    win.on_show_in_list(move || {
        let (Some(state), Some(win)) = (shared.upgrade(), weak.upgrade()) else { return };
        let vpath = list_path(&state.borrow(), win.get_picked());
        with_ui(&main, |ui| {
            bring_to_front(ui);
            navigate(ui, &vpath, true);
        });
    });
    edit::wire(ui, win, state);
    let id = state.borrow().id;
    win.on_close_window(move || forget(id));
    win.window().on_close_requested(move || {
        forget(id);
        slint::CloseRequestResponse::HideWindow
    });
}

/// Closes a window; how it showed the textures is kept for the next one.
fn forget(id: u64) {
    let gone = OPEN.with(|o| {
        let mut open = o.borrow_mut();
        open.iter().position(|(i, ..)| *i == id).map(|i| open.remove(i))
    });
    if let Some((_, win, state)) = gone {
        VIEW.with(|v| v.set((win.get_original_size(), win.get_alpha_background(), win.get_grid())));
        let _ = win.hide();
        // The callbacks of the window may be running.
        slint::Timer::single_shot(Duration::ZERO, move || drop((win, state)));
    }
}

pub(crate) fn set_theme(mode: i32) {
    OPEN.with(|o| o.borrow().iter().for_each(|(_, w, _)| w.set_theme_mode(mode)));
}

pub(crate) fn set_accent() {
    OPEN.with(|o| o.borrow().iter().for_each(|(_, w, _)| accent::apply(w)));
}

/// The newest window (for debug snapshots).
#[cfg(debug_assertions)]
pub(crate) fn newest() -> Option<TextureWindow> {
    OPEN.with(|o| o.borrow().last().map(|(_, w, _)| w.clone_strong()))
}

#[cfg(test)]
mod tests;
