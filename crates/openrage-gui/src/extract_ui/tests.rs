use super::*;
use crate::util::test_support::*;

fn open(scratch: &Scratch, vpath: &str, selected: Option<&str>) {
    install_app(Some(&game_path(scratch)));
    open_listing(&game_path(scratch), vpath);
    if let Some(name) = selected {
        let i = index_of(name);
        with_app(|a| a.selected = Some(i));
    }
}

fn target() -> Option<(Arc<Rpf7>, EntryId)> {
    with_app(|a| archive_target(a))
}

#[test]
fn the_selected_entry_of_an_archive_is_what_gets_extracted() {
    let s = game_folder();
    open(&s, "common.rpf/data", Some("hello.txt"));
    let (rpf, id) = target().expect("target");
    assert_eq!(rpf.entry(id).name, "hello.txt");
}

#[test]
fn without_a_selection_the_open_archive_folder_is_extracted() {
    let s = game_folder();
    open(&s, "common.rpf/data", None);
    let (rpf, id) = target().expect("target");
    assert_eq!(rpf.entry(id).name, "data");
}

#[test]
fn what_is_on_disk_is_extracted_by_its_path() {
    let s = game_folder();
    for name in ["common.rpf", "readme.txt", "mods"] {
        open(&s, "", Some(name));
        assert!(target().is_none());
        assert_eq!(with_app(|a| batch_ui::selection(a)), batch_ui::Selection::Paths(vec![name.to_owned()]));
    }
}

#[test]
fn starting_to_extract_without_a_selection_says_what_to_do() {
    let s = game_folder();
    open(&s, "", None);
    let ui = headless();
    start_extract(&ui);
    assert_eq!(ui.get_status(), "Select what to extract first.");
    assert!(!ui.get_busy());
}

fn summary(files: u64, bytes: u64) -> openrage_app::extract::ExtractSummary {
    openrage_app::extract::ExtractSummary { target: PathBuf::from("out"), files, bytes, ..Default::default() }
}

#[test]
fn a_finished_extraction_reports_files_size_and_target() {
    assert_eq!(
        extract_message(Ok(summary(3, 2048))),
        format!("Extracted 3 files (2.0K) to {}", Path::new("out").display())
    );
}

#[test]
fn failures_are_counted_with_the_first_one() {
    let mut s = summary(1, 10);
    s.failures = vec!["a.bin: bad".into(), "b.bin: worse".into()];
    assert_eq!(
        extract_message(Ok(s)),
        format!("Extracted 1 files (10B) to {} — 2 failures, first: a.bin: bad", Path::new("out").display())
    );
}

#[test]
fn a_cancelled_extraction_says_after_how_many_files() {
    let mut s = summary(7, 10);
    s.cancelled = true;
    assert_eq!(extract_message(Ok(s)), "Cancelled after 7 files.");
}

#[test]
fn a_failed_extraction_shows_the_whole_chain_of_causes() {
    let e = anyhow::anyhow!("disk full").context("writing a.bin");
    assert_eq!(extract_message(Err(e)), "Extraction failed: writing a.bin: disk full");
}

/// A job that leaves a file in the target folder, so that a run that was not refused shows.
fn writing_job(
    out: &Path,
    _: &AtomicBool,
    _: ExtractProgress,
) -> anyhow::Result<openrage_app::extract::ExtractSummary> {
    std::fs::write(out.join("a.bin"), b"x")?;
    Ok(summary(1, 1))
}

#[test]
fn a_folder_picked_while_another_task_runs_gets_nothing() {
    let s = game_folder();
    open(&s, "common.rpf/data", Some("hello.txt"));
    let (rpf, id) = target().expect("target");
    let out = Scratch::new("extract-busy");
    let ui = headless();
    set_busy(&ui, true, "Installing…".into());
    // The running task was asked to stop: that request must survive.
    with_app(|a| a.cancel.store(true, Ordering::Relaxed));

    assert!(extract_entry_into(&ui, rpf, id, out.path().to_path_buf()).is_none());
    assert_eq!(ui.get_status(), mods_ui::WAIT_FOR_TASK);
    ui.set_status("".into());
    assert!(extract_into(&ui, out.path().to_path_buf(), writing_job).is_none());
    assert_eq!(ui.get_status(), mods_ui::WAIT_FOR_TASK);
    assert!(with_app(|a| a.busy && a.cancel.load(Ordering::Relaxed)));
    assert_eq!(std::fs::read_dir(out.path()).expect("folder").count(), 0);
    set_busy(&ui, false, String::new());
}

#[test]
fn a_picked_folder_is_extracted_into_when_nothing_runs() {
    let s = game_folder();
    open(&s, "common.rpf/data", Some("hello.txt"));
    let (rpf, id) = target().expect("target");
    let out = Scratch::new("extract-idle");
    let ui = headless();

    let worker = extract_entry_into(&ui, rpf, id, out.path().to_path_buf()).expect("started");
    assert!(ui.get_busy() && ui.get_cancellable());
    worker.join().expect("worker");
    assert!(out.path().join("hello.txt").is_file());
    set_busy(&ui, false, String::new());

    extract_into(&ui, out.path().to_path_buf(), writing_job).expect("started").join().expect("worker");
    assert!(out.path().join("a.bin").is_file());
    set_busy(&ui, false, String::new());
}
