//! File → Create OIV package…: a wizard that makes an OpenIV package (`.oiv`)
//! from the changes of the mods folder or from a folder laid out like the game
//! (source, changes, details, summary). As in the DLC pack wizard
//! (`dlc_pack_ui.rs`), the steps and what each allows live in [`Wizard`]
//! (plain Rust, tested without a window) and `oiv_create.slint` only shows its
//! [`view`]; the wizard has a window of its own. Looking for the changes, putting the package together and saving
//! it run in the background.
//!
//! [`Details`] (what a package says about itself) is shared with the DLC pack
//! wizard, which can save a pack as a package too.

use std::cell::RefCell;

use openrage_app::batch::Game;
use openrage_app::oiv::build::{check_info, parse_version};
use openrage_app::oiv::export::{add_changes, add_folder, mod_changes};
use openrage_app::oiv::{PackageBuilder, PackageInfo};
use rage_mods::Change;

use crate::*;

thread_local! {
    /// The author of the package saved last, offered for the next one (this session only).
    static LAST_AUTHOR: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Remembers `author` for the next package.
pub(crate) fn remember_author(author: &str) {
    LAST_AUTHOR.with(|a| *a.borrow_mut() = author.trim().to_owned());
}

/// What keeps a package from being made (`package_details.slint` shows a text for each).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DetailsProblem {
    Name = 1,
    Author = 2,
    Version = 3,
    Icon = 4,
}

/// What a package says about itself, as edited in the form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Details {
    pub(crate) info: PackageInfo,
    /// The file name of the icon, shown in the form.
    pub(crate) icon_name: String,
}

impl Details {
    /// Details for a package named `name`, by the author of the last package.
    pub(crate) fn new(name: &str) -> Self {
        let author = LAST_AUTHOR.with(|a| a.borrow().clone());
        Details {
            info: PackageInfo { name: name.to_owned(), author, ..PackageInfo::default() },
            icon_name: String::new(),
        }
    }

    /// Sets the field `field` (as `PackageDetailsForm` names it); `false` for an unknown field.
    pub(crate) fn edit(&mut self, field: &str, value: &str) -> bool {
        let info = &mut self.info;
        let slot = match field {
            "name" => &mut info.name,
            "version" => &mut info.version,
            "author" => &mut info.author,
            "web" => &mut info.web,
            "description" => &mut info.description,
            "large-description" => &mut info.large_description,
            _ => return false,
        };
        *slot = value.to_owned();
        true
    }

    pub(crate) fn set_icon(&mut self, name: String, data: Vec<u8>) {
        self.icon_name = name;
        self.info.icon = Some(data);
    }

    pub(crate) fn remove_icon(&mut self) {
        self.icon_name.clear();
        self.info.icon = None;
    }

    /// What [`check_info`] objects to, if anything.
    pub(crate) fn problem(&self) -> Option<DetailsProblem> {
        check_info(&self.info).err()?;
        let info = &self.info;
        Some(if info.name.trim().is_empty() {
            DetailsProblem::Name
        } else if info.author.trim().is_empty() {
            DetailsProblem::Author
        } else if parse_version(&info.version).is_err() {
            DetailsProblem::Version
        } else {
            DetailsProblem::Icon
        })
    }

    /// The details with surrounding spaces taken off, as they go into the package.
    pub(crate) fn package_info(&self) -> PackageInfo {
        let i = &self.info;
        PackageInfo {
            name: i.name.trim().to_owned(),
            version: i.version.trim().to_owned(),
            author: i.author.trim().to_owned(),
            web: i.web.trim().to_owned(),
            description: i.description.trim().to_owned(),
            large_description: i.large_description.trim_end().to_owned(),
            licence: i.licence.clone(),
            icon: i.icon.clone(),
        }
    }

    pub(crate) fn view(&self) -> PackageDetails {
        let i = &self.info;
        PackageDetails {
            name: i.name.as_str().into(),
            version: i.version.as_str().into(),
            author: i.author.as_str().into(),
            web: i.web.as_str().into(),
            description: i.description.as_str().into(),
            large_description: i.large_description.as_str().into(),
            icon: self.icon_name.as_str().into(),
            problem: self.problem().map_or(0, |p| p as i32),
        }
    }
}

