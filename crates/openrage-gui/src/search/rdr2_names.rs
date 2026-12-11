//! RDR2 archives only store hashes: the first index run of a game collects the
//! file names (and the texture index) from the game's own files.

use std::time::UNIX_EPOCH;

use openrage_app::rdr2::collect::{Caches, Collected, Parts, Progress, collect};
use rage_rpf::rpf8::Rdr2Keys;

use super::StatusFn;
use crate::*;

/// The status line and the part done (negative: unknown).
pub(super) fn progress_text(progress: Progress) -> (String, f32) {
    let step = |what: &str, done: usize, total: usize| {
        (format!("{what} (first time only): {done} of {total} archives"), done as f32 / total.max(1) as f32)
    };
    match progress {
        Progress::Tables => ("Collecting file names (first time only)…".to_owned(), -1.0),
        Progress::Names { done, total } => step("Collecting file names", done, total),
        Progress::Textures { done, total } => step("Indexing textures", done, total),
    }
}

/// Collects the names and texture index if the keys are there and one of the
/// caches is not (only what is missing). Runs on the index thread and ends
/// early when `cancel` is set (keeping nothing half done); whether it collected.
pub(super) fn collect_if_missing(game_dir: &Path, cancel: &AtomicBool, status: StatusFn) -> bool {
    // Stopping and resuming must not read the game twice at once.
    static COLLECTING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _collecting = COLLECTING.lock().unwrap_or_else(|e| e.into_inner());
    let Some(caches) = Caches::of(game_dir) else { return false };
    if !caches.missing() || rage_rpf::rpf8_keys::archives_under(game_dir).is_empty() {
        return false;
    }
    let keys = match openrage_app::rdr2::load_keys() {
        Ok(Some(keys)) => keys,
        _ => return false,
    };
    let started = Instant::now();
    match scan_reporting(game_dir, &keys, &caches, cancel, status) {
        Ok(None) => {
            log::info!("RDR2 names: stopped after {:.0} s", started.elapsed().as_secs_f32());
            false
        }
        Ok(Some(found)) => {
            log::info!(
                "RDR2 names: {} of {} entries, {} textures ({:.0} s)",
                found.names,
                found.entries,
                found.textures,
                started.elapsed().as_secs_f32()
            );
            true
        }
        Err(e) => {
            log::warn!("RDR2 names: {e:#}");
            false
        }
    }
}

/// Runs the scan beside this thread, which passes its progress on: the status
/// callback stays here.
fn scan_reporting(
    game_dir: &Path,
    keys: &Arc<Rdr2Keys>,
    caches: &Caches,
    cancel: &AtomicBool,
    status: StatusFn,
) -> anyhow::Result<Option<Collected>> {
    let last = std::sync::Mutex::new(Instant::now());
    let shared = std::sync::Mutex::new(Vec::new());
    let report = |p: Progress| {
        let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
        if p == Progress::Tables || last.elapsed() > Duration::from_millis(200) {
            *last = Instant::now();
            shared.lock().unwrap_or_else(|e| e.into_inner()).push(p);
        }
    };
    std::thread::scope(|scope| {
        let scan = scope.spawn(|| collect(game_dir, keys, caches, Parts::Missing, cancel, report));
        while !scan.is_finished() {
            let latest = shared.lock().unwrap_or_else(|e| e.into_inner()).drain(..).next_back();
            if let Some(p) = latest {
                let (text, part) = progress_text(p);
                status(text, part);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        scan.join().unwrap_or_else(|_| Err(anyhow::anyhow!("the collection failed")))
    })
}

/// Identifies the cached names, for the index to notice that they changed.
pub(super) fn names_stamp(names: &Path) -> Option<String> {
    let meta = std::fs::metadata(names).ok()?;
    let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some(format!("{}-{}", modified.as_nanos(), meta.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::test_support::Scratch;

    #[test]
    fn the_progress_says_how_far_the_scan_is() {
        let (text, part) = progress_text(Progress::Names { done: 1, total: 4 });
        assert_eq!(text, "Collecting file names (first time only): 1 of 4 archives");
        assert_eq!(part, 0.25);
        assert!(progress_text(Progress::Textures { done: 4, total: 4 }).0.starts_with("Indexing textures"));
        assert!(progress_text(Progress::Tables).1 < 0.0);
    }

    #[test]
    fn a_game_without_archives_is_not_scanned() {
        let s = Scratch::new("rdr2-no-archives");
        s.write("RDR2.exe", b"");
        assert!(!collect_if_missing(s.path(), &AtomicBool::new(false), &|text, _| panic!("{text}")));
    }

    #[test]
    fn the_stamp_follows_the_cache_file() {
        let s = Scratch::new("rdr2-stamp");
        assert_eq!(names_stamp(&s.path().join("none.tsv")), None);
        let file = s.write("names.tsv", b"a");
        let first = names_stamp(&file).expect("a stamp");
        s.write("names.tsv", b"ab");
        assert_ne!(names_stamp(&file), Some(first));
    }
}
