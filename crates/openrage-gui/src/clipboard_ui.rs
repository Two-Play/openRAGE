//! Copy, Cut and Paste of files and folders in the file list.
//!
//! What was copied is kept as paths and read when it is pasted (see [`openrage_app::transfer`]). For other
//! programs, copied files are also offered as a list of files on the system's clipboard; those inside archives
//! are extracted into the cache folder for that. A list of files from another program is pasted the same way.
//! A cut stays inside OpenRAGE: no other program could take the files out of an archive.

use std::fs;

use anyhow::Context;
use openrage_app::batch::Source;
use openrage_app::install::{Dest, LooseRoot};
use openrage_app::transfer::{self, Clip, Contents, PasteInto, Pasted, Place};

use crate::*;

/// Files inside archives are extracted for other programs up to this size.
const OFFER_LIMIT: u64 = 256 << 20;

/// How long extracted files stay in the cache folder at least.
const KEPT: Duration = Duration::from_secs(24 * 3600);

/// The system's clipboard, as far as it is needed here.
trait Board {
    fn files(&mut self) -> Vec<PathBuf>;
    fn text(&mut self) -> Option<String>;
    fn set_files(&mut self, files: &[PathBuf]) -> Result<(), String>;
    fn set_text(&mut self, text: &str) -> Result<(), String>;
}

impl Board for arboard::Clipboard {
    fn files(&mut self) -> Vec<PathBuf> {
        self.get().file_list().unwrap_or_default()
    }

    fn text(&mut self) -> Option<String> {
        self.get_text().ok()
    }

    fn set_files(&mut self, files: &[PathBuf]) -> Result<(), String> {
        self.set().file_list(files).map_err(|e| e.to_string())
    }

    fn set_text(&mut self, text: &str) -> Result<(), String> {
        arboard::Clipboard::set_text(self, text).map_err(|e| e.to_string())
    }
}

/// Runs `f` with the system's clipboard; `None` if there is none.
#[cfg(not(test))]
fn with_board<R>(f: impl FnOnce(&mut dyn Board) -> R) -> Option<R> {
    util::with_clipboard(|c| f(c)).ok()
}

/// Tests have a clipboard of their own and leave the user's alone.
#[cfg(test)]
fn with_board<R>(f: impl FnOnce(&mut dyn Board) -> R) -> Option<R> {
    tests::BOARD.with(|b| Some(f(&mut *b.borrow_mut())))
}

/// What was copied or cut last.
struct Held {
    clip: Clip,
    cut: bool,
    /// The item in a few words: `a.txt`, `3 items`.
    what: String,
    /// Its paths as text, which mark the system's clipboard as ours until the files are there.
    text: String,
    /// The list of files that was on the system's clipboard after copying: another one is newer.
    offered: Vec<PathBuf>,
}

thread_local! {
    static HELD: RefCell<Option<Held>> = const { RefCell::new(None) };
}

/// A paste that waits for the answer of the dialog that asks where to, or runs.
pub(crate) struct Job {
    clip: Clip,
    cut: bool,
    what: String,
    /// The row to select afterwards.
    select: Option<String>,
    sounds: bool,
}

impl Job {
    /// Whether the files are taken away where they were.
    pub(crate) fn is_move(&self) -> bool {
        self.cut
    }
}

/// The paths of the picked rows that stand for files and folders of the game.
fn picked_paths(a: &App) -> Vec<String> {
    let Some(listing) = &a.listing else { return Vec::new() };
    let of_files = trash_ui::on_disk(listing)
        || archive_ops::is_archive_folder(&listing.location)
        || matches!(listing.location, Location::Search { .. } | Location::Changes { .. });
    if !of_files {
        return Vec::new();
    }
    let items = marks::picked(a).into_iter().filter_map(|i| listing.items.get(i));
    items
        .filter(|item| item.mark != Some(Mark::Removed))
        .map(|item| item.vpath.clone().unwrap_or_else(|| browser::join(&listing.vpath, &item.name)))
        .collect()
}

/// The files on disk the picked rows stand for, if each is exactly one.
fn picked_on_disk(a: &App, rows: usize) -> Option<Vec<PathBuf>> {
    let targets = trash_ui::targets(a);
    (targets.paths.len() == rows).then_some(targets.paths)
}

