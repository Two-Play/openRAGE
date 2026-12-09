//! File → New DLC pack…: a wizard that creates a GTA V DLC pack step by step
//! (name, kind, content, options, package details, summary). The steps and what each allows
//! live in [`Wizard`] (plain Rust, tested without a window); the window in
//! `dlc_pack.slint` only shows its [`view`]. Planning the content and creating
//! the pack run in the background.

use std::cell::RefCell;

use openrage_app::batch::Game;
use openrage_app::dlc_pack::{self, CreatedPack, DEFAULT_ORDER, DLCPACKS, Destination, Kind, Plan, Spec};

use crate::oiv_create_ui::Details;
use crate::*;

/// A step of the wizard, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    Name,
    Kind,
    /// The folder with the pack's files; skipped for an empty pack.
    Content,
    Options,
    /// What the package says about itself; only when the pack is saved as one.
    Package,
    Summary,
}

impl Step {
    const ALL: [Step; 6] = [Step::Name, Step::Kind, Step::Content, Step::Options, Step::Package, Step::Summary];

    /// The steps a pack of `kind` goes through; `package`: it is saved as an OpenIV package.
    pub(crate) fn shown(kind: Kind, package: bool) -> Vec<Step> {
        Self::ALL
            .into_iter()
            .filter(|s| (*s != Step::Content || kind.needs_source()) && (*s != Step::Package || package))
            .collect()
    }

    /// The step after this one; `None` on the last.
    pub(crate) fn next(self, kind: Kind, package: bool) -> Option<Step> {
        Self::ALL.into_iter().skip_while(|s| *s != self).skip(1).find(|s| Self::shown(kind, package).contains(s))
    }

    /// The step before this one; `None` on the first.
    pub(crate) fn back(self, kind: Kind, package: bool) -> Option<Step> {
        Self::ALL.into_iter().rev().skip_while(|s| *s != self).skip(1).find(|s| Self::shown(kind, package).contains(s))
    }
}

/// Where the pack goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    /// Into the mods folder of the open GTA V game.
    Game = 0,
    /// Into a folder of the user's choice.
    Folder = 1,
    /// Into an OpenIV package, saved where the user chooses when creating it.
    Package = 2,
}

/// What keeps a name from being used (`dlc_pack.slint` shows a text for each).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NameProblem {
    Empty = 1,
    Invalid = 2,
    /// The game (or its mods folder) already has a pack of that name: it
    /// cannot go into the game, but into a folder or a package.
    Taken = 3,
}

/// What is wrong with `name`, if anything; `game` is the GTA V folder the pack may go into.
pub(crate) fn name_problem(name: &str, game: Option<&Path>) -> Option<NameProblem> {
    if name.is_empty() {
        Some(NameProblem::Empty)
    } else if dlc_pack::check_name(name).is_err() {
        Some(NameProblem::Invalid)
    } else if game.is_some_and(|g| dlc_pack::exists_in_game(g, name)) {
        Some(NameProblem::Taken)
    } else {
        None
    }
}

/// Where the files of the content folder go.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum PlanState {
    /// Not planned (yet, or again after the name or kind changed).
    #[default]
    None,
    Planning,
    Ready(Plan),
    Failed(String),
}

/// What happens to `dlclist.xml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ListState {
    Added = 0,
    /// The pack goes into the game but the user turned listing off.
    Off = 1,
    /// The pack is saved outside the game.
    Outside = 2,
    /// The package adds the pack to the list when it is installed.
    PackageAdds = 3,
    /// The package leaves the list alone.
    PackageOff = 4,
}

/// The wizard's state.
#[derive(Debug, Clone)]
pub(crate) struct Wizard {
    pub(crate) step: Step,
    pub(crate) name: String,
    pub(crate) name_problem: Option<NameProblem>,
    pub(crate) kind: Kind,
    pub(crate) source: Option<PathBuf>,
    pub(crate) plan: PlanState,
    /// Counts the plans started; the result of an older one is dropped.
    pub(crate) plan_id: u64,
    /// The open game when it is GTA V: the pack can go into it.
    pub(crate) game: Option<PathBuf>,
    pub(crate) place: Place,
    pub(crate) folder: Option<PathBuf>,
    /// What the package says about itself, for [`Place::Package`].
    pub(crate) details: Details,
    /// The package name was edited: it no longer follows the pack's name.
    pub(crate) details_named: bool,
    pub(crate) add_to_list: bool,
    pub(crate) order: u32,
    /// The pack is being created.
    pub(crate) running: bool,
    /// Why creating the pack failed.
    pub(crate) error: String,
}

