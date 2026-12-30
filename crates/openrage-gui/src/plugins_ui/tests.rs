use std::path::Path;
use std::sync::Arc;

use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use rage_rpf::{ArchiveWriter, Rpf7};
use slint::Model;

use super::*;
use crate::test_env::{Scratch, main_window};

#[test]
fn a_plain_file_is_read_for_the_preview() {
    let dir = Scratch::new("plugins-ui-plain");
    let path = dir.write("a.bin", b"bytes");
    assert_eq!(read_plain_for_preview(&path), Some(b"bytes".to_vec()));
    assert_eq!(read_plain_for_preview(&dir.path().join("missing")), None);
}

#[test]
fn an_archive_file_is_read_for_the_preview() {
    let dir = Scratch::new("plugins-ui-archive");
    let mut writer = ArchiveWriter::new();
    writer.add_file("x.bin", b"inside".to_vec()).expect("added");
    let path = dir.write("a.rpf", &writer.build().expect("built"));
    let rpf = Arc::new(Rpf7::open(&path, None).expect("opens"));
    let id = rpf.find_child(Rpf7::ROOT, "x.bin").expect("entry");
    assert_eq!(preview_bytes(Node::ArchiveFile(Arc::clone(&rpf), id)), Some(b"inside".to_vec()));
    assert_eq!(preview_bytes(Node::PlainFile(dir.write("p.bin", b"plain"))), Some(b"plain".to_vec()));
}

#[test]
fn folders_have_no_bytes_for_a_plugin() {
    let dir = Scratch::new("plugins-ui-folder");
    assert_eq!(preview_bytes(Node::Dir(dir.path().to_path_buf())), None);
}

#[test]
fn a_plugin_is_not_asked_without_an_open_game_or_about_a_missing_file() {
    let dir = Scratch::new("plugins-ui-ask");
    let none = plugins::GameContext { dir: None, keys: None };
    assert!(plugin_preview("demo", true, &none, "a.bin").is_none());
    let game = plugins::GameContext { dir: Some(dir.path().to_path_buf()), keys: None };
    assert!(plugin_preview("demo", true, &game, "missing.bin").is_none());
}

#[test]
fn a_fallback_plugin_is_not_asked_about_text() {
    let dir = Scratch::new("plugins-ui-fallback");
    dir.write("a.txt", b"plain readable text\n");
    dir.write("b.bin", &[0, 1, 2, 3, 0xFF, 0xFE, 0, 0]);
    let game = plugins::GameContext { dir: Some(dir.path().to_path_buf()), keys: None };
    assert!(plugin_preview("demo", false, &game, "a.txt").is_none());
    let result = plugin_preview("demo", false, &game, "b.bin").expect("asked about binary data");
    assert_eq!(result.info, vec![("Plugin error".to_owned(), "plugins are not loaded".to_owned())]);
    let specific = plugin_preview("demo", true, &game, "a.txt").expect("a specific plugin is asked about text too");
    assert_eq!(specific.info[0].0, "Plugin error");
}

#[test]
fn the_plugin_list_is_empty_without_plugins_and_names_the_user_folder() {
    let ui = main_window();
    refresh_plugin_rows(&ui);
    assert_eq!(ui.get_plugins().row_count(), 0);
    let folder = plugins::user_folder().map(|d| format!("Plugin folder: {}", d.display())).unwrap_or_default();
    assert_eq!(ui.get_plugin_folder(), folder);
}

#[test]
fn an_action_that_changes_game_files_needs_edit_mode() {
    let ui = main_window();
    let action = plugins::ActionRef {
        plugin_id: "demo".into(),
        plugin_name: "Demo".into(),
        action_id: "fix".into(),
        title: "Fix everything…".into(),
        modify: true,
        pick: Vec::new(),
        pick_title: String::new(),
    };
    run_plugin_action(&ui, action, "a.bin".into());
    assert_eq!(
        ui.get_status(),
        "Fix everything changes game files: unlock editing first (Read-only button in the toolbar)."
    );
    assert!(!with_app(|a| a.busy));
}

fn action() -> plugins::ActionRef {
    plugins::ActionRef {
        plugin_id: "demo".into(),
        plugin_name: "Demo".into(),
        action_id: "fix".into(),
        title: "Fix".into(),
        modify: false,
        pick: Vec::new(),
        pick_title: String::new(),
    }
}

fn finish(result: openrage_app::plugins::RunResult, game_dir: Option<&Path>) -> (String, Option<PendingWrites>) {
    finish_plugin_run(&action(), "Fix", result, game_dir, None)
}

fn changes(data: &[u8]) -> openrage_app::plugins::RunResult {
    openrage_app::plugins::RunResult {
        writes: vec![openrage_plugins::ModWrite { vpath: "loose/a.txt".into(), data: data.to_vec() }],
        ..Default::default()
    }
}

