use super::*;
use crate::util::test_support::*;

/// A game folder with a file in `mods` and no loader.
fn window() -> (Scratch, PathBuf, AppWindow) {
    let s = game_folder();
    s.write("game/mods/x64/a.rpf", b"RPF7");
    let game = game_path(&s);
    install_app(Some(&game));
    let ui = headless();
    wire(&ui);
    (s, game, ui)
}

#[test]
fn a_mods_folder_the_game_does_not_load_gets_a_hint() {
    let (_s, game, ui) = window();
    refresh(&ui);
    assert!(ui.get_mod_loader_hint().contains("neither an ASI loader nor a plugin"), "{}", ui.get_mod_loader_hint());
    // With both in place there is nothing to say.
    std::fs::write(game.join("dinput8.dll"), b"MZ..Ultimate ASI Loader").unwrap();
    std::fs::write(game.join("RageOpenV.asi"), b"MZ").unwrap();
    refresh(&ui);
    assert_eq!(ui.get_mod_loader_hint(), "");
}

#[test]
fn the_hint_can_be_dismissed_for_the_game() {
    let (_s, game, ui) = window();
    refresh(&ui);
    ui.invoke_mod_loader_dismiss();
    ui.invoke_mod_loader_dismiss();
    assert_eq!(ui.get_mod_loader_hint(), "");
    assert_eq!(with_app(|a| a.cfg.mod_loader_hint_off.clone()), [game]);
    // Dismissed: nothing is downloaded either.
    ui.invoke_mod_loader_install();
    assert!(!ui.get_mod_loader_busy());
}

#[test]
fn the_end_of_the_installation_is_told_and_the_hint_follows() {
    let (_s, game, ui) = window();
    refresh(&ui);
    ui.set_mod_loader_busy(true);
    set_busy(&ui, true, "Downloading…".into());
    let files = [("dinput8.dll", b"MZ..Ultimate ASI Loader".to_vec()), ("RageOpenV.asi", b"MZ".to_vec())];
    finish(&ui, &game, mod_loader::install_files(&game, &files));
    assert!(ui.get_status().starts_with("Installed dinput8.dll and RageOpenV.asi in "), "{}", ui.get_status());
    assert!(!ui.get_mod_loader_busy());
    assert!(!ui.get_busy() && !with_app(|a| a.busy), "other changes may start again");
    assert_eq!(ui.get_mod_loader_hint(), "");

    finish(&ui, &game, Ok(Vec::new()));
    assert_eq!(ui.get_status(), "Nothing was missing any more.");
    finish(&ui, &game, Err(anyhow::anyhow!("offline")));
    assert!(ui.get_status_error().contains("offline"));
}

#[test]
fn progress_is_given_in_percent_or_kilobytes() {
    assert_eq!(progress_text("RageOpenV", 50, Some(200)), "Downloading RageOpenV … 25 %");
    assert_eq!(progress_text("RageOpenV", 4096, None), "Downloading RageOpenV … 4 KB");
}

#[test]
fn the_download_waits_for_a_running_task() {
    let (_s, game, ui) = window();
    set_busy(&ui, true, "Installing…".into());
    ui.invoke_mod_loader_install();
    assert_eq!(ui.get_status(), mods_ui::WAIT_FOR_TASK);
    assert!(!ui.get_mod_loader_busy());
    assert!(!game.join("dinput8.dll").exists());
}