impl Wizard {
    /// A new wizard; `game` is the open game folder, used only when it is GTA V.
    pub(crate) fn new(game: Option<PathBuf>) -> Self {
        let game = game.filter(|g| Game::of(g) == Game::Gta5);
        Wizard {
            step: Step::Name,
            name: String::new(),
            name_problem: Some(NameProblem::Empty),
            kind: Kind::Empty,
            source: None,
            plan: PlanState::None,
            plan_id: 0,
            place: if game.is_some() { Place::Game } else { Place::Folder },
            game,
            folder: None,
            details: Details::new(""),
            details_named: false,
            add_to_list: true,
            order: DEFAULT_ORDER,
            running: false,
            error: String::new(),
        }
    }

    pub(crate) fn set_name(&mut self, name: &str) {
        self.name_problem = name_problem(name, self.game.as_deref());
        if name != self.name {
            // The stream archive inside the pack is named after it.
            self.plan = PlanState::None;
            self.name = name.to_owned();
        }
        if !self.details_named {
            self.details.info.name = name.to_owned();
        }
    }

    pub(crate) fn set_kind(&mut self, kind: Kind) {
        if kind != self.kind {
            self.kind = kind;
            self.plan = PlanState::None;
        }
    }

    /// Uses `dir` as the content folder; the plan for it is started with [`Wizard::start_plan`].
    pub(crate) fn set_source(&mut self, dir: PathBuf) {
        self.source = Some(dir);
        self.plan = PlanState::None;
    }

    /// Marks a plan as running and returns its number and what to plan, when
    /// there is a content folder and no plan for it yet.
    pub(crate) fn start_plan(&mut self) -> Option<(u64, Spec)> {
        if !self.kind.needs_source() || self.source.is_none() || self.plan != PlanState::None {
            return None;
        }
        self.plan_id += 1;
        self.plan = PlanState::Planning;
        Some((self.plan_id, self.spec()))
    }

    /// The result of plan `id`; dropped when a newer one was started since.
    pub(crate) fn plan_done(&mut self, id: u64, result: Result<Plan, String>) {
        if id != self.plan_id || self.plan != PlanState::Planning {
            return;
        }
        self.plan = match result {
            Ok(plan) => PlanState::Ready(plan),
            Err(e) => PlanState::Failed(e),
        };
    }

    /// The pack goes into the game (when a GTA V game is open).
    pub(crate) fn choose_game(&mut self) {
        if self.game.is_some() {
            self.place = Place::Game;
        }
    }

    /// The pack goes into a folder; Next waits for the folder ([`Wizard::choose_folder`]).
    pub(crate) fn choose_folder_place(&mut self) {
        self.place = Place::Folder;
    }

    /// The pack goes into `folder`.
    pub(crate) fn choose_folder(&mut self, folder: PathBuf) {
        self.folder = Some(folder);
        self.place = Place::Folder;
    }

    /// The pack is saved as an OpenIV package.
    pub(crate) fn choose_package(&mut self) {
        self.place = Place::Package;
    }

    /// A field of the package details changed.
    pub(crate) fn edit_details(&mut self, field: &str, value: &str) {
        if self.details.edit(field, value) && field == "name" {
            self.details_named = true;
        }
    }

    pub(crate) fn to_game(&self) -> bool {
        self.place == Place::Game && self.game.is_some()
    }

    /// Where the pack goes, for the game or a folder; a package gets its path when it is saved
    /// (see [`Wizard::package_destination`]).
    pub(crate) fn destination(&self) -> Option<Destination> {
        match self.place {
            Place::Game => self.game.as_ref().map(|_| Destination::Game),
            Place::Folder => self.folder.clone().map(Destination::Folder),
            Place::Package => None,
        }
    }

    /// The package at `path`, with the details entered.
    pub(crate) fn package_destination(&self, path: PathBuf) -> Destination {
        Destination::Package { path, info: self.details.package_info() }
    }

    /// Whether the place is complete: a game without a pack of that name, a folder, or a package.
    pub(crate) fn place_ready(&self) -> bool {
        match self.place {
            Place::Game => self.destination().is_some() && self.name_problem != Some(NameProblem::Taken),
            Place::Folder => self.destination().is_some(),
            Place::Package => true,
        }
    }

    fn package(&self) -> bool {
        self.place == Place::Package
    }

