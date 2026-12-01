//! The walker of every `verify` check: the files below the archive roots, checked on every core.

use super::*;

pub(crate) type Start = (String, Arc<Rpf7>, EntryId);

/// What a worker gets: the archive the file is in (a nested one too), the file, its path, and the
/// archive root it was found under (to report that root done once all its files are checked).
type Job<A, I> = (Arc<A>, I, String, Arc<Pending>);

/// Files of one archive root still queued or being checked, plus one while it is walked.
struct Pending {
    left: std::sync::atomic::AtomicUsize,
    prefix: String,
    report: bool,
}

impl Pending {
    fn done(&self) {
        if self.left.fetch_sub(1, std::sync::atomic::Ordering::AcqRel) == 1 && self.report {
            eprintln!("  checked {}", self.prefix);
        }
    }
}

/// Runs `work` on every file `walk` finds below the archive roots, on one
/// thread per core, each with its own stats (returned unmerged), plus the
/// errors of walking (nested archives that do not open).
///
/// Roots are walked in parallel (rayon), and the files go through a short
/// queue to the workers: one big archive (all vehicles are in one) does not
/// leave the other cores idle. Reading and decompressing happen in the
/// workers too. The workers are plain threads, not rayon tasks: walkers wait
/// on a full queue, and waiting rayon tasks could starve rayon workers.
fn run_parallel<A, I, S, W, F>(run: ParallelRun<A, I, W, F>) -> (Vec<S>, Vec<String>)
where
    A: Send + Sync,
    I: Copy + Send + Sync,
    S: Default + Send,
    W: Fn(&Arc<A>, I, &str, &mut dyn FnMut(&Arc<A>, I, &str), &mut Vec<String>) + Sync,
    F: Fn(&A, I, &str, &mut S) + Sync,
{
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
    let (send, receive) = std::sync::mpsc::sync_channel::<Job<A, I>>(workers * 4);
    // Owned by the workers only: should they all stop (a panic), the walkers stop waiting.
    let receive = Arc::new(std::sync::Mutex::new(receive));
    let work = &run.work;
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                let receive = Arc::clone(&receive);
                scope.spawn(move || run_worker(&receive, work))
            })
            .collect();
        drop(receive);
        let errors: Vec<String> =
            run.starts.par_iter().flat_map_iter(|root| queue_root(root, run.report, &send, &run.walk)).collect();
        drop(send);
        let stats = handles.into_iter().map(|h| h.join().expect("verify worker")).collect();
        (stats, errors)
    })
}

/// What [`run_parallel`] runs: `walk` finds the files below each root and `work` checks them.
struct ParallelRun<'a, A, I, W, F> {
    starts: &'a [(String, Arc<A>, I)],
    report: bool,
    walk: W,
    work: F,
}

fn run_worker<A, I, S: Default>(
    receive: &std::sync::Mutex<std::sync::mpsc::Receiver<Job<A, I>>>,
    work: &impl Fn(&A, I, &str, &mut S),
) -> S {
    let mut s = S::default();
    loop {
        // The lock is held only while waiting for the next file.
        let job = receive.lock().unwrap_or_else(|e| e.into_inner()).recv();
        let Ok((archive, id, path, pending)) = job else { break };
        work(&archive, id, &path, &mut s);
        pending.done();
    }
    s
}

/// Walks one archive root, queueing its files; returns the errors of walking.
fn queue_root<A, I, W>(
    root: &(String, Arc<A>, I),
    report: bool,
    send: &std::sync::mpsc::SyncSender<Job<A, I>>,
    walk: &W,
) -> Vec<String>
where
    I: Copy,
    W: Fn(&Arc<A>, I, &str, &mut dyn FnMut(&Arc<A>, I, &str), &mut Vec<String>),
{
    use std::sync::atomic::{AtomicUsize, Ordering};
    let (prefix, archive, dir) = root;
    let pending = Arc::new(Pending { left: AtomicUsize::new(1), prefix: prefix.clone(), report });
    let mut errors = Vec::new();
    let send = send.clone();
    walk(
        archive,
        *dir,
        prefix,
        &mut |a, id, p| {
            pending.left.fetch_add(1, Ordering::AcqRel);
            if send.send((Arc::clone(a), id, p.to_owned(), Arc::clone(&pending))).is_err() {
                pending.done();
            }
        },
        &mut errors,
    );
    pending.done();
    errors
}

/// Runs `work` on every entry below the archive roots (nested archives too)
/// that `wanted` accepts, on every core, also within one archive.
/// Returns the stats of every worker, unmerged, and the errors of nested
/// archives that do not open.
pub(crate) fn for_each_entry_parallel<S: Default + Send>(
    starts: &[Start],
    wanted: impl Fn(&rage_rpf::Entry) -> bool + Sync,
    work: impl Fn(&Rpf7, EntryId, &str, &mut S) + Sync,
) -> (Vec<S>, Vec<String>) {
    for_each_entry_parallel_reporting(starts, false, wanted, work)
}