/// Copy or Cut: remembers the selected files and folders, and offers copied ones to other programs.
pub(crate) fn take(ui: &AppWindow, cut: bool) {
    let picked = with_app(|a| {
        let vpaths = picked_paths(a);
        let source = Source { game_dir: a.game_dir.clone()?, keys: a.keys.clone(), overlay: a.overlay };
        let on_disk = picked_on_disk(a, vpaths.len());
        (!vpaths.is_empty()).then_some((source, vpaths, on_disk))
    });
    let Some((source, vpaths, on_disk)) = picked else {
        return ui.set_status(told("Select files or folders first.").into());
    };
    let text = vpaths.join("\n");
    let what = match vpaths.as_slice() {
        [one] => one.rsplit('/').next().unwrap_or(one).to_owned(),
        many => format!("{} items", many.len()),
    };
    let clip = Clip::Game { source, vpaths };
    with_board(|b| match &on_disk {
        Some(files) if !cut => b.set_files(files),
        _ => b.set_text(&text),
    });
    let offered = with_board(|b| b.files()).unwrap_or_default();
    let status = if cut { format!("Cut {what}: paste to move") } else { format!("Copied {what}") };
    ui.set_status(told(status).into());
    // Not into the user's cache folder from tests.
    let extract = !cut && on_disk.is_none() && !cfg!(test);
    HELD.with(|h| *h.borrow_mut() = Some(Held { clip: clip.clone(), cut, what, text: text.clone(), offered }));
    if extract {
        offer(ui, clip, text);
    }
}

/// Extracts copied files of archives in the background, then puts them on the system's clipboard.
fn offer(ui: &AppWindow, clip: Clip, text: String) {
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let cache = openrage_app::paths::cache_dir().context("there is no cache folder");
        let files = match cache.and_then(|cache| extracted(&clip, &cache.join("clipboard"))) {
            Ok(files) => files,
            Err(e) => return log::info!("Copied files are not offered to other programs: {e:#}"),
        };
        let _ = weak.upgrade_in_event_loop(move |_| offer_files(&text, files));
    });
}

/// Puts the extracted files on the system's clipboard, unless something else was copied meanwhile.
fn offer_files(text: &str, files: Vec<PathBuf>) {
    HELD.with(|h| {
        let mut held = h.borrow_mut();
        let Some(held) = held.as_mut().filter(|h| h.text == text && !h.cut) else { return };
        with_board(|b| {
            if b.text().as_deref() == Some(text) && b.set_files(&files).is_ok() {
                held.offered = b.files();
            }
        });
    });
}

/// Extracts what was copied into a new folder in `root`; gives the paths of the items there.
fn extracted(clip: &Clip, root: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let contents = transfer::contents(clip)?;
    if contents.bytes() > OFFER_LIMIT {
        anyhow::bail!("{} are too much", human_size(contents.bytes()));
    }
    remove_old(root);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let dir = root.join(format!("{}-{}", std::process::id(), now.as_nanos()));
    fs::create_dir_all(&dir)?;
    contents.write_to(&dir).inspect_err(|_| _ = fs::remove_dir_all(&dir))
}