    /// What to create.
    pub(crate) fn spec(&self) -> Spec {
        Spec {
            name: self.name.clone(),
            kind: self.kind,
            source: if self.kind.needs_source() { self.source.clone() } else { None },
            order: self.order,
            add_to_list: self.place != Place::Folder && self.add_to_list,
        }
    }

    /// Whether the current step is complete: Next (or Create on the summary) can be pressed.
    pub(crate) fn can_next(&self) -> bool {
        if self.running {
            return false;
        }
        let content_ready = !self.kind.needs_source() || matches!(self.plan, PlanState::Ready(_));
        // A name the game has already is fine for a folder or a package.
        let name_ok = matches!(self.name_problem, None | Some(NameProblem::Taken));
        let details_ok = !self.package() || self.details.problem().is_none();
        match self.step {
            Step::Name => name_ok,
            Step::Kind => true,
            Step::Content => content_ready,
            Step::Options => self.place_ready(),
            Step::Package => details_ok,
            Step::Summary => name_ok && content_ready && self.place_ready() && details_ok,
        }
    }

    /// Goes to the next step if the current one is complete.
    pub(crate) fn next(&mut self) -> bool {
        match self.step.next(self.kind, self.package()).filter(|_| self.can_next()) {
            Some(step) => {
                self.step = step;
                self.error.clear();
                true
            }
            None => false,
        }
    }

    pub(crate) fn back(&mut self) -> bool {
        match self.step.back(self.kind, self.package()).filter(|_| !self.running) {
            Some(step) => {
                self.step = step;
                self.error.clear();
                true
            }
            None => false,
        }
    }

    /// The `dlc.rpf` that will be written, if the destination is known.
    pub(crate) fn target(&self) -> Option<PathBuf> {
        let pack = Path::new(&self.name).join("dlc.rpf");
        match self.destination()? {
            Destination::Game => {
                let game = self.game.as_deref()?;
                Some(game.join(rage_mods::overlay::folder_name(game)).join(DLCPACKS).join(pack))
            }
            Destination::Folder(folder) => Some(folder.join(pack)),
            Destination::Package { path, .. } => Some(path),
        }
    }

    pub(crate) fn list_state(&self) -> ListState {
        match (self.place, self.add_to_list) {
            (Place::Package, true) => ListState::PackageAdds,
            (Place::Package, false) => ListState::PackageOff,
            _ if !self.to_game() => ListState::Outside,
            (_, true) => ListState::Added,
            (_, false) => ListState::Off,
        }
    }
}

/// What the dialog shows for `w`.
pub(crate) fn view(w: &Wizard) -> DlcPackView {
    let shown = Step::shown(w.kind, w.package());
    let number = shown.iter().position(|s| *s == w.step).map_or(1, |i| i + 1);
    let (plan_count, plan_files, plan_warnings, plan_error) = match &w.plan {
        PlanState::Ready(plan) => {
            let files: Vec<SharedString> = plan.files.iter().map(|(_, dest)| dest.as_str().into()).collect();
            (plan.file_count(), files, plan.warnings.join("\n"), String::new())
        }
        PlanState::Failed(e) => (0, Vec::new(), String::new(), e.clone()),
        PlanState::None | PlanState::Planning => (0, Vec::new(), String::new(), String::new()),
    };
    let display = |p: &Option<PathBuf>| p.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
    DlcPackView {
        step: w.step as i32,
        step_number: number as i32,
        step_count: shown.len() as i32,
        name_problem: w.name_problem.map_or(0, |p| p as i32),
        kind: Kind::ALL.iter().position(|k| *k == w.kind).unwrap_or(0) as i32,
        source: display(&w.source).into(),
        planning: w.plan == PlanState::Planning,
        plan_count: plan_count as i32,
        plan_files: ModelRc::new(VecModel::from(plan_files)),
        plan_warnings: plan_warnings.into(),
        plan_error: plan_error.into(),
        can_to_game: w.game.is_some(),
        place: if w.place == Place::Game && w.game.is_none() { Place::Folder as i32 } else { w.place as i32 },
        folder: display(&w.folder).into(),
        add_to_list: w.add_to_list,
        target: display(&w.target()).into(),
        list_state: w.list_state() as i32,
        details: w.details.view(),
        can_back: w.step.back(w.kind, w.package()).is_some(),
        can_next: w.can_next(),
        running: w.running,
        error: w.error.as_str().into(),
    }
}

