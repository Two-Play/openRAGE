//! The log file of the explorer, and the panic hook that writes to it.
//!
//! Everything logged through the `log` macros goes to stderr and to `openrage.log` in
//! [`openrage_app::paths::log_dir`]. The file cannot grow without bound: once it would pass [`MAX_BYTES`] it
//! becomes `openrage.old.log` (replacing the one before) and a new file is begun, so at most twice that is kept.
//!
//! A line is `2026-12-04 18:03:11.042Z WARN  openrage_gui::viewer: message`, the time in UTC. OpenRAGE's own
//! crates are logged from `info` on (`OPENRAGE_LOG=debug` and the other level names change that), the libraries
//! it uses from `warn` on.
//!
//! Paths are logged; file contents and keys never are.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use log::{Level, LevelFilter, Log, Metadata, Record};
use openrage_app::paths;

/// The size at which the log file is set aside and a new one begun.
pub(crate) const MAX_BYTES: u64 = 1024 * 1024;

/// The level of everything that is not OpenRAGE's own code.
const LIBRARY_LEVEL: LevelFilter = LevelFilter::Warn;

/// The file the previous log is kept in: `openrage.log` → `openrage.old.log`.
pub(crate) fn old_file(path: &Path) -> PathBuf {
    path.with_extension("old.log")
}

/// Appends lines to a file and sets it aside when it would grow past the cap.
pub(crate) struct Writer {
    path: PathBuf,
    /// `None` only while the file is being set aside, or after that failed.
    file: Option<File>,
    size: u64,
    cap: u64,
}

impl Writer {
    /// Opens `path` for appending, creating it and its folder.
    pub(crate) fn open(path: &Path, cap: u64) -> io::Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let file = append(path)?;
        let size = file.metadata()?.len();
        Ok(Self { path: path.to_owned(), file: Some(file), size, cap })
    }

    /// Writes `text`, beginning a new file first if it does not fit into this one. A text longer than the cap
    /// is still written whole, into a file of its own.
    pub(crate) fn write(&mut self, text: &str) -> io::Result<()> {
        let len = text.len() as u64;
        if self.size > 0 && self.size + len > self.cap {
            self.rotate()?;
        }
        if self.file.is_none() {
            self.file = Some(append(&self.path)?);
        }
        if let Some(file) = &mut self.file {
            file.write_all(text.as_bytes())?;
            self.size += len;
        }
        Ok(())
    }

    /// Makes the file the old one and begins a new one. The file is closed first: Windows does not rename an
    /// open file.
    fn rotate(&mut self) -> io::Result<()> {
        self.file = None;
        std::fs::rename(&self.path, old_file(&self.path))?;
        self.file = Some(append(&self.path)?);
        self.size = 0;
        Ok(())
    }
}

fn append(path: &Path) -> io::Result<File> {
    OpenOptions::new().create(true).append(true).open(path)
}

/// `2026-12-04 18:03:11.042Z` for a time given as the duration since 1970 (UTC).
pub(crate) fn timestamp(since_epoch: Duration) -> String {
    let secs = since_epoch.as_secs();
    let (year, month, day) = civil_from_days((secs / 86_400) as i64);
    let (h, m, s) = (secs / 3600 % 24, secs / 60 % 60, secs % 60);
    format!("{year:04}-{month:02}-{day:02} {h:02}:{m:02}:{s:02}.{:03}Z", since_epoch.subsec_millis())
}

/// Year, month and day of a day counted from 1970-01-01 (Howard Hinnant's `civil_from_days`).
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

/// One entry of the log, ending in a line break. Further lines of `message` follow as they are.
pub(crate) fn entry(since_epoch: Duration, level: Level, target: &str, message: &str) -> String {
    format!("{} {level:<5} {target}: {message}\n", timestamp(since_epoch))
}

/// True for the crates of this workspace.
fn is_own(target: &str) -> bool {
    target.starts_with("openrage") || target.starts_with("rage_") || target == PANIC_TARGET
}

/// The level asked for with `OPENRAGE_LOG` (`off`, `error`, `warn`, `info`, `debug`, `trace`), else `info`.
pub(crate) fn level_from(setting: Option<&str>) -> LevelFilter {
    setting.and_then(|s| s.trim().parse().ok()).unwrap_or(LevelFilter::Info)
}

struct Logger {
    /// `None` if the log file could not be opened: stderr is all there is then.
    file: Option<Mutex<Writer>>,
    level: LevelFilter,
}

impl Log for Logger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        let limit = if is_own(metadata.target()) { self.level } else { LIBRARY_LEVEL.min(self.level) };
        metadata.level() <= limit
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let text = entry(now, record.level(), record.target(), &record.args().to_string());
        // Nothing can be done about a log that cannot be written.
        let _ = io::stderr().write_all(text.as_bytes());
        if let Some(file) = &self.file {
            let _ = file.lock().unwrap_or_else(PoisonError::into_inner).write(&text);
        }
    }

    fn flush(&self) {}
}

/// The log file, if the system has a place for it.
pub(crate) fn file() -> Option<PathBuf> {
    paths::log_file()
}

/// Starts logging to the log file and stderr, and makes panics end up in the log. Called once, first thing.
pub(crate) fn init() {
    let level = level_from(std::env::var("OPENRAGE_LOG").ok().as_deref());
    let opened = file().map(|path| Writer::open(&path, MAX_BYTES).map_err(|e| (path, e)));
    let (writer, failure) = match opened {
        Some(Ok(writer)) => (Some(writer), None),
        Some(Err((path, e))) => (None, Some(format!("Cannot write the log file {}: {e}", path.display()))),
        None => (None, Some("No folder for the log file on this system".to_owned())),
    };
    if log::set_boxed_logger(Box::new(Logger { file: writer.map(Mutex::new), level })).is_err() {
        return;
    }
    log::set_max_level(level);
    install_panic_hook();
    log::info!("OpenRAGE {} started ({} {})", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
    if let Some(failure) = failure {
        log::warn!("{failure}");
    }
}

/// The target panics are logged under.
const PANIC_TARGET: &str = "panic";

/// What the log says about a panic: the thread, the place, the message and the backtrace.
pub(crate) fn panic_report(thread: &str, location: Option<&str>, message: &str, backtrace: &str) -> String {
    let location = location.unwrap_or("an unknown place");
    format!("thread '{thread}' panicked at {location}: {message}\nbacktrace:\n{}", backtrace.trim_end())
}

/// The message of a panic: `panic!` carries a `&str` or a `String`.
pub(crate) fn panic_message(payload: &(dyn std::any::Any + Send)) -> &str {
    payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("(no message)")
}

/// Logs every panic with its backtrace, then lets the hook that was there before report it (on stderr).
/// A panic that is caught later (`catch_unwind`) is logged just the same.
fn install_panic_hook() {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let location = info.location().map(ToString::to_string);
        let backtrace = std::backtrace::Backtrace::force_capture().to_string();
        let report = panic_report(
            thread.name().unwrap_or("unnamed"),
            location.as_deref(),
            panic_message(info.payload()),
            &backtrace,
        );
        log::error!(target: PANIC_TARGET, "{report}");
        before(info);
    }));
}

#[cfg(test)]
mod tests;