/// Removes the folders of earlier copies that nothing can need any more.
fn remove_old(root: &Path) {
    for entry in fs::read_dir(root).into_iter().flatten().flatten() {
        let age = entry.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
        if age.is_some_and(|age| age > KEPT) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// What Paste would put in: files copied in another program since, or what was copied or cut here.
fn clip_to_paste() -> Option<(Clip, bool, String)> {
    let files = with_board(|b| b.files()).unwrap_or_default();
    HELD.with(|h| {
        let held = h.borrow();
        let held = held.as_ref();
        if !files.is_empty() && held.is_none_or(|h| h.offered != files) {
            let what = match files.as_slice() {
                [one] => one.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                many => format!("{} items", many.len()),
            };
            return Some((Clip::Files(files), false, what));
        }
        held.map(|h| (h.clip.clone(), h.cut, h.what.clone()))
    })
}

/// The two places of the dialog, and which one is taken without asking when nothing is replaced (`true`: the
/// overlay folder). A folder of the game itself is always asked about.
fn unasked(place: &drop_ui::Place, writes_in_game: bool) -> Option<bool> {
    match place {
        drop_ui::Place::Folder { in_overlay: false, .. } => None,
        drop_ui::Place::Folder { .. } | drop_ui::Place::Archive { in_overlay: true, .. } => Some(false),
        drop_ui::Place::Archive { .. } => Some(!writes_in_game),
    }
}

/// Where a paste into one of the dialog's places goes.
fn place_at(target: &drop_ui::Target, game_dir: &Path, keys: Option<Arc<GtaVKeys>>, keep_original: bool) -> Place {
    let (dir, into) = match target {
        drop_ui::Target::Folder { root, rel } => (rel, PasteInto::Folder(*root)),
        drop_ui::Target::Archive { vpath, in_game: true } => (vpath, PasteInto::Archive(Dest::Game { keep_original })),
        drop_ui::Target::Archive { vpath, in_game: false } => (vpath, PasteInto::Archive(Dest::Overlay)),
    };
    Place { game_dir: game_dir.to_owned(), keys, dir: dir.clone(), into }
}

/// The open game, and how its changes are written.
#[derive(Clone)]
struct Open {
    game_dir: PathBuf,
    keys: Option<Arc<GtaVKeys>>,
    keep_original: bool,
}

fn open_game() -> Option<Open> {
    with_app(|a| {
        Some(Open {
            game_dir: a.game_dir.clone()?,
            keys: a.keys.clone(),
            keep_original: a.cfg.keep_originals.unwrap_or(true),
        })
    })
}

/// Paste: puts what was copied into the folder shown. Asks first when files are replaced, or when the folder is
/// one of the game itself.
pub(crate) fn paste(ui: &AppWindow) {
    let Some(open) = open_game() else { return ui.set_status(told("Open a game first.").into()) };
    let place = with_app(|a| a.listing.as_ref().and_then(|l| drop_ui::place_of(l, folder_of(&open.game_dir)).ok()));
    let Some(place) = place else {
        return ui.set_status(told("Open a folder, or a folder inside an archive, to paste into it.").into());
    };
    if !ui.get_edit_mode() {
        return ui.set_status(told("Unlock editing to paste files.").into());
    }
    if mods_ui::refuse_while_writing(ui) {
        return;
    }
    let Some((clip, cut, what)) = clip_to_paste() else {
        return ui.set_status(told("There are no copied files to paste.").into());
    };
    let game = drop_ui::game_kind(&open.game_dir);
    let offer = drop_ui::offer(&game, &place, &drop_ui::mods_shown(&open.game_dir, &place, game.overlay));
    let unasked = unasked(&place, game.writes_in_game);
    set_busy(ui, true, "Looking up the copied files…".into());
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let found = transfer::contents(&clip).map(|contents| Looked::up((&clip, cut), &contents, offer, &open));
        let _ = weak.upgrade_in_event_loop(move |ui| {
            set_busy(&ui, false, String::new());
            match found {
                Ok(looked) => {
                    let (select, sounds) = (looked.select.clone(), looked.sounds);
                    looked_up(&ui, looked, unasked, Job { clip, cut, what, select, sounds });
                }
                Err(e) => show_error(&ui, format!("Pasting failed: {e:#}")),
            }
        });
    });
}

fn folder_of(game_dir: &Path) -> &'static str {
    rage_mods::overlay::folder_name(game_dir)
}

/// The dialog's two places with what is replaced there.
struct Looked {
    offer: drop_ui::Offer,
    /// For "here" and for the overlay folder.
    replaced: [usize; 2],
    names: String,
    select: Option<String>,
    sounds: bool,
}