/// The status line after a pack was created; `asked_list`: listing it in `dlclist.xml` was asked for.
pub(crate) fn created_message(name: &str, created: &CreatedPack, dest: &Destination, asked_list: bool) -> String {
    let (path, files, size) = (created.path.display(), created.files, human_size(created.bytes));
    let mut msg = match dest {
        Destination::Package { .. } => {
            format!("Created OpenIV package {path} with DLC pack {name} ({files} file(s), {size})")
        }
        _ => format!("Created DLC pack {name}: {path} ({files} file(s), {size})"),
    };
    msg.push_str(match (dest, created.listed, asked_list) {
        (Destination::Package { .. }, true, _) => "; installing it adds the pack to dlclist.xml",
        (Destination::Package { .. }, false, _) => "; installing it leaves dlclist.xml as it is",
        (Destination::Folder(_), ..) => " — outside the game folder, so it is not shown here",
        (Destination::Game, true, _) => "; added to dlclist.xml",
        (Destination::Game, false, true) => "; dlclist.xml already lists it",
        (Destination::Game, false, false) => "; not added to dlclist.xml, so the game does not load it yet",
    });
    if !created.warnings.is_empty() {
        msg.push_str(&format!(" — {} warning(s): {}", created.warnings.len(), created.warnings.join("; ")));
    }
    msg
}

thread_local! {
    /// The open wizard.
    static WIZARD: RefCell<Option<Wizard>> = const { RefCell::new(None) };
    /// The wizard's window, kept for the next time once it was opened.
    static WINDOW: RefCell<Option<DlcPackWindow>> = const { RefCell::new(None) };
}

/// Runs `f` on the open wizard; `None` when there is none.
fn with_wizard<R>(f: impl FnOnce(&mut Wizard) -> R) -> Option<R> {
    WIZARD.with(|w| w.borrow_mut().as_mut().map(f))
}

/// The wizard's window, if it was opened.
pub(crate) fn window() -> Option<DlcPackWindow> {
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

/// File → New DLC pack…: opens the wizard at its first step in its window,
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
            let Ok(win) = DlcPackWindow::new() else { return };
            wire(&win, ui);
            WINDOW.with(|w| *w.borrow_mut() = Some(win.clone_strong()));
            win
        }
    };
    WIZARD.with(|w| *w.borrow_mut() = Some(Wizard::new(game_dir())));
    win.set_name(SharedString::new());
    win.set_order(DEFAULT_ORDER as i32);
    win.set_theme_mode(ui.get_theme_mode());
    win.set_overlay_folder(ui.get_overlay_folder());
    win.set_mono_font(ui.get_mono_font());
    crate::accent::apply(&win);
    refresh();
    let _ = win.show();
}

fn wire(win: &DlcPackWindow, ui: &AppWindow) {
    let main = ui.as_weak();
    win.on_action(move |what, value| with_ui(&main, |ui| action(ui, &what, value)));
    win.on_name_edited(move |text| name_edited(&text));
    win.on_details_edited(move |field, text| details_edited(&field, &text));
    // Closing the window cancels, unless the pack is being created.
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

/// The name field changed.
pub(crate) fn name_edited(text: &str) {
    with_wizard(|w| w.set_name(text));
    refresh();
}

/// A button or choice of the wizard (see `DlcPackWindow` in `dlc_pack.slint`); `ui` is the main window.
pub(crate) fn action(ui: &AppWindow, what: &str, value: i32) {
    match what {
        "kind" => {
            if let Some(kind) = usize::try_from(value).ok().and_then(|i| Kind::ALL.get(i)) {
                with_wizard(|w| w.set_kind(*kind));
            }
        }
        "source" => pick_source(ui),
        "place" => {
            with_wizard(|w| match value {
                0 => w.choose_game(),
                1 => w.choose_folder_place(),
                _ => w.choose_package(),
            });
        }
        "folder" => pick_destination(ui),
        "icon" => oiv_create_ui::pick_icon(ui, |_, name, data| {
            with_wizard(|w| w.details.set_icon(name, data));
            refresh();
        }),
        "icon-remove" => {
            with_wizard(|w| w.details.remove_icon());
        }
        "list" => {
            with_wizard(|w| w.add_to_list = value != 0);
        }
        "order" => {
            with_wizard(|w| w.order = value.max(1) as u32);
        }
        "back" => {
            with_wizard(Wizard::back);
        }
        "next" => {
            if with_wizard(Wizard::next) == Some(true) {
                start_plan(ui);
            }
        }
        "create" => create(ui),
        "cancel" => {
            if with_wizard(|w| w.running) != Some(true) {
                close();
            }
            return;
        }
        _ => log::warn!("unknown DLC pack wizard action {what}"),
    }
    refresh();
}

/// Plans the content folder in the background (it may hold many files).
fn start_plan(ui: &AppWindow) {
    let Some((id, spec)) = with_wizard(Wizard::start_plan).flatten() else { return };
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let result = dlc_pack::plan(&spec).map_err(|e| format!("{e:#}"));
        let _ = weak.upgrade_in_event_loop(move |_| {
            with_wizard(|w| w.plan_done(id, result));
            refresh();
        });
    });
}