/// A file name for a package called `name`: `My pack 1.0.oiv`, without
/// characters that file systems do not allow.
pub(crate) fn package_file_name(name: &str) -> String {
    let clean: String =
        name.trim().chars().map(|c| if c.is_alphanumeric() || " .-_()+".contains(c) { c } else { '_' }).collect();
    let clean = clean.trim_matches(|c: char| c == '.' || c == ' ');
    format!("{}.oiv", if clean.is_empty() { "package" } else { clean })
}

/// `path` ending in `.oiv`; a name typed without it gets it.
pub(crate) fn with_oiv_extension(path: PathBuf) -> PathBuf {
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("oiv")) {
        return path;
    }
    let mut name = path.into_os_string();
    name.push(".oiv");
    PathBuf::from(name)
}

/// The top-level file a change belongs to: the path up to its first archive
/// (`update/update.rpf`), or the whole path of a loose file.
pub(crate) fn group_of(vpath: &str) -> &str {
    let mut end = 0;
    for part in vpath.split('/') {
        end += part.len();
        if part.to_ascii_lowercase().ends_with(".rpf") {
            return &vpath[..end];
        }
        end += 1;
    }
    vpath
}

/// The changes of the mods folder, grouped by top-level file, and which are chosen.
#[derive(Debug, Clone)]
pub(crate) struct Selection {
    pub(crate) changes: Vec<Change>,
    pub(crate) chosen: Vec<bool>,
    /// Each top-level file with the indices of its changes, in the order found.
    pub(crate) groups: Vec<(String, Vec<usize>)>,
}

impl Selection {
    /// Every change chosen.
    pub(crate) fn new(changes: Vec<Change>) -> Self {
        let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
        for (i, c) in changes.iter().enumerate() {
            let key = group_of(&c.vpath);
            match groups.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(key)) {
                Some((_, items)) => items.push(i),
                None => groups.push((key.to_owned(), vec![i])),
            }
        }
        Selection { chosen: vec![true; changes.len()], changes, groups }
    }

    pub(crate) fn count(&self) -> usize {
        self.chosen.iter().filter(|c| **c).count()
    }

    pub(crate) fn toggle_item(&mut self, i: usize) {
        if let Some(c) = self.chosen.get_mut(i) {
            *c = !*c;
        }
    }

    /// Chooses every change of group `g`, or none when all were chosen.
    pub(crate) fn toggle_group(&mut self, g: usize) {
        let Some((_, items)) = self.groups.get(g) else { return };
        let on = !items.iter().all(|i| self.chosen[*i]);
        for i in items {
            self.chosen[*i] = on;
        }
    }

    pub(crate) fn set_all(&mut self, on: bool) {
        self.chosen.iter_mut().for_each(|c| *c = on);
    }

    /// The chosen changes, in order.
    pub(crate) fn chosen_changes(&self) -> Vec<Change> {
        self.changes.iter().zip(&self.chosen).filter(|(_, c)| **c).map(|(ch, _)| ch.clone()).collect()
    }

    /// The rows of the list: a group with its changes below it; a group of a
    /// single change to the whole file is one row.
    pub(crate) fn rows(&self) -> Vec<OivChangeRow> {
        let kind = |c: &Change| ChangeKind::ALL.iter().position(|k| *k == c.kind).unwrap_or(0) as i32;
        let size = |c: &Change| if c.is_dir { String::new() } else { human_size(c.size) };
        let mut rows = Vec::new();
        for (g, (key, items)) in self.groups.iter().enumerate() {
            if let [only] = items.as_slice()
                && self.changes[*only].vpath == *key
            {
                let c = &self.changes[*only];
                rows.push(OivChangeRow {
                    group: false,
                    indented: false,
                    index: *only as i32,
                    label: c.vpath.as_str().into(),
                    kind: kind(c),
                    size: size(c).into(),
                    checked: self.chosen[*only],
                });
                continue;
            }
            let chosen = items.iter().filter(|i| self.chosen[**i]).count();
            rows.push(OivChangeRow {
                group: true,
                indented: false,
                index: g as i32,
                label: key.as_str().into(),
                kind: -1,
                size: format!("{chosen}/{}", items.len()).into(),
                checked: chosen == items.len(),
            });
            for i in items {
                let c = &self.changes[*i];
                let inner = c.vpath.get(key.len() + 1..).filter(|_| c.vpath.len() > key.len()).unwrap_or(&c.vpath);
                rows.push(OivChangeRow {
                    group: false,
                    indented: true,
                    index: *i as i32,
                    label: inner.into(),
                    kind: kind(c),
                    size: size(c).into(),
                    checked: self.chosen[*i],
                });
            }
        }
        rows
    }
}

