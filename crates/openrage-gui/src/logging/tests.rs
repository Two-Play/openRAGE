use std::time::Duration;

use log::{Level, LevelFilter, Log, Metadata};

use super::*;
use crate::test_env::Scratch;

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

#[test]
fn timestamps_are_utc_dates_with_milliseconds() {
    assert_eq!(timestamp(Duration::ZERO), "1970-01-01 00:00:00.000Z");
    assert_eq!(timestamp(Duration::from_millis(1_700_000_000_042)), "2023-11-14 22:13:20.042Z");
    // A leap day, and the last second before it.
    assert_eq!(timestamp(Duration::from_secs(1_709_164_800)), "2024-02-29 00:00:00.000Z");
    assert_eq!(timestamp(Duration::from_secs(1_709_164_799)), "2024-02-28 23:59:59.000Z");
    assert_eq!(timestamp(Duration::from_secs(4_102_444_800)), "2100-01-01 00:00:00.000Z");
}

#[test]
fn an_entry_has_time_level_and_origin() {
    let at = Duration::from_millis(1_700_000_000_042);
    assert_eq!(
        entry(at, Level::Warn, "openrage_gui::viewer", "Cannot copy to the clipboard"),
        "2023-11-14 22:13:20.042Z WARN  openrage_gui::viewer: Cannot copy to the clipboard\n"
    );
    assert_eq!(entry(at, Level::Error, "panic", "a\nb"), "2023-11-14 22:13:20.042Z ERROR panic: a\nb\n");
}

#[test]
fn the_writer_creates_the_folder_and_appends() {
    let scratch = Scratch::new("log-append");
    let path = scratch.path().join("logs").join("openrage.log");
    let mut writer = Writer::open(&path, 1000).expect("log file");
    writer.write("one\n").expect("write");
    drop(writer);
    // The next start goes on in the same file.
    let mut writer = Writer::open(&path, 1000).expect("log file");
    writer.write("two\n").expect("write");
    assert_eq!(read(&path), "one\ntwo\n");
    assert!(!old_file(&path).exists());
}

#[test]
fn a_full_file_is_set_aside_and_only_one_old_file_is_kept() {
    let scratch = Scratch::new("log-rotate");
    let path = scratch.path().join("openrage.log");
    let old = old_file(&path);
    assert_eq!(old.file_name().and_then(|n| n.to_str()), Some("openrage.old.log"));
    let mut writer = Writer::open(&path, 10).expect("log file");
    writer.write("12345\n").expect("write");
    // Exactly at the cap still fits.
    writer.write("abc\n").expect("write");
    assert_eq!(read(&path), "12345\nabc\n");
    writer.write("next\n").expect("write");
    assert_eq!(read(&old), "12345\nabc\n");
    assert_eq!(read(&path), "next\n");
    writer.write("more!!\n").expect("write");
    assert_eq!(read(&old), "next\n");
    assert_eq!(read(&path), "more!!\n");
}

#[test]
fn the_size_of_an_existing_file_counts() {
    let scratch = Scratch::new("log-existing");
    let path = scratch.write("openrage.log", b"from before\n");
    let mut writer = Writer::open(&path, 16).expect("log file");
    writer.write("today\n").expect("write");
    assert_eq!(read(&old_file(&path)), "from before\n");
    assert_eq!(read(&path), "today\n");
}

#[test]
fn the_files_never_pass_the_cap_however_much_is_logged() {
    let scratch = Scratch::new("log-cap");
    let path = scratch.path().join("openrage.log");
    let mut writer = Writer::open(&path, 200).expect("log file");
    for i in 0..500 {
        writer.write(&format!("line {i}\n")).expect("write");
        let size = |p: &Path| std::fs::metadata(p).map_or(0, |m| m.len());
        assert!(size(&path) <= 200 && size(&old_file(&path)) <= 200);
    }
    assert!(read(&path).ends_with("line 499\n"));
}

#[test]
fn a_text_longer_than_the_cap_gets_a_file_of_its_own() {
    let scratch = Scratch::new("log-long");
    let path = scratch.path().join("openrage.log");
    let mut writer = Writer::open(&path, 8).expect("log file");
    writer.write("a long backtrace\n").expect("write");
    assert_eq!(read(&path), "a long backtrace\n");
    writer.write("x\n").expect("write");
    assert_eq!(read(&old_file(&path)), "a long backtrace\n");
    assert_eq!(read(&path), "x\n");
}

