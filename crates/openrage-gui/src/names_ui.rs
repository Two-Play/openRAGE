//! Settings → Behaviour: the list of paths tried as names of GTA VI's
//! archive entries (see `openrage_app::gta6::names`).

use std::path::Path;

use openrage_app::gta6::names;

use crate::*;

/// The line under the buttons: which list is used, or none.
fn describe(list: Option<&Path>, added: Option<usize>) -> String {
    let from_env = std::env::var_os(names::LIST_ENV).is_some();
    match (list, added) {
        (Some(list), Some(n)) => {
            format!("Using {} ({n} names to try) for archives opened from now on.", list.display())
        }
        (Some(list), None) if from_env => format!("Using {} (set by {}).", list.display(), names::LIST_ENV),
        (Some(list), None) => format!("Using {}.", list.display()),
        (None, _) => "No list is used.".to_owned(),
    }
}

pub(crate) fn show(ui: &AppWindow, added: Option<usize>) {
    let list = with_app(|a| names::list_path(&a.cfg));
    ui.set_gta6_names_set(with_app(|a| a.cfg.gta6_names.is_some()));
    ui.set_gta6_names_text(told(describe(list.as_deref(), added)).into());
}

fn choose(ui: &AppWindow) {
    let Some(path) = rfd::FileDialog::new()
        .set_title(crate::file_types::text("GTA VI name list"))
        .add_filter("Text", &["txt"])
        .pick_file()
    else {
        return;
    };
    match names::use_list(Some(&path)) {
        Ok(added) => {
            with_app(|a| openrage_app::choose!(a.cfg, gta6_names = Some(path)));
            save_settings(ui);
            show(ui, Some(added));
        }
        Err(e) => show_error(ui, format!("Could not use the name list: {e:#}")),
    }
}

/// The text while the list is downloaded.
fn progress_text(done: u64, total: Option<u64>) -> String {
    match total.filter(|t| *t > 0) {
        Some(total) => format!("Downloading the GTA VI name list … {} %", done * 100 / total),
        None => format!("Downloading the GTA VI name list … {} KB", done / 1024),
    }
}

/// Downloads the offered list in the background and uses it; how far it is
/// and how it ended show in the status bar and in the settings.
fn download(ui: &AppWindow) {
    ui.set_gta6_names_busy(true);
    let start = progress_text(0, None);
    ui.set_gta6_names_text(told(&start).into());
    ui.set_status(told(start).into());
    let w = ui.as_weak();
    std::thread::spawn(move || {
        let mut shown = String::new();
        let mut progress = |done: u64, total: Option<u64>| {
            let text = progress_text(done, total);
            if text != shown {
                shown.clone_from(&text);
                let _ = w.upgrade_in_event_loop(move |ui| {
                    ui.set_gta6_names_text(told(&text).into());
                    ui.set_status(told(text).into());
                });
            }
        };
        let result = names::download_list(&mut progress).and_then(|path| Ok((names::use_list(Some(&path))?, path)));
        let _ = w.upgrade_in_event_loop(move |ui| finish_download(&ui, result));
    });
}

fn finish_download(ui: &AppWindow, result: anyhow::Result<(usize, std::path::PathBuf)>) {
    ui.set_gta6_names_busy(false);
    match result {
        Ok((added, path)) => {
            with_app(|a| openrage_app::choose!(a.cfg, gta6_names = Some(path)));
            save_settings(ui);
            show(ui, Some(added));
            ui.set_status(
                told(format!("GTA VI name list downloaded: {added} names to try. Archives opened from now on use it."))
                    .into(),
            );
        }
        Err(e) => {
            show(ui, None);
            show_error(
                ui,
                format!("Could not download the GTA VI name list: {e:#} (it is also at {})", names::DOWNLOAD_PAGE),
            );
        }
    }
}

fn remove(ui: &AppWindow) {
    with_app(|a| openrage_app::choose!(a.cfg, gta6_names = None));
    save_settings(ui);
    // The environment variable still applies when it is set.
    let list = with_app(|a| names::list_path(&a.cfg));
    if let Err(e) = names::use_list(list.as_deref()) {
        show_error(ui, format!("Could not use the name list: {e:#}"));
    }
    show(ui, None);
}

/// Whether to ask about the list now: not asked before, and no list chosen
/// (in the settings or the environment).
fn should_ask(cfg: &openrage_app::config::Config) -> bool {
    cfg.gta6_names_asked != Some(true) && names::list_path(cfg).is_none()
}

/// When a GTA VI game is opened: asks once whether to download the list.
pub(crate) fn offer_list(ui: &AppWindow) {
    if with_app(|a| should_ask(&a.cfg)) {
        ui.set_gta6_names_ask(true);
    }
}

/// The answer to [`offer_list`]; either way it is not asked again.
fn answer(ui: &AppWindow, download_now: bool) {
    with_app(|a| openrage_app::choose!(a.cfg, gta6_names_asked = Some(true)));
    save_settings(ui);
    if download_now {
        download(ui);
    }
}

pub(crate) fn wire_names(ui: &AppWindow) {
    let w = ui.as_weak();
    ui.on_gta6_names_answer(move |yes| with_ui(&w, |ui| answer(ui, yes)));
    ui.set_gta6_names_notice(names::DOWNLOAD_NOTICE.into());
    show(ui, None);
    let w = ui.as_weak();
    ui.on_gta6_names_download(move || with_ui(&w, download));
    let w = ui.as_weak();
    ui.on_gta6_names_choose(move || with_ui(&w, choose));
    let w = ui.as_weak();
    ui.on_gta6_names_remove(move || with_ui(&w, remove));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_offered_once_and_not_when_one_is_chosen() {
        use openrage_app::config::Config;
        // Only without the environment variable, which takes the place of the setting.
        if std::env::var_os(names::LIST_ENV).is_some() {
            return;
        }
        assert!(should_ask(&Config::default()));
        assert!(!should_ask(&Config { gta6_names_asked: Some(true), ..Config::default() }));
        assert!(!should_ask(&Config { gta6_names: Some("/l.txt".into()), ..Config::default() }));
    }

    #[test]
    fn download_progress_is_in_percent_or_kilobytes() {
        assert!(progress_text(512 * 1024, Some(1024 * 1024)).ends_with("50 %"));
        assert!(progress_text(2048, None).ends_with("2 KB"));
        assert!(progress_text(0, Some(0)).ends_with("0 KB"));
    }

    #[test]
    fn the_line_says_which_list_is_used() {
        assert_eq!(describe(None, None), "No list is used.");
        let text = describe(Some(Path::new("/l/names.txt")), Some(12));
        assert!(text.contains("names.txt") && text.contains("12 names"), "{text}");
    }
}
