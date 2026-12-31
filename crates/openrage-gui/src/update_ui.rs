//! New versions: the check at start (at most once a day), Help → Check for
//! updates…, the notice above the file list and installing with one click.

use std::cell::RefCell;

use openrage_app::update::{self, Install, Release, Version};

use crate::*;

/// `update-state` of the notice.
const OFFERED: i32 = 0;
const INSTALLING: i32 = 1;
const INSTALLED: i32 = 2;

thread_local! {
    /// The release on offer and how this OpenRAGE was installed.
    static FOUND: RefCell<Option<(Release, Install)>> = const { RefCell::new(None) };
}

fn found() -> Option<(Release, Install)> {
    FOUND.with(|f| f.borrow().clone())
}

/// Asks GitHub in the background whether there is a new version, unless the
/// user turned that off (GitHub's answer is used again for a day).
pub(crate) fn check_at_start(ui: &AppWindow) {
    update::clean_up();
    let (on, prereleases) =
        with_app(|a| (a.cfg.update_check.unwrap_or(true), a.cfg.update_prereleases.unwrap_or(false)));
    if !on || cfg!(test) || std::env::var_os("OPENRAGE_NO_UPDATE_CHECK").is_some() {
        return;
    }
    let w = ui.as_weak();
    std::thread::spawn(move || match update::check(prereleases, false) {
        Ok(Some(release)) => {
            let _ = w.upgrade_in_event_loop(move |ui| {
                // The user closed this version's notice before.
                if with_app(|a| a.cfg.update_skip.as_deref() != Some(release.tag.as_str())) {
                    offer(&ui, release);
                }
            });
        }
        Ok(None) => {}
        Err(e) => log::warn!("update check: {e:#}"),
    });
}

/// Help → Check for updates… and the button in the settings.
fn check_now(ui: &AppWindow) {
    let prereleases = with_app(|a| a.cfg.update_prereleases.unwrap_or(false));
    ui.set_update_status(told("Asking GitHub…").into());
    let w = ui.as_weak();
    std::thread::spawn(move || {
        let result = update::check(prereleases, true);
        let _ = w.upgrade_in_event_loop(move |ui| {
            let status = match result {
                Ok(Some(release)) => {
                    let text = format!("OpenRAGE {} is available.", release.version);
                    offer(&ui, release);
                    text
                }
                Ok(None) => format!("OpenRAGE {} is the newest version.", Version::current()),
                Err(e) => format!("Could not look for updates: {e:#}"),
            };
            ui.set_update_status(told(&status).into());
            ui.set_status(told(status).into());
        });
    });
}

/// Shows the notice for `release`, with the update button when OpenRAGE can update itself.
fn offer(ui: &AppWindow, release: Release) {
    let install = Install::detect();
    let mut text = format!("OpenRAGE {} is available (you have {}).", release.version, Version::current());
    let can_install = match update::installable(&release, &install) {
        Ok(_) => true,
        Err(why) => {
            text.push(' ');
            text.push_str(&why);
            false
        }
    };
    ui.set_update_can_install(can_install);
    ui.set_update_state(OFFERED);
    ui.set_update_text(told(text).into());
    FOUND.with(|f| *f.borrow_mut() = Some((release, install)));
}

fn install(ui: &AppWindow) {
    let Some((release, install)) = found() else { return };
    ui.set_update_state(INSTALLING);
    ui.set_update_text(told(format!("Downloading OpenRAGE {}…", release.version)).into());
    let w = ui.as_weak();
    std::thread::spawn(move || {
        let version = release.version.to_string();
        let mut shown = u64::MAX;
        let result = update::install(&release, &install, &mut |done, total| {
            let percent = done * 100 / total.max(1);
            if percent != shown {
                shown = percent;
                let text = format!("Downloading OpenRAGE {version}… {percent} %");
                let _ = w.upgrade_in_event_loop(move |ui| ui.set_update_text(told(text).into()));
            }
        });
        let _ = w.upgrade_in_event_loop(move |ui| match result {
            Ok(()) => {
                ui.set_update_state(INSTALLED);
                ui.set_update_text(told(format!("OpenRAGE {version} is installed: restart to use it.")).into());
            }
            Err(e) => {
                ui.set_update_state(OFFERED);
                ui.set_update_text(told(format!("OpenRAGE {version} is available.")).into());
                show_error(&ui, format!("Could not install the update: {e:#}"));
            }
        });
    });
}

fn restart(ui: &AppWindow) {
    let Some((_, install)) = found() else { return };
    if !crate::materials_ui::may_close() {
        return;
    }
    match update::restart(&install) {
        Ok(()) => {
            let _ = slint::quit_event_loop();
        }
        Err(e) => show_error(ui, format!("Could not restart OpenRAGE: {e:#}")),
    }
}

/// Closes the notice; the check at start does not show this version again.
fn dismiss(ui: &AppWindow) {
    if ui.get_update_state() == OFFERED
        && let Some((release, _)) = found()
    {
        with_app(|a| openrage_app::choose!(a.cfg, update_skip = Some(release.tag)));
        save_settings(ui);
    }
    ui.set_update_text(SharedString::new());
}

pub(crate) fn wire_update(ui: &AppWindow) {
    ui.set_update_check(with_app(|a| a.cfg.update_check.unwrap_or(true)));
    ui.set_update_prereleases(with_app(|a| a.cfg.update_prereleases.unwrap_or(false)));
    ui.set_update_version(told(format!("This is OpenRAGE {}.", Version::current())).into());
    let w = ui.as_weak();
    ui.on_update_check_now(move || with_ui(&w, check_now));
    let w = ui.as_weak();
    ui.on_update_install(move || with_ui(&w, install));
    let w = ui.as_weak();
    ui.on_update_restart(move || with_ui(&w, restart));
    let w = ui.as_weak();
    ui.on_update_dismiss(move || with_ui(&w, dismiss));
    let w = ui.as_weak();
    ui.on_update_open_page(move || {
        with_ui(&w, |ui| {
            let page = found().map_or_else(|| update::RELEASES_PAGE.to_owned(), |(r, _)| r.page);
            if let Err(e) = openrage_app::licenses::open_url(&page) {
                show_error(ui, format!("Cannot open the browser: {e} — the release is at {page}"));
            }
        })
    });
    let w = ui.as_weak();
    ui.on_update_check_changed(move |on| {
        with_app(|a| openrage_app::choose!(a.cfg, update_check = Some(on)));
        with_ui(&w, save_settings);
    });
    let w = ui.as_weak();
    ui.on_update_prereleases_changed(move |on| {
        with_app(|a| openrage_app::choose!(a.cfg, update_prereleases = Some(on)));
        with_ui(&w, save_settings);
    });
}

#[cfg(test)]
mod tests;