#[test]
fn the_level_comes_from_the_setting() {
    assert_eq!(level_from(None, None), LevelFilter::Info);
    assert_eq!(level_from(None, Some("debug")), LevelFilter::Debug);
    assert_eq!(level_from(None, Some(" OFF ")), LevelFilter::Off);
    assert_eq!(level_from(None, Some("loud")), LevelFilter::Info);
}

#[test]
fn the_environment_overrides_the_setting() {
    assert_eq!(level_from(Some("trace"), Some("error")), LevelFilter::Trace);
    assert_eq!(level_from(Some("loud"), Some("error")), LevelFilter::Error);
}

#[test]
fn every_level_of_the_list_is_saved_under_a_name_that_is_read_back() {
    for (i, (level, label)) in LEVELS.iter().enumerate() {
        assert!(!label.is_empty());
        assert_eq!(level_index(Some(&level_name(*level))), i);
    }
    assert_eq!(level_name(LevelFilter::Warn), "warn");
    // No setting, or one that is no level: "Normal".
    assert_eq!(LEVELS[level_index(None)].0, LevelFilter::Info);
    assert_eq!(LEVELS[level_index(Some("loud"))].0, LevelFilter::Info);
}

#[test]
fn the_level_of_a_logger_can_be_changed() {
    let logger = Logger::new(None, LevelFilter::Info);
    let debug = Metadata::builder().level(Level::Debug).target("openrage_gui").build();
    assert!(!logger.enabled(&debug));
    logger.level.store(LevelFilter::Debug as usize, Ordering::Relaxed);
    assert_eq!(logger.level(), LevelFilter::Debug);
    assert!(logger.enabled(&debug));
}

#[test]
fn libraries_are_logged_from_warnings_on() {
    let logger = Logger::new(None, LevelFilter::Debug);
    let enabled = |level, target| logger.enabled(&Metadata::builder().level(level).target(target).build());
    assert!(enabled(Level::Debug, "openrage_gui::navigate"));
    assert!(enabled(Level::Info, "rage_rpf::vfs"));
    assert!(!enabled(Level::Trace, "openrage_app"));
    assert!(enabled(Level::Warn, "wgpu_core::device"));
    assert!(!enabled(Level::Info, "wgpu_core::device"));
    assert!(enabled(Level::Error, PANIC_TARGET));
    // A lower level of our own also silences the libraries.
    let quiet = Logger::new(None, LevelFilter::Error);
    assert!(!quiet.enabled(&Metadata::builder().level(Level::Warn).target("wgpu_core").build()));
}

#[test]
fn a_panic_report_names_thread_place_and_message() {
    let report =
        panic_report("main", Some("crates/openrage-gui/src/scene.rs:12:5"), "index out of bounds", "0: a\n1: b\n");
    assert_eq!(
        report,
        "thread 'main' panicked at crates/openrage-gui/src/scene.rs:12:5: index out of bounds\nbacktrace:\n0: a\n1: b"
    );
    assert!(panic_report("worker", None, "boom", "").starts_with("thread 'worker' panicked at an unknown place: boom"));
}

#[test]
fn the_message_of_a_panic_is_found_in_its_payload() {
    let from_literal = std::panic::catch_unwind(|| std::panic::panic_any("plain")).expect_err("a panic");
    assert_eq!(panic_message(from_literal.as_ref()), "plain");
    let formatted = std::panic::catch_unwind(|| std::panic::panic_any(format!("row {}", 7))).expect_err("a panic");
    assert_eq!(panic_message(formatted.as_ref()), "row 7");
    let other = std::panic::catch_unwind(|| std::panic::panic_any(42)).expect_err("a panic");
    assert_eq!(panic_message(other.as_ref()), "(no message)");
}

#[test]
fn a_panic_ends_up_in_the_log_with_its_place() {
    // What the hook does, without replacing the hook of the test run: the report goes through a logger
    // into a file.
    let scratch = Scratch::new("log-panic");
    let path = scratch.path().join("openrage.log");
    let logger = Logger::new(Some(Writer::open(&path, MAX_BYTES).expect("log file")), LevelFilter::Info);
    let report = panic_report("main", Some("src/main.rs:1:1"), "boom", "0: main");
    logger.log(&log::Record::builder().level(Level::Error).target(PANIC_TARGET).args(format_args!("{report}")).build());
    let text = read(&path);
    assert!(
        text.contains(" ERROR panic: thread 'main' panicked at src/main.rs:1:1: boom\nbacktrace:\n0: main\n"),
        "{text}"
    );
}
