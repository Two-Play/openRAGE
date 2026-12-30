//! Rolling back an archive commit that failed after its backup was journaled.

use std::fs;
use std::path::PathBuf;

use rage_rpf::{Backup, CommitStats, RpfError};

use super::Journal;

const OLD: &[u8] = b"table...data that was there before";

/// An archive with the old content and the journal of its mods folder, in a fresh folder.
fn archive(name: &str) -> (PathBuf, Journal) {
    // A scratch folder for a test, not a secret.
    // nosemgrep: rust.lang.security.temp-dir.temp-dir
    let mods = std::env::temp_dir().join(format!("openrage-rollback-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&mods);
    fs::create_dir_all(&mods).unwrap();
    fs::write(mods.join("a.rpf"), OLD).unwrap();
    let journal = Journal::new(&mods);
    (mods.join("a.rpf"), journal)
}

/// Journals the backup, leaves `torn` behind and fails.
fn failed_commit(journal: &Journal, path: &std::path::Path, torn: &[u8]) -> anyhow::Error {
    let backup = Backup { old_len: OLD.len() as u64, new_len: OLD.len() as u64 + 8, region: OLD[..8].to_vec() };
    journal
        .recorded_commit(
            path,
            &mut |b| Ok(journal.record_edit("a.rpf", "edit", b).unwrap()),
            |before| -> Result<CommitStats, RpfError> {
                before(&backup)?;
                fs::write(path, torn)?;
                Err(RpfError::Edit("disk full".into()))
            },
        )
        .unwrap_err()
}

#[test]
fn a_commit_that_fails_after_the_backup_is_rolled_back_and_leaves_no_entry() {
    let (path, journal) = archive("torn");
    let mut torn = OLD.to_vec();
    torn[..5].copy_from_slice(b"XXXXX");
    torn.extend(b"app");
    assert_eq!(failed_commit(&journal, &path, &torn).to_string(), "disk full");
    assert_eq!(fs::read(&path).unwrap(), OLD);
    assert!(journal.entries().unwrap().is_empty());
}

#[test]
fn the_entry_stays_when_the_archive_cannot_be_rolled_back() {
    let (path, journal) = archive("short");
    let error = format!("{:#}", failed_commit(&journal, &path, b"cut"));
    assert!(error.contains("could not be put back") && error.contains("disk full"), "{error}");
    assert_eq!(fs::read(&path).unwrap(), b"cut");
    assert_eq!(journal.entries().unwrap().len(), 1);
}

#[test]
fn an_entry_left_half_written_keeps_its_number_and_is_not_listed() {
    let (path, journal) = archive("leftover");
    journal.record_created("first.rpf", "create").unwrap();
    let dir = path.parent().unwrap().join(rage_mods::overlay::OPENRAGE_FOLDER).join("journal");
    fs::write(dir.join("000002.tmp"), "time=1\n").unwrap();
    assert_eq!(journal.record_created("second.rpf", "create").unwrap(), 3);
    assert_eq!(journal.entries().unwrap().iter().map(|e| e.id).collect::<Vec<_>>(), [3, 1]);
}

#[test]
fn publishing_an_entry_never_replaces_one_and_leaves_no_temporary_file() {
    let (path, journal) = archive("publish");
    let dir = path.parent().unwrap().join(rage_mods::overlay::OPENRAGE_FOLDER).join("journal");
    journal.record_created("first.rpf", "create").unwrap();
    let written = fs::read(dir.join("000001.txt")).unwrap();
    let taken = journal.publish_text(1, "time=2\n").unwrap_err();
    assert_eq!(taken.kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!(fs::read(dir.join("000001.txt")).unwrap(), written);
    let names: Vec<_> = fs::read_dir(&dir).unwrap().map(|f| f.unwrap().file_name()).collect();
    assert_eq!(names, ["000001.txt"]);
}