impl Looked {
    fn up((clip, cut): (&Clip, bool), contents: &Contents, mut offer: drop_ui::Offer, open: &Open) -> Self {
        let mut replaced = [0; 2];
        for (choice, n) in [&mut offer.here, &mut offer.mods].into_iter().zip(&mut replaced) {
            let Ok(target) = &choice.target else { continue };
            let place = place_at(target, &open.game_dir, open.keys.clone(), open.keep_original);
            if let Some(reason) = transfer::refusal(clip, contents, &place, cut) {
                choice.target = Err(format!("{reason}."));
                continue;
            }
            match transfer::clashes(contents, &place) {
                Ok(c) => match c.refused {
                    Some(reason) => choice.target = Err(format!("{reason}.")),
                    None => *n = c.files.len(),
                },
                Err(e) => choice.target = Err(format!("{e:#}")),
            }
        }
        let names: Vec<&str> = contents.names().collect();
        let mut shown = names.iter().take(4).copied().collect::<Vec<_>>().join(", ");
        if names.len() > 4 {
            shown.push_str(&format!(" and {} more", names.len() - 4));
        }
        let select = (names.len() == 1).then(|| names[0].to_owned());
        let sounds = names.iter().any(|n| browser::is_audio(n));
        Self { offer, replaced, names: shown, select, sounds }
    }
}

/// Pastes at once, or asks where to and whether files are replaced.
fn looked_up(ui: &AppWindow, looked: Looked, unasked: Option<bool>, job: Job) {
    let Looked { offer, replaced, names, .. } = looked;
    if let Some(to_mods) = unasked.filter(|&to_mods| replaced[usize::from(to_mods)] == 0) {
        let choice = if to_mods { offer.mods } else { offer.here };
        return run(ui, choice, job, false);
    }
    let title = if job.cut { format!("Move {}", job.what) } else { format!("Copy {}", job.what) };
    drop_ui::ask(ui, title, names, drop_ui::Pending::pasting(offer, job), replaced);
}

/// Pastes into the place of `choice`; files there are replaced only with `replace`.
pub(crate) fn run(ui: &AppWindow, choice: drop_ui::Choice, job: Job, replace: bool) {
    let target = match choice.target {
        Ok(target) => target,
        Err(reason) => return show_error(ui, reason),
    };
    let (Some(open), Some(current)) = (open_game(), with_app(|a| Some(a.listing.as_ref()?.vpath.clone()))) else {
        return;
    };
    if mods_ui::refuse_while_writing(ui) {
        return;
    }
    let place = place_at(&target, &open.game_dir, open.keys, open.keep_original);
    let verb = if job.cut { "Moved" } else { "Copied" };
    let description = format!("{verb} {} to {}", job.what, choice.shown);
    set_busy(ui, true, format!("{} {}…", if job.cut { "Moving" } else { "Copying" }, job.what));
    if let PasteInto::Archive(dest) = place.into {
        copy_notice::show(ui, copy_notice::first_copies(&place.game_dir, [place.dir.as_str()], dest));
    }
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let started = Instant::now();
        let result = transfer::paste(&job.clip, &place, job.cut, replace, &description);
        let _ = weak.upgrade_in_event_loop(move |ui| {
            set_busy(&ui, false, String::new());
            match result {
                Ok(done) => pasted(&ui, &place, &job, &current, &message(&description, started, &done)),
                Err(e) => show_error(&ui, format!("{description} failed: {e:#}")),
            }
        });
    });
}

/// After a paste: the folder again with the first item selected; files that were moved cannot be pasted again.
fn pasted(ui: &AppWindow, place: &Place, job: &Job, current: &str, message: &str) {
    if job.cut {
        HELD.with(|h| h.borrow_mut().take());
    }
    // The folder may have been in what was moved, or another game was opened.
    if with_app(|a| a.game_dir.as_deref() == Some(place.game_dir.as_path())) {
        let in_overlay = place.into != PasteInto::Folder(LooseRoot::Game);
        drop_ui::show_copied(ui, in_overlay, current, job.select.as_deref());
    }
    if job.sounds {
        sound_window::reload();
    }
    ui.set_status(told(message).into());
}

fn message(description: &str, started: Instant, done: &Pasted) -> String {
    let left_out = match done.left_out {
        0 => String::new(),
        1 => " (1 empty folder left out: the archive cannot hold any)".to_owned(),
        n => format!(" ({n} empty folders left out: the archive cannot hold any)"),
    };
    archive_ops::applied_message(&format!("{description}{left_out}"), started, done.copied_archive)
}

#[cfg(test)]
mod tests;
