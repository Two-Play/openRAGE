//! The textures the model in the preview uses, beside its info: a small picture, the name and where each was
//! found (the search the renderer does, [`openrage_app::models::LoadedModel::find_texture`]). A click opens a
//! texture in the texture window; "Show in file browser" goes to its dictionary and selects it there.

use openrage_app::models::{TextureOrigin, UsedTexture};

use crate::*;

/// The longest side of a picture in the list.
const THUMB: u32 = 64;

/// Row kinds as `ModelTextureRow.kind` has them (model_textures.slint).
const EMBEDDED: i32 = 0;
const DICTIONARY: i32 = 1;
const ADDED: i32 = 2;
const SHARED: i32 = 3;
const MISSING: i32 = 4;

#[derive(Default)]
struct Shown {
    /// The model's virtual path, when it was picked in the file browser.
    model: Option<String>,
    used: Vec<UsedTexture>,
    /// Counts the models shown: pictures decoded late do not go to a newer model's list.
    generation: u64,
}

thread_local! {
    static SHOWN: RefCell<Shown> = RefCell::new(Shown::default());
}

/// Where the dictionary holding a texture is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Place {
    /// At this virtual path.
    Path(String),
    /// A file of this name, looked for beside the model (in `beside`) first, then through the search index.
    File { name: String, beside: String },
    /// Nowhere in the game (added in the viewer, shared with a scene, missing, or a name that is no file).
    Nowhere,
}

/// The kind and the source name of a row.
pub(crate) fn kind(origin: Option<&TextureOrigin>) -> (i32, &str) {
    match origin {
        Some(TextureOrigin::Embedded) => (EMBEDDED, ""),
        Some(TextureOrigin::Dictionary(name)) => (DICTIONARY, name),
        Some(TextureOrigin::Added(name)) => (ADDED, name),
        Some(TextureOrigin::Shared) => (SHARED, ""),
        None => (MISSING, ""),
    }
}

/// The file a dictionary name stands for: `adder.ytd`, `x.ypt` for `x.ypt textures`; none for names that are
/// no file (`palettes (baked)`, `body_d (shared)`).
pub(crate) fn file_of(dictionary: &str) -> Option<&str> {
    let name = dictionary.strip_suffix(" textures").unwrap_or(dictionary);
    let (stem, ext) = name.rsplit_once('.')?;
    let plain = !stem.is_empty() && !name.contains([' ', '/', '(']);
    (plain && (2..=4).contains(&ext.len()) && ext.chars().all(|c| c.is_ascii_alphanumeric())).then_some(name)
}

/// Where to find the dictionary of a texture of the model at `model`.
pub(crate) fn place(model: Option<&str>, origin: Option<&TextureOrigin>) -> Place {
    let Some(model) = model else { return Place::Nowhere };
    match origin {
        Some(TextureOrigin::Embedded) if openrage_app::textures::is_model(model) => {
            Place::Path(browser::join(model, browser::MODEL_TEXTURES))
        }
        Some(TextureOrigin::Dictionary(name)) => match file_of(name) {
            Some(file) => Place::File { name: file.to_owned(), beside: browser::parent(model).unwrap_or_default() },
            None => Place::Nowhere,
        },
        _ => Place::Nowhere,
    }
}

/// The dictionary `name` among the search index's `hits`: the one beside the model, else the first (the base
/// game's); beside the model when the index has none.
pub(crate) fn pick_location(name: &str, beside: &str, hits: &[String]) -> String {
    let same_name = |v: &&String| container_window::file_name(v).eq_ignore_ascii_case(name);
    let matching: Vec<&String> = hits.iter().filter(same_name).collect();
    let near = matching.iter().find(|v| browser::parent(v).is_some_and(|p| p.eq_ignore_ascii_case(beside)));
    near.or(matching.first()).map_or_else(|| browser::join(beside, name), |v| (*v).clone())
}

/// The virtual path of the dictionary at `place` (looks through the search index: not on the UI thread).
fn locate(place: Place) -> Option<String> {
    match place {
        Place::Path(path) => Some(path),
        Place::File { name, beside } => {
            let ext = name.rsplit_once('.').map(|(_, e)| format!(".{}", e.to_ascii_lowercase())).unwrap_or_default();
            Some(pick_location(&name, &beside, &model_ui::find_files(&name, &ext, 20)))
        }
        Place::Nowhere => None,
    }
}