/// A step of the wizard, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    Source = 0,
    /// Choosing the changes of the mods folder; skipped for a folder.
    Changes = 1,
    Details = 2,
    Summary = 3,
}

impl Step {
    const ALL: [Step; 4] = [Step::Source, Step::Changes, Step::Details, Step::Summary];

    pub(crate) fn shown(source: Source) -> Vec<Step> {
        Self::ALL.into_iter().filter(|s| *s != Step::Changes || source == Source::Mods).collect()
    }

    pub(crate) fn next(self, source: Source) -> Option<Step> {
        Self::ALL.into_iter().skip_while(|s| *s != self).skip(1).find(|s| Self::shown(source).contains(s))
    }

    pub(crate) fn back(self, source: Source) -> Option<Step> {
        Self::ALL.into_iter().rev().skip_while(|s| *s != self).skip(1).find(|s| Self::shown(source).contains(s))
    }
}

/// What goes into the package.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    /// The changes of the mods folder of the open GTA V game.
    Mods = 0,
    /// A folder laid out like the game.
    Folder = 1,
}

/// The changes of the mods folder.
#[derive(Debug, Clone, Default)]
pub(crate) enum Changes {
    #[default]
    None,
    Loading {
        done: usize,
        total: usize,
        current: String,
    },
    Ready(Selection),
    Failed(String),
}

/// The package put together for the summary, ready to be saved.
#[derive(Debug, Clone)]
pub(crate) struct Prepared {
    pub(crate) builder: Arc<PackageBuilder>,
    /// The changes (mods folder) or files (folder) in it.
    pub(crate) count: usize,
    pub(crate) warnings: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub(crate) enum PrepareState {
    #[default]
    None,
    Preparing,
    Ready(Prepared),
    Failed(String),
}

/// What to put into the package, handed to the background.
#[derive(Debug, Clone)]
pub(crate) enum Job {
    Mods { game: PathBuf, changes: Vec<Change> },
    Folder { folder: PathBuf, game: Option<PathBuf> },
}

/// Puts the package together (in the background).
pub(crate) fn prepare(info: PackageInfo, job: &Job, keys: Option<Arc<GtaVKeys>>) -> anyhow::Result<Prepared> {
    let mut builder = PackageBuilder::new(info);
    let (count, warnings) = match job {
        Job::Mods { game, changes } => (changes.len(), add_changes(&mut builder, game, keys, changes)?),
        Job::Folder { folder, game } => (add_folder(&mut builder, folder, game.as_deref())?, Vec::new()),
    };
    if builder.is_empty() {
        anyhow::bail!("nothing to put into the package");
    }
    Ok(Prepared { builder: Arc::new(builder), count, warnings })
}

/// The wizard's state.
#[derive(Debug, Clone)]
pub(crate) struct Wizard {
    pub(crate) step: Step,
    /// The open game when it is GTA V: its mods folder can be the source.
    pub(crate) game: Option<PathBuf>,
    pub(crate) source: Source,
    pub(crate) folder: Option<PathBuf>,
    pub(crate) changes: Changes,
    /// Counts the searches for changes started; the result of an older one is dropped.
    pub(crate) load_id: u64,
    pub(crate) details: Details,
    pub(crate) prepared: PrepareState,
    pub(crate) prepare_id: u64,
    /// The package is being saved.
    pub(crate) running: bool,
    pub(crate) error: String,
}

impl Wizard {
    /// A new wizard; `game` is the open game folder, used only when it is GTA V.
    pub(crate) fn new(game: Option<PathBuf>) -> Self {
        let game = game.filter(|g| Game::of(g) == Game::Gta5);
        Wizard {
            step: Step::Source,
            source: if game.is_some() { Source::Mods } else { Source::Folder },
            game,
            folder: None,
            changes: Changes::None,
            load_id: 0,
            details: Details::new(""),
            prepared: PrepareState::None,
            prepare_id: 0,
            running: false,
            error: String::new(),
        }
    }

