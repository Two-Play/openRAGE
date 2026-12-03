//! The level of detail of the viewer's model: `L` loads the next one (GTA V drawables and fragments keep up to
//! four), the model comes from the game again with its added textures.

use super::{Content, SharedState, refresh_lists, render, textures};
use crate::ViewerWindow;

/// Detail levels GTA V keeps.
const LEVELS: u64 = 4;
const NAMES: [&str; 4] = ["High", "Medium", "Low", "Very low"];

/// The name of detail level `level`.
pub fn name(level: u64) -> &'static str {
    NAMES[level.min(LEVELS - 1) as usize]
}

/// Loads the model at its next detail level (after the last comes the first again).
pub fn next(w: &slint::Weak<ViewerWindow>, state: &SharedState) {
    let Some(win) = w.upgrade() else { return };
    if !win.get_model_mode() {
        return;
    }
    let level = (state.borrow().lod + 1) % LEVELS;
    let path = win.get_path().to_string();
    let (game_dir, keys) = crate::with_app(|a| (a.game_dir.clone(), a.keys.clone()));
    let loaded = game_dir
        .ok_or_else(|| anyhow::anyhow!("no game folder"))
        .and_then(|g| openrage_app::models::load_lod(&g, keys, &path, level));
    let mut loaded = match loaded {
        Ok(l) => l,
        Err(e) => {
            win.set_texture_status(format!("Cannot load the model again: {e:#}").into());
            return;
        }
    };
    {
        let mut st = state.borrow_mut();
        if let Content::Model(old) = &st.content {
            for (name, dict) in textures::added(old) {
                loaded.add_textures(name, dict);
            }
        }
        textures::swap_model(&mut st, loaded);
        st.lod = level;
        st.collision = None;
    }
    win.set_lod_level(level as i32);
    win.set_texture_status("".into());
    let st = state.borrow();
    if let Content::Model(m) = &st.content {
        refresh_lists(&win, m, &st.entries);
    }
    let clip = st.anim.as_ref().and_then(|a| a.clip);
    drop(st);
    // The new parts need the clip bound to them again.
    if let Some(c) = clip {
        win.invoke_anim_select(c as i32);
    }
    render(w, state);
}