/// A field of the package details changed.
pub(crate) fn details_edited(field: &str, value: &str) {
    with_wizard(|w| w.edit_details(field, value));
    refresh();
}

/// A folder dialog in the background; `apply` gets the chosen folder on the UI thread.
pub(crate) fn pick_folder(ui: &AppWindow, title: &'static str, start: Option<PathBuf>, apply: fn(&AppWindow, PathBuf)) {
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let mut dialog = rfd::FileDialog::new().set_title(title);
        if let Some(dir) = &start {
            dialog = dialog.set_directory(dir);
        }
        if let Some(dir) = dialog.pick_folder() {
            let _ = weak.upgrade_in_event_loop(move |ui| apply(&ui, dir));
        }
    });
}

fn pick_source(ui: &AppWindow) {
    let start = with_wizard(|w| w.source.clone()).flatten().or_else(game_dir);
    pick_folder(ui, "Folder with the pack's files", start, |ui, dir| {
        with_wizard(|w| w.set_source(dir));
        start_plan(ui);
        refresh();
    });
}

fn pick_destination(ui: &AppWindow) {
    let start = with_wizard(|w| w.folder.clone()).flatten();
    pick_folder(ui, "Folder to save the DLC pack in", start, |_, dir| {
        with_wizard(|w| w.choose_folder(dir));
        refresh();
    });
}

/// Creates the pack: a package after asking where to save it, else at once.
fn create(ui: &AppWindow) {
    let ready = with_wizard(|w| (w.step == Step::Summary && w.can_next()).then(|| (w.package(), w.name.clone())));
    match ready.flatten() {
        Some((true, name)) => {
            oiv_create_ui::pick_package_path(ui, oiv_create_ui::package_file_name(&name), |ui, path| {
                if let Some(dest) = with_wizard(|w| w.package_destination(path)) {
                    start_create(ui, dest);
                }
            })
        }
        Some((false, _)) => {
            if let Some(dest) = with_wizard(|w| w.destination()).flatten() {
                start_create(ui, dest);
            }
        }
        None => {}
    }
}

/// Creates the pack at `dest` in the background.
fn start_create(ui: &AppWindow, dest: Destination) {
    let ready = with_wizard(|w| {
        if w.step != Step::Summary || !w.can_next() {
            return None;
        }
        w.running = true;
        w.error.clear();
        Some(w.spec())
    });
    let Some(spec) = ready.flatten() else { return };
    refresh();
    let (game, keys) = with_app(|a| (a.game_dir.clone(), a.keys.clone()));
    set_busy(ui, true, format!("Creating DLC pack {}…", spec.name));
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let result = dlc_pack::create(game.as_deref(), keys, &spec, &dest);
        let _ = weak.upgrade_in_event_loop(move |ui| {
            set_busy(&ui, false, String::new());
            finish(&ui, &spec, &dest, result);
        });
    });
}

/// After creating: closes the wizard and shows a pack in the game in the list,
/// or shows the error in the wizard.
pub(crate) fn finish(ui: &AppWindow, spec: &Spec, dest: &Destination, result: anyhow::Result<CreatedPack>) {
    match result {
        Ok(created) => {
            close();
            match dest {
                Destination::Game => new_archive_ui::show_in_list(ui, &format!("{DLCPACKS}/{}/dlc.rpf", spec.name)),
                Destination::Package { info, .. } => oiv_create_ui::remember_author(&info.author),
                Destination::Folder(_) => {}
            }
            ui.set_status(created_message(&spec.name, &created, dest, spec.add_to_list).into());
        }
        Err(e) => {
            log::error!("Creating DLC pack {} failed: {e:#}", spec.name);
            with_wizard(|w| {
                w.running = false;
                w.error = format!("Creating the pack failed: {e:#}");
            });
            refresh();
        }
    }
}

#[cfg(test)]
mod tests;