    /// Something that goes into the package changed: it is put together again.
    fn changed(&mut self) {
        self.prepared = PrepareState::None;
    }

    /// The changes of the mods folder go into the package (when a GTA V game is open).
    pub(crate) fn choose_mods(&mut self) {
        if self.game.is_some() && self.source != Source::Mods {
            self.source = Source::Mods;
            self.changed();
        }
    }

    /// A folder laid out like the game goes into the package; Next waits for the folder
    /// ([`Wizard::choose_folder`]).
    pub(crate) fn choose_folder_source(&mut self) {
        if self.source != Source::Folder {
            self.source = Source::Folder;
            self.changed();
        }
    }

    /// `folder` is the folder laid out like the game, and the source.
    pub(crate) fn choose_folder(&mut self, folder: PathBuf) {
        if self.details.info.name.is_empty()
            && let Some(name) = folder.file_name()
        {
            self.details.info.name = name.to_string_lossy().into_owned();
        }
        self.folder = Some(folder);
        self.source = Source::Folder;
        self.changed();
    }

    pub(crate) fn selection_mut(&mut self) -> Option<&mut Selection> {
        match &mut self.changes {
            Changes::Ready(s) => {
                self.prepared = PrepareState::None;
                Some(s)
            }
            _ => None,
        }
    }

    pub(crate) fn edit_details(&mut self, field: &str, value: &str) {
        if self.details.edit(field, value) {
            self.changed();
        }
    }

    pub(crate) fn set_icon(&mut self, name: String, data: Vec<u8>) {
        self.details.set_icon(name, data);
        self.changed();
    }

    pub(crate) fn remove_icon(&mut self) {
        self.details.remove_icon();
        self.changed();
    }

    /// Marks a search for changes as running and returns its number and the
    /// game, when the changes are needed and not known yet.
    pub(crate) fn start_load(&mut self) -> Option<(u64, PathBuf)> {
        let game = self.game.clone().filter(|_| self.source == Source::Mods)?;
        if !matches!(self.changes, Changes::None) {
            return None;
        }
        self.load_id += 1;
        self.changes = Changes::Loading { done: 0, total: 0, current: String::new() };
        Some((self.load_id, game))
    }

    pub(crate) fn load_progress(&mut self, id: u64, done: usize, total: usize, current: String) {
        if id == self.load_id && matches!(self.changes, Changes::Loading { .. }) {
            self.changes = Changes::Loading { done, total, current };
        }
    }

    /// The result of search `id`; dropped when a newer one was started since.
    pub(crate) fn load_done(&mut self, id: u64, result: Result<Vec<Change>, String>) {
        if id != self.load_id || !matches!(self.changes, Changes::Loading { .. }) {
            return;
        }
        self.changes = match result {
            Ok(changes) => Changes::Ready(Selection::new(changes)),
            Err(e) => Changes::Failed(e),
        };
        self.changed();
    }

    /// What goes into the package, if the source is complete.
    pub(crate) fn job(&self) -> Option<Job> {
        match self.source {
            Source::Mods => match &self.changes {
                Changes::Ready(s) if s.count() > 0 => {
                    Some(Job::Mods { game: self.game.clone()?, changes: s.chosen_changes() })
                }
                _ => None,
            },
            Source::Folder => Some(Job::Folder { folder: self.folder.clone()?, game: self.game.clone() }),
        }
    }

    /// Marks putting the package together as running and returns its number,
    /// the details and what goes in, when the summary needs it.
    pub(crate) fn start_prepare(&mut self) -> Option<(u64, PackageInfo, Job)> {
        if self.step != Step::Summary || !matches!(self.prepared, PrepareState::None) {
            return None;
        }
        let job = self.job()?;
        self.prepare_id += 1;
        self.prepared = PrepareState::Preparing;
        Some((self.prepare_id, self.details.package_info(), job))
    }

    pub(crate) fn prepare_done(&mut self, id: u64, result: Result<Prepared, String>) {
        if id != self.prepare_id || !matches!(self.prepared, PrepareState::Preparing) {
            return;
        }
        self.prepared = match result {
            Ok(p) => PrepareState::Ready(p),
            Err(e) => PrepareState::Failed(e),
        };
    }