#[test]
fn a_run_without_results_says_so_with_the_last_log_line() {
    let (message, pending) = finish(Default::default(), None);
    assert_eq!(message, "Demo: nothing to save or change");
    assert!(pending.is_none());
    let mut result = openrage_app::plugins::RunResult::default();
    result.log.push(openrage_plugins::LogLine { level: openrage_plugins::Level::Info, message: "no match".into() });
    assert_eq!(finish(result, None).0, "Demo: nothing to save or change: no match");
}

#[test]
fn failures_are_counted_with_the_first_reason() {
    let result = openrage_app::plugins::RunResult {
        files: 5,
        failures: vec![("a/b.bin".into(), "boom".into()), ("c.bin".into(), "bang".into())],
        ..Default::default()
    };
    assert_eq!(finish(result, None).0, "2 of 5 files failed (a/b.bin: boom)");
}

#[test]
fn changes_without_an_open_game_are_not_offered() {
    let (message, pending) = finish(changes(b"x"), None);
    assert_eq!(message, "No game is open to change");
    assert!(pending.is_none());
}

/// A main window with `dir` as the open game and a run on it waiting in the dialog.
fn offered(dir: &Scratch) -> AppWindow {
    let ui = main_window();
    with_app(|a| a.game_dir = Some(dir.path().to_path_buf()));
    let (_, pending) = finish(changes(b"changed"), Some(dir.path()));
    offer_plugin_writes(&ui, pending.expect("changes to confirm"));
    ui
}

#[test]
fn changes_are_listed_and_nothing_is_written_until_apply() {
    let dir = Scratch::new("plugins-ui-confirm");
    let ui = offered(&dir);
    assert!(ui.get_plugin_writes_visible());
    assert_eq!(ui.get_plugin_writes_title(), "Demo: Fix");
    let row = ui.get_plugin_writes_files().row_data(0).expect("a row");
    assert_eq!((row.key.as_str(), row.value.as_str()), ("loose/a.txt", "7B"));
    assert!(!dir.path().join("mods").exists());

    let pending = take_confirmed_writes(&ui).expect("confirmed");
    assert!(!ui.get_plugin_writes_visible());
    let (message, changed) = apply_confirmed(&pending);
    assert!(changed);
    assert_eq!(message, "Changed mods/loose/a.txt (undo in History)");
    assert_eq!(std::fs::read(dir.path().join("mods/loose/a.txt")).expect("written"), b"changed");
    assert!(take_confirmed_writes(&ui).is_none(), "applied once only");
}

#[test]
fn cancel_drops_the_changes() {
    let dir = Scratch::new("plugins-ui-cancel");
    let ui = offered(&dir);
    cancel_plugin_writes(&ui);
    assert!(!ui.get_plugin_writes_visible());
    assert_eq!(ui.get_status(), "Nothing was changed.");
    assert!(take_confirmed_writes(&ui).is_none());
    assert!(!dir.path().join("mods").exists());
}

#[test]
fn a_waiting_run_is_not_replaced_and_blocks_further_runs() {
    let dir = Scratch::new("plugins-ui-second");
    let ui = offered(&dir);
    let (_, second) = finish(changes(b"second"), Some(dir.path()));
    offer_plugin_writes(&ui, second.expect("changes to confirm"));
    assert_eq!(ui.get_status(), "Demo: other plugin changes are still waiting; nothing was changed.");
    run_plugin_action(&ui, action(), "a.bin".into());
    assert_eq!(ui.get_status(), "Apply or cancel the waiting plugin changes first.");
    assert_eq!(take_confirmed_writes(&ui).expect("the first").writes[0].data, b"changed");
}

#[test]
fn a_busy_window_keeps_the_changes_waiting() {
    let dir = Scratch::new("plugins-ui-busy");
    let ui = offered(&dir);
    with_app(|a| a.busy = true);
    assert!(take_confirmed_writes(&ui).is_none());
    assert!(ui.get_plugin_writes_visible());
    with_app(|a| a.busy = false);
    assert!(take_confirmed_writes(&ui).is_some());
}

#[test]
fn switching_the_game_drops_the_changes() {
    let dir = Scratch::new("plugins-ui-switch");
    let ui = offered(&dir);
    drop_stale_plugin_writes(&ui);
    assert!(ui.get_plugin_writes_visible(), "the same game is still open");
    with_app(|a| a.game_dir = Some(dir.path().join("other")));
    drop_stale_plugin_writes(&ui);
    assert!(!ui.get_plugin_writes_visible());
    assert!(take_confirmed_writes(&ui).is_none());
    assert!(!dir.path().join("mods").exists());
}