/// [`for_each_entry_parallel`], printing `checked <root>` once all files of a root are checked.
pub(crate) fn for_each_entry_parallel_reporting<S: Default + Send>(
    starts: &[Start],
    report: bool,
    wanted: impl Fn(&rage_rpf::Entry) -> bool + Sync,
    work: impl Fn(&Rpf7, EntryId, &str, &mut S) + Sync,
) -> (Vec<S>, Vec<String>) {
    // Like `vfs::walk`, but every archive shared, so workers can read from it.
    fn walk(
        archive: &Arc<Rpf7>,
        dir: EntryId,
        prefix: &str,
        wanted: &(dyn Fn(&rage_rpf::Entry) -> bool + Sync),
        emit: &mut dyn FnMut(&Arc<Rpf7>, EntryId, &str),
        errors: &mut Vec<String>,
    ) {
        for child in archive.children(dir) {
            let entry = archive.entry(child);
            let path = if prefix.is_empty() { entry.name.clone() } else { format!("{prefix}/{}", entry.name) };
            if wanted(entry) {
                emit(archive, child, &path);
            }
            if entry.is_dir() {
                walk(archive, child, &path, wanted, emit, errors);
            } else if entry.is_archive() {
                match archive.open_child(child) {
                    Ok(inner) => walk(&Arc::new(inner), Rpf7::ROOT, &path, wanted, emit, errors),
                    Err(e) => errors.push(e.to_string()),
                }
            }
        }
    }
    let walk = |a: &Arc<Rpf7>,
                dir,
                prefix: &str,
                emit: &mut dyn FnMut(&Arc<Rpf7>, EntryId, &str),
                errors: &mut Vec<String>| { walk(a, dir, prefix, &wanted, emit, errors) };
    run_parallel(ParallelRun { starts, report, walk, work })
}

/// [`for_each_entry_parallel`] for GTA IV archives (`.rpf`, `.img`; not nested).
pub(crate) fn for_each_gta4_entry_parallel<S: Default + Send>(
    starts: &[crate::cmd::verify_gta4::Gta4Start],
    report: bool,
    wanted: impl Fn(&rage_rpf::Gta4Archive, rage_rpf::Gta4EntryId) -> bool + Sync,
    work: impl Fn(&rage_rpf::Gta4Archive, rage_rpf::Gta4EntryId, &str, &mut S) + Sync,
) -> Vec<S> {
    let walk = |a: &Arc<rage_rpf::Gta4Archive>,
                dir,
                prefix: &str,
                emit: &mut dyn FnMut(&Arc<rage_rpf::Gta4Archive>, rage_rpf::Gta4EntryId, &str),
                _: &mut Vec<String>| {
        vfs::walk_gta4(a, dir, prefix, &mut |id, p| {
            if wanted(a, id) {
                emit(a, id, p)
            }
        })
    };
    let (stats, _) = run_parallel(ParallelRun { starts, report, walk, work });
    stats
}

/// Resolves `within` to the archive directories to process: either one
/// directory inside an archive, or every `.rpf` below a real directory.
pub(crate) fn archive_roots(game_dir: &Path, within: &str, keys: Option<Arc<GtaVKeys>>) -> Result<Vec<Start>> {
    Ok(match vfs::resolve(game_dir, within, keys.clone())? {
        Node::ArchiveDir(rpf, dir) => vec![(within.trim_end_matches('/').to_owned(), rpf, dir)],
        Node::ArchiveFile(..) | Node::PlainFile(_) | Node::Rpf8File(..) | Node::Gta4File(..) => {
            bail!("{within} is not a directory")
        }
        Node::Gta4Dir(..) => bail!("{within}: this command does not support GTA IV archives yet"),
        Node::Rpf8Dir(..) => bail!("{within}: for Red Dead Redemption 2 archives use `openrage rpf8` for now"),
        Node::Dir(dir) => {
            let mut found = Vec::new();
            collect_rpfs(&dir, &mut found);
            found
                .into_iter()
                .filter_map(|p| {
                    let rel = p.strip_prefix(game_dir).unwrap_or(&p).to_string_lossy().replace('\\', "/");
                    match Rpf7::open(&p, keys.clone()) {
                        Ok(rpf) => Some((rel, Arc::new(rpf), Rpf7::ROOT)),
                        Err(e) => {
                            eprintln!("warning: {e}");
                            None
                        }
                    }
                })
                .collect()
        }
        _ => bail!("{within}: not supported"),
    })
}