    /// Whether the current step is complete: Next (or Save on the summary) can be pressed.
    pub(crate) fn can_next(&self) -> bool {
        if self.running {
            return false;
        }
        match self.step {
            Step::Source => match self.source {
                Source::Mods => self.game.is_some(),
                Source::Folder => self.folder.is_some(),
            },
            Step::Changes => matches!(&self.changes, Changes::Ready(s) if s.count() > 0),
            Step::Details => self.details.problem().is_none(),
            Step::Summary => self.details.problem().is_none() && matches!(self.prepared, PrepareState::Ready(_)),
        }
    }

    pub(crate) fn next(&mut self) -> bool {
        match self.step.next(self.source).filter(|_| self.can_next()) {
            Some(step) => {
                self.step = step;
                self.error.clear();
                true
            }
            None => false,
        }
    }

    pub(crate) fn back(&mut self) -> bool {
        match self.step.back(self.source).filter(|_| !self.running) {
            Some(step) => {
                self.step = step;
                self.error.clear();
                true
            }
            None => false,
        }
    }
}

/// What the dialog shows for `w`.
pub(crate) fn view(w: &Wizard) -> OivCreateView {
    let shown = Step::shown(w.source);
    let number = shown.iter().position(|s| *s == w.step).map_or(1, |i| i + 1);
    let (loading, done, total, current) = match &w.changes {
        Changes::Loading { done, total, current } => (true, *done, *total, current.clone()),
        _ => (false, 0, 0, String::new()),
    };
    let (rows, change_count, selected) = match &w.changes {
        Changes::Ready(s) => (s.rows(), s.changes.len(), s.count()),
        _ => (Vec::new(), 0, 0),
    };
    let (count, warnings, prepare_error) = match &w.prepared {
        PrepareState::Ready(p) => (p.count, p.warnings.join("\n"), String::new()),
        PrepareState::Failed(e) => (0, String::new(), e.clone()),
        PrepareState::None | PrepareState::Preparing => (0, String::new(), String::new()),
    };
    OivCreateView {
        step: w.step as i32,
        step_number: number as i32,
        step_count: shown.len() as i32,
        can_mods: w.game.is_some(),
        source: w.source as i32,
        folder: w.folder.as_ref().map(|p| p.display().to_string()).unwrap_or_default().into(),
        loading,
        load_done: done as i32,
        load_total: total as i32,
        load_current: current.into(),
        load_error: match &w.changes {
            Changes::Failed(e) => e.as_str().into(),
            _ => SharedString::new(),
        },
        changes_ready: matches!(w.changes, Changes::Ready(_)),
        change_count: change_count as i32,
        selected_count: selected as i32,
        rows: ModelRc::new(VecModel::from(rows)),
        details: w.details.view(),
        preparing: matches!(w.prepared, PrepareState::Preparing),
        prepared_count: count as i32,
        prepare_warnings: warnings.into(),
        prepare_error: prepare_error.into(),
        can_back: w.step.back(w.source).is_some(),
        can_next: w.can_next(),
        running: w.running,
        error: w.error.as_str().into(),
    }
}

/// The status line after a package was saved.
pub(crate) fn saved_message(info: &PackageInfo, path: &Path, bytes: u64, count: usize, source: Source) -> String {
    let what = match source {
        Source::Mods => format!("{count} change(s)"),
        Source::Folder => format!("{count} file(s)"),
    };
    format!("Saved OpenIV package {} {}: {} ({what}, {})", info.name, info.version, path.display(), human_size(bytes))
}

thread_local! {
    /// The open wizard.
    static WIZARD: RefCell<Option<Wizard>> = const { RefCell::new(None) };
    /// The wizard's window, kept for the next time once it was opened.
    static WINDOW: RefCell<Option<OivCreateWindow>> = const { RefCell::new(None) };
}

fn with_wizard<R>(f: impl FnOnce(&mut Wizard) -> R) -> Option<R> {
    WIZARD.with(|w| w.borrow_mut().as_mut().map(f))
}

/// The wizard's window, if it was opened.
pub(crate) fn window() -> Option<OivCreateWindow> {
    WINDOW.with(|w| w.borrow().as_ref().map(ComponentHandle::clone_strong))
}

/// Whether the wizard is open (and its window shown).
pub(crate) fn is_open() -> bool {
    with_wizard(|_| ()).is_some() && window().is_some_and(|w| w.window().is_visible())
}

/// Shows the wizard's state in its window.
fn refresh() {
    if let (Some(v), Some(win)) = (with_wizard(|w| view(w)), window()) {
        win.set_view(v);
    }
}

/// File → Create OIV package…: opens the wizard at its first step in its window,
/// or brings an open wizard to the front.
pub(crate) fn open(ui: &AppWindow) {
    if is_open() {
        if let Some(win) = window() {
            let _ = win.show();
        }
        return;
    }
    if with_app(|a| a.busy) {
        return;
    }
    let win = match window() {
        Some(w) => w,
        None => {
            let Ok(win) = OivCreateWindow::new() else { return };
            wire(&win, ui);
            WINDOW.with(|w| *w.borrow_mut() = Some(win.clone_strong()));
            win
        }
    };
    WIZARD.with(|w| *w.borrow_mut() = Some(Wizard::new(game_dir())));
    win.set_theme_mode(ui.get_theme_mode());
    win.set_overlay_folder(ui.get_overlay_folder());
    win.set_mono_font(ui.get_mono_font());
    crate::accent::apply(&win);
    refresh();
    let _ = win.show();
}

fn wire(win: &OivCreateWindow, ui: &AppWindow) {
    let main = ui.as_weak();
    win.on_action(move |what, value| with_ui(&main, |ui| action(ui, &what, value)));
    win.on_details_edited(move |field, text| details_edited(&field, &text));
    // Closing the window cancels, unless the package is being saved.
    win.window().on_close_requested(|| {
        if with_wizard(|w| w.running) == Some(true) {
            return slint::CloseRequestResponse::KeepWindowShown;
        }
        WIZARD.with(|w| *w.borrow_mut() = None);
        slint::CloseRequestResponse::HideWindow
    });
}

fn close() {
    WIZARD.with(|w| *w.borrow_mut() = None);
    if let Some(win) = window() {
        let _ = win.hide();
    }
}

/// The window follows the main window's theme and accent.
pub(crate) fn set_theme(mode: i32) {
    if let Some(win) = window() {
        win.set_theme_mode(mode);
    }
}

pub(crate) fn set_accent() {
    if let Some(win) = window() {
        crate::accent::apply(&win);
    }
}

/// A field of the package details changed.
pub(crate) fn details_edited(field: &str, value: &str) {
    with_wizard(|w| w.edit_details(field, value));
    refresh();
}

/// A button or choice of the wizard (see `OivCreateWindow` in `oiv_create.slint`); `ui` is the main window.
pub(crate) fn action(ui: &AppWindow, what: &str, value: i32) {
    let index = usize::try_from(value).unwrap_or(usize::MAX);
    match what {
        "source" if value == 1 => {
            with_wizard(Wizard::choose_folder_source);
        }
        "source" => {
            with_wizard(Wizard::choose_mods);
        }
        "folder" => pick_source_folder(ui),
        "item" => {
            with_wizard(|w| w.selection_mut().map(|s| s.toggle_item(index)));
        }
        "group" => {
            with_wizard(|w| w.selection_mut().map(|s| s.toggle_group(index)));
        }
        "all" => {
            with_wizard(|w| w.selection_mut().map(|s| s.set_all(value != 0)));
        }
        "icon" => pick_icon(ui, |_, name, data| {
            with_wizard(|w| w.set_icon(name, data));
            refresh();
        }),
        "icon-remove" => {
            with_wizard(Wizard::remove_icon);
        }
        "back" => {
            with_wizard(Wizard::back);
        }
        "next" => {
            if with_wizard(Wizard::next) == Some(true) {
                start_load(ui);
                start_prepare(ui);
            }
        }
        "save" => pick_save_path(ui),
        "cancel" => {
            if with_wizard(|w| w.running) != Some(true) {
                close();
            }
            return;
        }
        _ => log::warn!("unknown OIV package wizard action {what}"),
    }
    refresh();
}

/// Looks for the changes of the mods folder in the background.
fn start_load(ui: &AppWindow) {
    let Some((id, game)) = with_wizard(Wizard::start_load).flatten() else { return };
    let keys = with_app(|a| a.keys.clone());
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let mut last = Instant::now();
        let progress = weak.clone();
        let result = mod_changes(&game, keys, &mut |i, n, p| {
            if last.elapsed() > Duration::from_millis(150) {
                last = Instant::now();
                let current = p.to_owned();
                let _ = progress.upgrade_in_event_loop(move |_| {
                    with_wizard(|w| w.load_progress(id, i + 1, n, current));
                    refresh();
                });
            }
        })
        .map_err(|e| format!("{e:#}"));
        let _ = weak.upgrade_in_event_loop(move |_| {
            with_wizard(|w| w.load_done(id, result));
            refresh();
        });
    });
}

