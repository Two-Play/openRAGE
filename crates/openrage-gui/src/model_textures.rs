//! The textures a model uses, as the viewer's Textures tab lists them: a small picture, the name and where each
//! was found (the search the renderer does, [`openrage_app::models::LoadedModel::find_texture`]). A texture can be
//! opened in the texture window, or its dictionary shown in the file browser with it selected.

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

/// What to do with a texture of the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    /// Open it in the texture window.
    Open,
    /// Show its dictionary in the file browser, with it selected.
    Reveal,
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
    let Some(model) = model.filter(|m| !m.is_empty()) else { return Place::Nowhere };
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

/// The virtual path of the dictionary at `place`, looking through the search index of `game_dir` (slow: for a
/// worker thread, which has no app state).
pub(crate) fn locate(game_dir: Option<&Path>, place: Place) -> Option<String> {
    match place {
        Place::Path(path) => Some(path),
        Place::File { name, beside } => {
            let ext = name.rsplit_once('.').map(|(_, e)| format!(".{}", e.to_ascii_lowercase())).unwrap_or_default();
            let hits = game_dir.map(|g| model_ui::find_files_in(g, &name, &ext, 20)).unwrap_or_default();
            Some(pick_location(&name, &beside, &hits))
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

/// Whether two lists show the same textures from the same places (pictures aside).
pub(crate) fn same_rows(a: &[ModelTextureRow], b: &[ModelTextureRow]) -> bool {
    let key = |r: &ModelTextureRow| (r.name.clone(), r.kind, r.source.clone(), r.located);
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| key(x) == key(y))
}

/// Small pictures of the textures the model uses, in the order of its `used_textures` (slow: decodes them).
pub(crate) fn thumbnails(preview: &ModelPreview) -> Vec<Option<Rgba>> {
    let l = &preview.loaded;
    l.used_textures()
        .iter()
        .map(|u| {
            let d = &l.drawables.get(u.drawable)?.1;
            preview::texture_image(l.texture(d, &u.name)?).map(|p| texture_window::shrink(p, THUMB))
        })
        .collect()
}

/// Opens `used` (a texture of the model at `model`) in the texture window, or shows it in the file browser of
/// `ui`. Finding its dictionary may search the index: that happens in the background, with the game folder read
/// here (worker threads have no app state).
pub(crate) fn go(ui: &AppWindow, model: Option<&str>, used: &UsedTexture, action: Action) {
    let name = used.name.clone();
    let place = place(model, used.origin.as_ref());
    let game_dir = with_app(|a| a.game_dir.clone());
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let found = locate(game_dir.as_deref(), place);
        let _ = weak.upgrade_in_event_loop(move |ui| match found {
            Some(dictionary) => act(&ui, &dictionary, name, action),
            None => show_error(&ui, format!("{name} is in no file of the game.")),
        });
    });
}

fn act(ui: &AppWindow, dictionary: &str, name: String, action: Action) {
    match action {
        Action::Open => texture_window::open_at(ui, dictionary, Some(&name)),
        Action::Reveal => {
            let _ = ui.show();
            navigate_then(ui, dictionary, true, move |ui| refresh_files(ui, Some(&name)));
        }
    }
}

#[cfg(test)]
mod tests;