#[test]
fn a_refused_change_leaves_no_mods_folder_behind() {
    let dir = Scratch::new("plugins-ui-refused");
    let ui = main_window();
    with_app(|a| a.game_dir = Some(dir.path().to_path_buf()));
    let mut result = changes(b"x");
    result.writes[0].vpath = "hook.asi".into();
    offer_plugin_writes(&ui, finish(result, Some(dir.path())).1.expect("changes to confirm"));
    let (message, changed) = apply_confirmed(&take_confirmed_writes(&ui).expect("confirmed"));
    assert!(message.starts_with("Changing files failed: "), "{message}");
    assert!(!changed);
    assert!(!dir.path().join("mods").exists());
}

#[test]
fn the_dialogs_buttons_and_the_game_switch_reach_the_waiting_run() {
    let dir = Scratch::new("plugins-ui-dialog");
    let ui = main_window();
    ui.window().set_size(slint::PhysicalSize::new(1200, 800));
    with_app(|a| a.game_dir = Some(dir.path().to_path_buf()));
    let applied = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = std::rc::Rc::clone(&applied);
    ui.on_plugin_writes_apply(move || count.set(count.get() + 1));
    let weak = ui.as_weak();
    ui.on_plugin_writes_cancel(move || cancel_plugin_writes(&weak.unwrap()));
    let weak = ui.as_weak();
    ui.on_plugin_writes_game_changed(move || drop_stale_plugin_writes(&weak.unwrap()));
    let long = format!("update/update.rpf/{}/a.txt", "a_rather_long_folder_name/".repeat(8));
    let offer = || {
        let mut result = changes(b"x");
        result.writes.push(openrage_plugins::ModWrite { vpath: long.clone(), data: b"y".to_vec() });
        offer_plugin_writes(&ui, finish(result, Some(dir.path())).1.expect("changes to confirm"));
        i_slint_backend_testing::mock_elapsed_time(Duration::from_secs(1));
    };
    let press = |label: &str| {
        // The button's own text carries the same label: only the button has the action.
        let button = ElementHandle::find_by_accessible_label(&ui, label)
            .find(|e| e.accessible_role() == Some(AccessibleRole::Button));
        button.unwrap_or_else(|| panic!("no {label} button")).invoke_accessible_default_action();
    };
    let row = |text: &str| {
        let found = ElementHandle::find_by_accessible_label(&ui, text).next();
        let found = found.unwrap_or_else(|| panic!("no row {text}"));
        (found.absolute_position(), found.size())
    };

    offer();
    let (first, second) = (row("loose/a.txt"), row(&long));
    assert!(first.1.height >= 10.0, "{first:?}");
    assert!(second.1.height >= 2.0 * first.1.height, "the long path wraps: {second:?}");
    assert!(second.0.y >= first.0.y + first.1.height, "rows overlap: {first:?} {second:?}");
    press("Apply");
    assert_eq!(applied.get(), 1);
    press("Cancel");
    assert!(!ui.get_plugin_writes_visible());
    assert!(PENDING.with(|p| p.borrow().is_none()));

    offer();
    // The first value of the property, so that the change handler has something to compare with.
    ui.set_settings_game_dir("first".into());
    i_slint_backend_testing::mock_elapsed_time(Duration::from_secs(1));
    assert!(ui.get_plugin_writes_visible(), "the same game is still open");
    with_app(|a| a.game_dir = Some(dir.path().join("other")));
    ui.set_settings_game_dir("second".into());
    i_slint_backend_testing::mock_elapsed_time(Duration::from_secs(1));
    assert!(!ui.get_plugin_writes_visible());
    assert!(PENDING.with(|p| p.borrow().is_none()));
}

#[test]
fn no_outputs_means_nothing_to_save() {
    assert_eq!(save_plugin_outputs("Fix", &[]), "");
}

#[test]
fn an_action_without_a_file_picker_asks_for_no_files() {
    let ui = main_window();
    let picked = pick_plugin_files(&action(), "Fix", &ui.as_weak()).expect("nothing to pick");
    assert!(picked.is_empty());
}

#[test]
fn files_picked_while_another_task_runs_start_no_plugin() {
    let dir = Scratch::new("plugins-ui-run-busy");
    let ui = main_window();
    set_busy(&ui, true, "Installing…".into());
    with_app(|a| a.cancel.store(true, Ordering::Relaxed));
    let game = plugins::GameContext { dir: Some(dir.path().to_path_buf()), keys: None };

    assert!(start_plugin_run(&ui, action(), "a.bin".into(), Vec::new(), game).is_none());
    assert_eq!(ui.get_status(), mods_ui::WAIT_FOR_TASK);
    assert!(with_app(|a| a.busy && a.cancel.load(Ordering::Relaxed)));
    assert!(!dir.path().join("mods").exists());
    set_busy(&ui, false, String::new());
}