/// Puts the package together in the background for the summary.
fn start_prepare(ui: &AppWindow) {
    let Some((id, info, job)) = with_wizard(Wizard::start_prepare).flatten() else { return };
    let keys = with_app(|a| a.keys.clone());
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let result = prepare(info, &job, keys).map_err(|e| format!("{e:#}"));
        let _ = weak.upgrade_in_event_loop(move |_| {
            with_wizard(|w| w.prepare_done(id, result));
            refresh();
        });
    });
}

fn pick_source_folder(ui: &AppWindow) {
    let start = with_wizard(|w| w.folder.clone()).flatten();
    dlc_pack_ui::pick_folder(ui, "Folder laid out like the game", start, |_, dir| {
        with_wizard(|w| w.choose_folder(dir));
        refresh();
    });
}

/// A PNG file dialog in the background; `apply` gets the file's name and bytes on the UI thread.
pub(crate) fn pick_icon(ui: &AppWindow, apply: fn(&AppWindow, String, Vec<u8>)) {
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let Some(file) =
            rfd::FileDialog::new().set_title("Icon of the package").add_filter("PNG image", &["png"]).pick_file()
        else {
            return;
        };
        let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let result = std::fs::read(&file);
        let _ = weak.upgrade_in_event_loop(move |ui| match result {
            Ok(data) => apply(&ui, name, data),
            Err(e) => show_error(&ui, format!("Could not read {}: {e}", file.display())),
        });
    });
}