/// The rows of the list; `thumbs` by texture (shorter while they are decoded).
pub(crate) fn rows(model: Option<&str>, used: &[UsedTexture], thumbs: &[Option<slint::Image>]) -> Vec<ModelTextureRow> {
    used.iter()
        .enumerate()
        .map(|(i, u)| {
            let (kind, source) = kind(u.origin.as_ref());
            let thumb = thumbs.get(i).cloned().flatten();
            ModelTextureRow {
                name: u.name.as_str().into(),
                kind,
                source: source.into(),
                has_thumb: thumb.is_some(),
                thumb: thumb.unwrap_or_default(),
                located: place(model, u.origin.as_ref()) != Place::Nowhere,
            }
        })
        .collect()
}

fn set_rows(ui: &AppWindow, s: &Shown, thumbs: &[Option<slint::Image>]) {
    ui.set_model_texture_rows(ModelRc::new(VecModel::from(rows(s.model.as_deref(), &s.used, thumbs))));
    ui.set_model_textures_missing(s.used.iter().filter(|u| u.missing()).count() as i32);
}

/// Lists the textures of the shown model (`model` is its virtual path, if it has one), then decodes their
/// pictures in the background.
pub(crate) fn show(ui: &AppWindow, preview: &Arc<ModelPreview>, model: Option<String>) {
    let generation = SHOWN.with(|s| {
        let mut s = s.borrow_mut();
        *s = Shown { model, used: preview.loaded.used_textures(), generation: s.generation + 1 };
        set_rows(ui, &s, &[]);
        s.generation
    });
    let preview = Arc::clone(preview);
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let thumbs = thumbnails(&preview);
        let _ = weak.upgrade_in_event_loop(move |ui| {
            let thumbs: Vec<Option<slint::Image>> =
                thumbs.iter().map(|t| t.as_ref().map(texture_window::image)).collect();
            SHOWN.with(|s| {
                let s = s.borrow();
                if s.generation == generation {
                    set_rows(&ui, &s, &thumbs);
                }
            });
        });
    });
}

/// Small pictures of the textures the model uses, in the order of its `used_textures`.
fn thumbnails(preview: &ModelPreview) -> Vec<Option<Rgba>> {
    let l = &preview.loaded;
    l.used_textures()
        .iter()
        .map(|u| {
            let d = &l.drawables.get(u.drawable)?.1;
            preview::texture_image(l.texture(d, &u.name)?).map(|p| texture_window::shrink(p, THUMB))
        })
        .collect()
}

/// Empties the list (nothing or no model is shown).
pub(crate) fn clear(ui: &AppWindow) {
    SHOWN.with(|s| {
        let mut s = s.borrow_mut();
        *s = Shown { generation: s.generation + 1, ..Shown::default() };
        set_rows(ui, &s, &[]);
    });
}

/// The texture of row `row` and where its dictionary is.
fn picked(row: i32) -> Option<(String, Place)> {
    SHOWN.with(|s| {
        let s = s.borrow();
        let u = s.used.get(usize::try_from(row).ok()?)?;
        Some((u.name.clone(), place(s.model.as_deref(), u.origin.as_ref())))
    })
}

/// Finds the dictionary of row `row` in the background, then does `then` with it and the texture's name.
fn with_dictionary(ui: &AppWindow, row: i32, then: impl FnOnce(&AppWindow, String, String) + Send + 'static) {
    let Some((name, place)) = picked(row) else { return };
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let found = locate(place);
        let _ = weak.upgrade_in_event_loop(move |ui| match found {
            Some(dictionary) => then(&ui, dictionary, name),
            None => show_error(&ui, format!("{name} is in no file of the game.")),
        });
    });
}

/// Opens the texture of row `row` in the texture window.
pub(crate) fn open(ui: &AppWindow, row: i32) {
    with_dictionary(ui, row, |ui, dictionary, name| texture_window::open_at(ui, &dictionary, Some(&name)));
}

/// Shows the dictionary of row `row` in the file browser, with the texture selected.
pub(crate) fn reveal(ui: &AppWindow, row: i32) {
    with_dictionary(ui, row, |ui, dictionary, name| {
        navigate_then(ui, &dictionary, true, move |ui| refresh_files(ui, Some(&name)));
    });
}

#[cfg(test)]
mod tests;
