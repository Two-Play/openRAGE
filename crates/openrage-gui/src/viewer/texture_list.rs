//! The viewer's Textures tab: the textures the model uses, where each was found, and which are missing. A click
//! opens one in the texture window; its folder button shows it in the main window's file browser.

use std::rc::Rc;
use std::sync::Arc;

use slint::{ComponentHandle, Model, ModelRc, VecModel};

use super::SharedState;
use crate::model_textures::{self, Action};
use crate::{AppWindow, ModelPreview, ModelTextureRow, ViewerWindow};

/// Lists the textures of `model` (the model the window now shows), then decodes their pictures in the
/// background.
pub(super) fn show(win: &ViewerWindow, model: &Arc<ModelPreview>) {
    let path = win.get_path().to_string();
    let used = model.loaded.used_textures();
    let rows = model_textures::rows(Some(&path), &used, &[]);
    win.set_textures_missing(used.iter().filter(|u| u.missing()).count() as i32);
    win.set_texture_rows(ModelRc::new(VecModel::from(rows)));
    let (weak, model) = (win.as_weak(), Arc::clone(model));
    std::thread::spawn(move || {
        let thumbs = model_textures::thumbnails(&model);
        let _ = weak.upgrade_in_event_loop(move |win| {
            let thumbs: Vec<Option<slint::Image>> =
                thumbs.iter().map(|t| t.as_ref().map(crate::texture_window::image)).collect();
            let rows = model_textures::rows(Some(&path), &used, &thumbs);
            // Another model may have taken this one's place meanwhile.
            let shown: Vec<ModelTextureRow> = win.get_texture_rows().iter().collect();
            if model_textures::same_rows(&shown, &rows) {
                win.set_texture_rows(ModelRc::new(VecModel::from(rows)));
            }
        });
    });
}

/// Opening a texture and showing it in the file browser.
pub(super) fn wire(ui: &AppWindow, win: &ViewerWindow, state: &SharedState) {
    let (main, w, s) = (ui.as_weak(), win.as_weak(), Rc::clone(state));
    win.on_open_texture(move |row| act(&main, &w, &s, row, Action::Open));
    let (main, w, s) = (ui.as_weak(), win.as_weak(), Rc::clone(state));
    win.on_reveal_texture(move |row| act(&main, &w, &s, row, Action::Reveal));
}

fn act(main: &slint::Weak<AppWindow>, w: &slint::Weak<ViewerWindow>, state: &SharedState, row: i32, action: Action) {
    let (Some(ui), Some(win)) = (main.upgrade(), w.upgrade()) else { return };
    let used = match state.borrow().model() {
        Some(m) => m.loaded.used_textures(),
        None => return,
    };
    let Some(texture) = usize::try_from(row).ok().and_then(|r| used.get(r)) else { return };
    model_textures::go(&ui, Some(&win.get_path()), texture, action);
}