/// A save dialog for a package in the background; `apply` gets the chosen path on the UI thread.
pub(crate) fn pick_package_path(ui: &AppWindow, file_name: String, apply: fn(&AppWindow, PathBuf)) {
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Save OpenIV package")
            .set_file_name(file_name)
            .add_filter("OpenIV package", &["oiv"])
            .save_file()
        else {
            return;
        };
        let path = with_oiv_extension(path);
        let _ = weak.upgrade_in_event_loop(move |ui| apply(&ui, path));
    });
}

fn pick_save_path(ui: &AppWindow) {
    let Some(name) = with_wizard(|w| w.can_next().then(|| package_file_name(&w.details.info.name))).flatten() else {
        return;
    };
    pick_package_path(ui, name, save);
}

/// Writes the prepared package to `path` in the background.
pub(crate) fn save(ui: &AppWindow, path: PathBuf) {
    let ready = with_wizard(|w| {
        let PrepareState::Ready(p) = &w.prepared else { return None };
        if w.step != Step::Summary || !w.can_next() {
            return None;
        }
        let builder = p.builder.clone();
        w.running = true;
        w.error.clear();
        Some(builder)
    });
    let Some(builder) = ready.flatten() else { return };
    refresh();
    set_busy(ui, true, format!("Saving OpenIV package {}…", path.display()));
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let result = builder.write(&path);
        let _ = weak.upgrade_in_event_loop(move |ui| {
            set_busy(&ui, false, String::new());
            finish_save(&ui, &path, result);
        });
    });
}

/// After saving: closes the wizard and says where the package is, or shows the error in the wizard.
pub(crate) fn finish_save(ui: &AppWindow, path: &Path, result: anyhow::Result<u64>) {
    match result {
        Ok(bytes) => {
            let msg = with_wizard(|w| {
                let count = match &w.prepared {
                    PrepareState::Ready(p) => p.count,
                    _ => 0,
                };
                remember_author(&w.details.info.author);
                saved_message(&w.details.package_info(), path, bytes, count, w.source)
            });
            close();
            ui.set_status(msg.unwrap_or_default().into());
        }
        Err(e) => {
            log::error!("Saving OpenIV package {} failed: {e:#}", path.display());
            with_wizard(|w| {
                w.running = false;
                w.error = format!("Saving the package failed: {e:#}");
            });
            refresh();
        }
    }
}

#[cfg(test)]
mod tests;
