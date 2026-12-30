//! Debug hooks for the asset explorer: search, open a card's details, render
//! its picture again or open it in the 3D view.

use super::*;

/// `OPENRAGE_ASSET_SEARCH=<text>` searches the asset page; `OPENRAGE_ASSET=<n>`
/// opens the details of that card; with it, `OPENRAGE_RENDER_AGAIN` renders
/// the card's picture again (with its mod) and `OPENRAGE_ASSET_3D` opens it in
/// the 3D view and captures that instead (`OPENRAGE_TAB`, `OPENRAGE_PAINT`,
/// `OPENRAGE_LIVERY` and `OPENRAGE_OUTFIT` choose the panel and the look there); `OPENRAGE_ASSET_CLICK=x,y` clicks
/// there once the details have slid in and captures the page a little later
/// (then true: the snapshot is taken here).
#[cfg(debug_assertions)]
pub(super) fn debug_assets(ui: &AppWindow, path: &str) -> bool {
    if let Ok(text) = std::env::var("OPENRAGE_ASSET_SEARCH") {
        ui.set_asset_search(text.as_str().into());
        ui.invoke_asset_search_edited(text.into());
    }
    if let Some(card) = std::env::var("OPENRAGE_ASSET").ok().and_then(|s| s.parse().ok()) {
        ui.invoke_asset_card_chosen(card);
    }
    if std::env::var("OPENRAGE_RENDER_AGAIN").is_ok() {
        ui.invoke_asset_render_again();
    }
    if std::env::var("OPENRAGE_ASSET_CLICK").is_ok() {
        let (w, path) = (ui.as_weak(), path.to_owned());
        slint::Timer::single_shot(Duration::from_secs(1), move || {
            let Some(ui) = w.upgrade() else { return };
            debug_click(ui.window(), "OPENRAGE_ASSET_CLICK");
            slint::Timer::single_shot(Duration::from_secs(2), move || {
                if let Some(ui) = w.upgrade() {
                    save_snapshot_and_quit(Some(ui.window().take_snapshot()), &path);
                }
            });
        });
        return true;
    }
    if std::env::var("OPENRAGE_ASSET_3D").is_err() {
        return false;
    }
    ui.invoke_asset_open_3d();
    let path = path.to_owned();
    when_open(std::time::Instant::now(), move || capture_3d(path));
    true
}

/// Calls `then` once a viewer is open: the first model of a game may wait for its index, for minutes.
#[cfg(debug_assertions)]
fn when_open(asked: std::time::Instant, then: impl FnOnce() + 'static) {
    slint::Timer::single_shot(Duration::from_millis(200), move || {
        if viewer::newest().is_none() && asked.elapsed() < Duration::from_secs(1800) {
            return when_open(asked, then);
        }
        log::info!("Debug: in the 3D view after {:.1} s", asked.elapsed().as_secs_f32());
        then();
    });
}

/// Sets up the newest viewer as the variables say and captures it.
#[cfg(debug_assertions)]
fn capture_3d(path: String) {
    slint::Timer::single_shot(Duration::from_secs(15), || {
        if let Some(v) = viewer::newest() {
            let number = |name: &str| std::env::var(name).ok().and_then(|n| n.parse().ok());
            v.set_panel_tab(number("OPENRAGE_TAB").unwrap_or(0));
            v.set_show_info(v.get_show_info() || number("OPENRAGE_TAB").is_some());
            if let Some(n) = number("OPENRAGE_PAINT") {
                v.set_paint_index(n);
                v.invoke_paint_selected(n);
            }
            if let Some(n) = number("OPENRAGE_LIVERY") {
                v.set_livery_index(n);
                v.invoke_livery_selected(n);
            }
            if let Some(n) = number("OPENRAGE_OUTFIT") {
                v.set_outfit_index(n);
                v.invoke_outfit_selected(n);
            }
        }
    });
    slint::Timer::single_shot(Duration::from_secs(20), move || {
        save_snapshot_and_quit(viewer::newest().map(|v| v.window().take_snapshot()), &path);
    });
}
