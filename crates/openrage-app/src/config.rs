//! Persisted user settings shared by CLI and GUI
//! (`<config dir>/openrage/settings.conf`, `key=value` lines).

use std::fmt::Display;
use std::fs::{self, TryLockError};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};

#[derive(Default, Clone)]
pub struct Config {
    /// The game opened last.
    pub game_dir: Option<PathBuf>,
    /// Every game set up so far (GTA V, RDR2, …), to switch between them.
    pub games: Vec<PathBuf>,
    /// The game to open at start without asking (`None`: ask when there are several).
    pub default_game: Option<PathBuf>,
    /// Key blob used during setup, remembered so keys can be re-derived after game updates.
    pub magic_path: Option<PathBuf>,
    /// GUI color scheme: `system`, `light` or `dark`.
    pub theme: Option<String>,
    /// GUI language: `en`, `de`, `es`, or unset for the system language.
    pub ui_language: Option<String>,
    /// GUI accent color: `system`, `orange` or `#rrggbb`.
    pub accent: Option<String>,
    /// Show the change history in its own window (default) instead of the file list.
    pub history_window: Option<bool>,
    /// Texture dictionaries and audio containers open in a window of their own (unset: yes)
    /// instead of only in the preview and the file list.
    pub own_windows: Option<bool>,
    /// The audio player's options: play the first track when a container opens (unset: yes),
    /// go on with the next track (unset: no), and show the tracks' name hashes (unset: no).
    pub track_autoplay: Option<bool>,
    pub track_next: Option<bool>,
    pub track_hash: Option<bool>,
    /// The info and preview pane beside the file list is shown (unset: yes).
    pub preview_pane: Option<bool>,
    /// Whether the 3D viewer shows the floor grid and the axes (default: yes).
    pub viewer_grid: Option<bool>,
    /// The 3D viewer's shading (0 standard, 1 studio, 2 unlit, 3 clay, 4 normals, 5 UV) and
    /// background (0 studio, 1 dark, 2 light, 3 sky, 4 checkerboard).
    pub viewer_shading: Option<u32>,
    pub viewer_background: Option<u32>,
    /// Whether the 3D viewer shows its details panel (F2) (default: no).
    pub viewer_details: Option<bool>,
    /// GUI text size in percent (100 = normal).
    pub text_size: Option<u32>,
    /// GUI file list view: `list`, `icons` or `large-icons`.
    pub file_view: Option<String>,
    /// GUI file icons: `colour` (default) or `line`.
    pub icon_style: Option<String>,
    /// GUI: no animations (pages, panels and dialogs appear at once; default: animated).
    pub reduce_motion: Option<bool>,
    /// GUI file list groups: `type` (default), `category` or `none`.
    pub group_by: Option<String>,
    /// The places the user saved (see `crate::favourites`).
    pub favourites: Vec<crate::favourites::Favourite>,
    /// Enabled plugins with the permissions the user granted them:
    /// `(id, "perm+perm")` (see `crate::plugins`).
    pub plugins: Vec<(String, String)>,
    /// Games whose changes are written into the game folder itself instead of
    /// the overlay folder (see `crate::install::WriteTarget`).
    pub write_in_game: Vec<PathBuf>,
    /// Whether a game file is copied once before it is changed in place (default: yes). The copy
    /// can be as large as the archive; without it only the journal's undo restores the file.
    pub keep_originals: Option<bool>,
    /// Linux: open the window on X11 in a Wayland session, where files dropped from other
    /// applications arrive (default: no, the window is opened on Wayland).
    pub x11_for_drops: Option<bool>,
    /// Whether the hint that Wayland takes no file drops was dismissed.
    pub drop_hint_off: Option<bool>,
    /// Whether the navigation bar on the left is folded to its icons (default: no).
    pub nav_collapsed: Option<bool>,
    /// Games whose hint "ASI mods will not load under Proton" was dismissed.
    pub asi_hint_off: Vec<PathBuf>,
    /// Games whose hint about a mods folder that is not loaded was dismissed.
    pub mod_loader_hint_off: Vec<PathBuf>,
    /// A list of paths for naming GTA VI's archive entries (see `crate::gta6::names`).
    pub gta6_names: Option<PathBuf>,
    /// Whether the user was asked to download a GTA VI name list (asked once).
    pub gta6_names_asked: Option<bool>,
    /// Ask GitHub for a new version at start, at most once a day (default: yes).
    pub update_check: Option<bool>,
    /// Offer pre-releases (betas, release candidates) as updates too (default: no).
    pub update_prereleases: Option<bool>,
    /// The release whose notice the user closed: not shown again at start (`v0.8.0`).
    pub update_skip: Option<String>,
    /// How much the explorer writes to its log: `off`, `error`, `warn`, `info` (the default),
    /// `debug` or `trace`.
    pub log_level: Option<String>,
    /// The guided tours (one per view) already shown or skipped, by their id, e.g. `files`.
    pub tours_seen: Vec<String>,
    /// No tour starts on its own any more (default: no); Help still starts them.
    pub tours_off: Option<bool>,
    /// Whether the asset explorer may download the preview picture pack of a
    /// game (`gta5`): asked once per game; with yes, newer packs come by themselves.
    pub thumb_packs: Vec<(String, bool)>,
    /// The settings as this copy last read or wrote them: what [`Config::save_merged`] compares with to
    /// tell what this copy changed. Not a setting. Public only so that `..Config::default()` works elsewhere.
    #[doc(hidden)]
    pub base: Base,
}

/// See [`Config::base`].
#[derive(Default, Clone)]
pub struct Base {
    /// The settings as last read or written. `None` for a copy that never saw the file: the defaults are its
    /// base then.
    seen: Option<Box<Config>>,
    /// The fields the user chose since (see [`choose!`](crate::choose)).
    chosen: Vec<&'static str>,
    /// The list items the user set or removed since (see [`choose_item!`](crate::choose_item)): of this, only
    /// the lists are used, and of their items only the keys.
    items: Option<Box<Config>>,
}

/// Sets a field of a [`Config`] as the user's choice: `choose!(cfg, theme = Some(value))`. The next save writes
/// it even when this copy had that value already, since another process may have changed the file since. Of a
/// list, the whole list of this copy then wins, so use it only where that is meant.
#[macro_export]
macro_rules! choose {
    ($cfg:expr, $field:ident = $value:expr) => {{
        // Taken first: it may read from the settings it goes into.
        let value = $value;
        // The assignment makes a wrong field name a compile error.
        $cfg.$field = value;
        $cfg.mark_chosen(stringify!($field));
    }};
}

/// Marks one item of a list as the user's choice, after or before the list is changed:
/// `choose_item!(cfg, write_in_game, game)`. The next save then has that item as this copy has it (there with
/// this value, or gone), even when this copy sees no change of its own, since another process may have changed
/// the file since. Only the key of `item` counts; the other items are merged as usual.
#[macro_export]
macro_rules! choose_item {
    ($cfg:expr, $list:ident, $item:expr) => {{
        // Taken first: it may read from the settings it goes into.
        let item = $item;
        // The push makes a wrong field name, or one that is no list, a compile error.
        $cfg.marked_items().$list.push(item);
    }};
}

/// The settings a save took from the file into the copy that saved (see [`Config::save_merged`]), by field
/// name, so that whoever shows them can show them anew.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Taken(pub Vec<&'static str>);

impl Taken {
    pub fn has(&self, field: &str) -> bool {
        self.0.contains(&field)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

fn dir() -> Option<PathBuf> {
    crate::paths::config_dir()
}

/// How long a save waits for another one to finish.
const LOCK_WAIT: Duration = Duration::from_secs(2);

/// How often a save merges again because the file changed under it, before it writes anyway.
const SAVE_ATTEMPTS: u32 = 4;

/// Keeps other saves out until the returned file is dropped, so that nothing is written between reading the
/// settings and replacing them. `None` when the lock cannot be taken in `wait` (a stuck process, a file system
/// without locks): the save then goes on without it, since losing the user's change for good is worse than
/// the small chance of two writes at once.
fn lock(dir: &Path, wait: Duration) -> Option<fs::File> {
    // The file stays on disk: removing it would let two processes lock two different files.
    let file =
        fs::OpenOptions::new().create(true).write(true).truncate(false).open(dir.join("settings.conf.lock")).ok()?;
    let start = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Some(file),
            Err(TryLockError::WouldBlock) if start.elapsed() < wait => std::thread::sleep(Duration::from_millis(5)),
            Err(e) => {
                eprintln!("warning: saving the settings without a lock: {e}");
                return None;
            }
        }
    }
}

/// Merges a list item by item. `key` says which items are the same one. An item this copy added, removed or
/// changed since `base`, or one in `marked`, is as this copy has it; every other one is as the file has it. The order is the file's,
/// with this copy's additions at the end, unless this copy reordered the list.
fn merge_list<T: Clone + PartialEq, K: PartialEq>(
    base: &[T],
    mine: &[T],
    theirs: Vec<T>,
    marked: &[T],
    key: impl Fn(&T) -> K,
) -> Vec<T> {
    if mine == base && marked.is_empty() {
        return theirs;
    }
    // An unchanged file: exactly this copy's list, order included.
    if theirs == base {
        return mine.to_vec();
    }
    let find = |list: &[T], k: &K| list.iter().find(|item| key(item) == *k).cloned();
    // The keys both have, in the order of `list`.
    let common = |list: &[T], other: &[T]| {
        list.iter().map(&key).filter(|k| other.iter().any(|item| key(item) == *k)).collect::<Vec<_>>()
    };
    let reordered = common(mine, base) != common(base, mine);
    let (first, second) = if reordered { (mine, theirs.as_slice()) } else { (theirs.as_slice(), mine) };
    let mut out: Vec<T> = Vec::new();
    for item in first.iter().chain(second) {
        let k = key(item);
        if find(&out, &k).is_some() {
            continue;
        }
        let own = find(mine, &k);
        let unchanged = own == find(base, &k) && find(marked, &k).is_none();
        let kept = if unchanged { find(&theirs, &k) } else { own };
        out.extend(kept);
    }
    out
}

impl Config {
    /// What the user said about downloading the picture pack of `game`, if asked.
    pub fn thumb_pack(&self, game: &str) -> Option<bool> {
        self.thumb_packs.iter().find(|(g, _)| g == game).map(|(_, on)| *on)
    }

    /// Remembers the user's answer whether the picture pack of `game` may be downloaded.
    pub fn set_thumb_pack(&mut self, game: &str, on: bool) {
        self.put_thumb_pack(game, on);
        crate::choose_item!(self, thumb_packs, (game.to_owned(), on));
    }

    fn put_thumb_pack(&mut self, game: &str, on: bool) {
        match self.thumb_packs.iter_mut().find(|(g, _)| g == game) {
            Some(entry) => entry.1 = on,
            None => self.thumb_packs.push((game.to_owned(), on)),
        }
    }

    pub fn load() -> Self {
        dir().map(|dir| Self::load_from(&dir)).unwrap_or_default()
    }

    /// [`Config::load`] from the settings folder `dir`. A file that cannot be read gives the defaults
    /// here; saving then refuses to overwrite it.
    fn load_from(dir: &Path) -> Self {
        let mut cfg = Self::read(dir).ok().flatten().unwrap_or_default();
        cfg.remember_base();
        cfg
    }

    /// The settings in the folder `dir`; `None` when there is no file, an error when it cannot be read.
    fn read(dir: &Path) -> Result<Option<Self>> {
        Ok(read_text(dir)?.map(|text| Self::parse(&text)))
    }

    fn remember_base(&mut self) {
        // Emptied first, so that the snapshots do not nest.
        self.base = Base::default();
        self.base.seen = Some(Box::new(self.clone()));
    }

    /// Settings from the text of `settings.conf`.
    fn parse(text: &str) -> Self {
        let mut cfg = Self::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            // Unknown keys are skipped; a key that holds a list (`game`, `plugin`, …) adds to it.
            if let Some((_, set)) = KEYS.iter().find(|(key, _)| *key == k.trim()) {
                set(&mut cfg, v.trim());
            }
        }
        // Older settings knew a game only as `game_dir`: keep it in the list,
        // or opening another game would forget it.
        if let Some(dir) = cfg.game_dir.clone() {
            cfg.remember_game(&dir);
        }
        cfg
    }

    /// [`Config::save_merged`] for callers that show nothing of what was taken over.
    pub fn save(&mut self) -> Result<()> {
        self.save_merged().map(|_| ())
    }

    /// Saves what this copy changed, on top of the file as it is now: another process (the command line, a
    /// second window) may have written it since this copy was loaded. A setting this copy changed or the user
    /// chose (see [`choose!`](crate::choose)) wins; every other one is taken from the file, into this copy too.
    /// Lists are merged item by item. A file that cannot be read is left alone. A lock keeps other saves out
    /// meanwhile. Returns what was taken over.
    pub fn save_merged(&mut self) -> Result<Taken> {
        self.save_merged_to(&dir().context("no per-user config directory available")?)
    }

    fn save_merged_to(&mut self, dir: &Path) -> Result<Taken> {
        self.save_merged_checking(dir, &mut || {})
    }

    /// Writers that do not take the lock (an older OpenRAGE, a text editor) may write while we merge, so the
    /// file is read again right before the rename and merged anew if it changed. What such a writer can still
    /// lose: a write between that last look and the rename, or one after [`SAVE_ATTEMPTS`] changes in a row.
    /// `before_check` runs ahead of each look; tests write there.
    fn save_merged_checking(&mut self, dir: &Path, before_check: &mut dyn FnMut()) -> Result<Taken> {
        fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        let _lock = lock(dir, LOCK_WAIT);
        let mut seen = read_text(dir)?;
        let mut attempt = 1;
        loop {
            let (mut merged, taken) = self.merged_with(seen.as_deref());
            // Written and synced first: that is the slow part, and it must not widen the window after the look.
            let staged = Staged::write(dir, &merged.to_text())?;
            before_check();
            let now = read_text(dir)?;
            if now == seen || attempt == SAVE_ATTEMPTS {
                staged.commit()?;
                merged.remember_base();
                *self = merged;
                return Ok(taken);
            }
            seen = now;
            attempt += 1;
        }
    }

    /// A copy of this one with the file's text merged in. A copy, so that a failed write does not leave the
    /// file's values here, where the next try would count them as changes of our own.
    fn merged_with(&self, on_disk: Option<&str>) -> (Self, Taken) {
        let mut merged = self.clone();
        // With no file there is nothing to merge: everything here is written.
        let taken = on_disk.map(|text| merged.merge(Self::parse(text))).unwrap_or_default();
        (merged, taken)
    }

    /// Remembers that the user chose `field`; use [`choose!`](crate::choose).
    #[doc(hidden)]
    pub fn mark_chosen(&mut self, field: &'static str) {
        if !self.base.chosen.contains(&field) {
            self.base.chosen.push(field);
        }
    }

    /// Where [`choose_item!`](crate::choose_item) notes its items.
    #[doc(hidden)]
    pub fn marked_items(&mut self) -> &mut Config {
        self.base.items.get_or_insert_default()
    }

    /// Sets the open game as the user's choice.
    pub fn choose_game(&mut self, dir: PathBuf) {
        self.remember_game(&dir);
        crate::choose_item!(self, games, dir.clone());
        crate::choose!(self, game_dir = Some(dir));
    }

    /// Takes from `on_disk` every setting that this copy has not changed since its base and the user has not
    /// chosen; of a list, every item it has neither changed nor marked. Returns the settings whose value here changed.
    fn merge(&mut self, on_disk: Self) -> Taken {
        let chosen = std::mem::take(&mut self.base.chosen);
        let base = self.base.seen.take().map_or_else(Self::default, |base| *base);
        let marked = self.base.items.take().map_or_else(Self::default, |items| *items);
        let mut taken = Taken::default();
        // No `..` in the pattern: a new field does not compile until it is listed here.
        macro_rules! merge {
            (values: $($value:ident),*; lists: $($list:ident by $key:expr),* $(,)?) => {{
                let Self { $($value,)* $($list,)* base: _ } = on_disk;
                $(if !chosen.contains(&stringify!($value)) && self.$value == base.$value && self.$value != $value {
                    self.$value = $value;
                    taken.0.push(stringify!($value));
                })*
                $(
                    let list = if chosen.contains(&stringify!($list)) {
                        self.$list.clone()
                    } else {
                        merge_list(&base.$list, &self.$list, $list, &marked.$list, $key)
                    };
                    if self.$list != list {
                        self.$list = list;
                        taken.0.push(stringify!($list));
                    }
                )*
            }};
        }
        merge!(
            values:
                game_dir,
                default_game,
                magic_path,
                theme,
                ui_language,
                accent,
                history_window,
                own_windows,
                track_autoplay,
                track_next,
                track_hash,
                preview_pane,
                viewer_grid,
                viewer_shading,
                viewer_background,
                viewer_details,
                text_size,
                file_view,
                icon_style,
                reduce_motion,
                group_by,
                keep_originals,
                x11_for_drops,
                drop_hint_off,
                nav_collapsed,
                gta6_names,
                gta6_names_asked,
                update_check,
                update_prereleases,
                update_skip,
                log_level,
                tours_off;
            lists:
                games by PathBuf::clone,
                // A favourite is its place, as `favourites::add` tells them apart.
                favourites by |f: &crate::favourites::Favourite| {
                    (f.game.clone(), f.path.to_ascii_lowercase(), f.file.to_ascii_lowercase())
                },
                plugins by |p: &(String, String)| p.0.clone(),
                write_in_game by PathBuf::clone,
                asi_hint_off by PathBuf::clone,
                mod_loader_hint_off by PathBuf::clone,
                tours_seen by String::clone,
                thumb_packs by |p: &(String, bool)| p.0.clone(),
        );
        taken
    }

    /// Replaces `settings.conf` with these settings, without a lock or a merge.
    #[cfg(test)]
    fn save_to(&self, dir: &Path) -> Result<()> {
        fs::create_dir_all(dir)?;
        Staged::write(dir, &self.to_text())?.commit()
    }

    /// The text of `settings.conf`: one `key=value` line per setting, in a fixed order.
    fn to_text(&self) -> String {
        let mut text = String::new();
        opt_line(&mut text, "game_dir", self.game_dir.as_deref().map(Path::display));
        path_lines(&mut text, "game", &self.games);
        opt_line(&mut text, "default_game", self.default_game.as_deref().map(Path::display));
        opt_line(&mut text, "magic_path", self.magic_path.as_deref().map(Path::display));
        opt_line(&mut text, "theme", self.theme.as_deref());
        opt_line(&mut text, "ui_language", self.ui_language.as_deref());
        opt_line(&mut text, "accent", self.accent.as_deref());
        opt_line(&mut text, "history_window", self.history_window);
        opt_line(&mut text, "own_windows", self.own_windows);
        opt_line(&mut text, "track_autoplay", self.track_autoplay);
        opt_line(&mut text, "track_next", self.track_next);
        opt_line(&mut text, "track_hash", self.track_hash);
        opt_line(&mut text, "preview_pane", self.preview_pane);
        opt_line(&mut text, "viewer_grid", self.viewer_grid);
        opt_line(&mut text, "viewer_shading", self.viewer_shading);
        opt_line(&mut text, "viewer_background", self.viewer_background);
        opt_line(&mut text, "viewer_details", self.viewer_details);
        opt_line(&mut text, "text_size", self.text_size);
        opt_line(&mut text, "file_view", self.file_view.as_deref());
        opt_line(&mut text, "icon_style", self.icon_style.as_deref());
        opt_line(&mut text, "reduce_motion", self.reduce_motion);
        opt_line(&mut text, "group_by", self.group_by.as_deref());
        opt_line(&mut text, "keep_originals", self.keep_originals);
        opt_line(&mut text, "x11_for_drops", self.x11_for_drops);
        opt_line(&mut text, "drop_hint_off", self.drop_hint_off);
        opt_line(&mut text, "nav_collapsed", self.nav_collapsed);
        opt_line(&mut text, "gta6_names", self.gta6_names.as_deref().map(Path::display));
        opt_line(&mut text, "gta6_names_asked", self.gta6_names_asked);
        path_lines(&mut text, "write_in_game", &self.write_in_game);
        path_lines(&mut text, "asi_hint_off", &self.asi_hint_off);
        path_lines(&mut text, "mod_loader_hint_off", &self.mod_loader_hint_off);
        opt_line(&mut text, "update_check", self.update_check);
        opt_line(&mut text, "update_prereleases", self.update_prereleases);
        opt_line(&mut text, "update_skip", self.update_skip.as_deref());
        opt_line(&mut text, "log_level", self.log_level.as_deref());
        opt_line(&mut text, "tours_off", self.tours_off);
        for id in &self.tours_seen {
            text.push_str(&format!("tour_seen={id}\n"));
        }
        for favourite in &self.favourites {
            text.push_str(&format!("favourite={}\n", favourite.to_value()));
        }
        for (id, grants) in &self.plugins {
            text.push_str(&format!("plugin={id}:{grants}\n"));
        }
        for (game, on) in &self.thumb_packs {
            text.push_str(&format!("thumb_pack={game}:{}\n", if *on { "on" } else { "off" }));
        }
        text
    }
}

/// The text of the settings file in `dir`; `None` when there is none.
fn read_text(dir: &Path) -> Result<Option<String>> {
    // `cli.conf` is the pre-GUI name of this file.
    for name in ["settings.conf", "cli.conf"] {
        let path = dir.join(name);
        match fs::read_to_string(&path) {
            Ok(text) => return Ok(Some(text)),
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
        }
    }
    Ok(None)
}

/// A temporary file beside `settings.conf`, renamed over it by [`Staged::commit`], so that a failure or a
/// reader in between never sees half a file. Removed when it is dropped without that.
struct Staged {
    tmp: PathBuf,
    path: PathBuf,
    moved: bool,
}

impl Staged {
    fn write(dir: &Path, text: &str) -> Result<Self> {
        let path = dir.join("settings.conf");
        // A linked settings file stays a link: the file behind it is the one replaced.
        let path = fs::canonicalize(&path).unwrap_or(path);
        // The process id keeps the CLI and the GUI from writing into each other's temporary file.
        let mut tmp = path.clone().into_os_string();
        tmp.push(format!(".{}.part", std::process::id()));
        let staged = Self { tmp: PathBuf::from(tmp), path, moved: false };
        write_synced(&staged.tmp, text).with_context(|| format!("writing {}", staged.path.display()))?;
        Ok(staged)
    }

    fn commit(mut self) -> Result<()> {
        fs::rename(&self.tmp, &self.path).with_context(|| format!("writing {}", self.path.display()))?;
        self.moved = true;
        Ok(())
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        if !self.moved {
            let _ = fs::remove_file(&self.tmp);
        }
    }
}

fn write_synced(path: &Path, text: &str) -> std::io::Result<()> {
    let mut file = fs::File::create(path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

/// How the value of a key in `settings.conf` (trimmed) is taken into the settings.
type Setter = fn(&mut Config, &str);

/// The keys of `settings.conf`. Flags are on only when the value is `true`.
const KEYS: &[(&str, Setter)] = &[
    ("game_dir", |c, v| c.game_dir = Some(PathBuf::from(v))),
    ("game", |c, v| c.games.push(PathBuf::from(v))),
    ("default_game", |c, v| c.default_game = Some(PathBuf::from(v))),
    ("magic_path", |c, v| c.magic_path = Some(PathBuf::from(v))),
    ("theme", |c, v| c.theme = Some(v.to_owned())),
    ("ui_language", |c, v| c.ui_language = Some(v.to_owned())),
    ("accent", |c, v| c.accent = Some(v.to_owned())),
    ("history_window", |c, v| c.history_window = Some(v == "true")),
    ("own_windows", |c, v| c.own_windows = Some(v == "true")),
    ("track_autoplay", |c, v| c.track_autoplay = Some(v == "true")),
    ("track_next", |c, v| c.track_next = Some(v == "true")),
    ("track_hash", |c, v| c.track_hash = Some(v == "true")),
    ("preview_pane", |c, v| c.preview_pane = Some(v == "true")),
    ("viewer_grid", |c, v| c.viewer_grid = Some(v == "true")),
    ("viewer_shading", |c, v| c.viewer_shading = v.parse().ok()),
    ("viewer_background", |c, v| c.viewer_background = v.parse().ok()),
    ("viewer_details", |c, v| c.viewer_details = Some(v == "true")),
    ("text_size", |c, v| c.text_size = v.parse().ok()),
    ("file_view", |c, v| c.file_view = Some(v.to_owned())),
    ("icon_style", |c, v| c.icon_style = Some(v.to_owned())),
    ("reduce_motion", |c, v| c.reduce_motion = Some(v == "true")),
    ("group_by", |c, v| c.group_by = Some(v.to_owned())),
    ("write_in_game", |c, v| c.write_in_game.push(PathBuf::from(v))),
    ("keep_originals", |c, v| c.keep_originals = Some(v == "true")),
    ("x11_for_drops", |c, v| c.x11_for_drops = Some(v == "true")),
    ("drop_hint_off", |c, v| c.drop_hint_off = Some(v == "true")),
    ("nav_collapsed", |c, v| c.nav_collapsed = Some(v == "true")),
    ("asi_hint_off", |c, v| c.asi_hint_off.push(PathBuf::from(v))),
    ("mod_loader_hint_off", |c, v| c.mod_loader_hint_off.push(PathBuf::from(v))),
    ("gta6_names", |c, v| c.gta6_names = Some(PathBuf::from(v))),
    ("gta6_names_asked", |c, v| c.gta6_names_asked = Some(v == "true")),
    ("update_check", |c, v| c.update_check = Some(v == "true")),
    ("update_prereleases", |c, v| c.update_prereleases = Some(v == "true")),
    ("update_skip", |c, v| c.update_skip = Some(v.to_owned())),
    ("log_level", |c, v| c.log_level = Some(v.to_owned())),
    ("tours_off", |c, v| c.tours_off = Some(v == "true")),
    ("tour_seen", |c, v| c.tours_seen.push(v.to_owned())),
    ("favourite", |c, v| c.favourites.extend(crate::favourites::Favourite::parse(v))),
    ("thumb_pack", |c, v| {
        let (game, on) = v.split_once(':').unwrap_or((v, ""));
        c.put_thumb_pack(game, on == "on");
    }),
    ("plugin", |c, v| {
        let (id, grants) = v.split_once(':').unwrap_or((v, ""));
        c.plugins.push((id.trim().to_owned(), grants.trim().to_owned()));
    }),
];

/// Appends `key=value` when the setting is set.
fn opt_line(text: &mut String, key: &str, value: Option<impl Display>) {
    if let Some(v) = value {
        text.push_str(&format!("{key}={v}\n"));
    }
}

/// Appends one `key=path` line per path.
fn path_lines(text: &mut String, key: &str, paths: &[PathBuf]) {
    for p in paths {
        text.push_str(&format!("{key}={}\n", p.display()));
    }
}

impl Config {
    /// Adds a game to the list of games set up (once).
    pub fn remember_game(&mut self, dir: &std::path::Path) {
        if !self.games.iter().any(|g| g == dir) {
            self.games.push(dir.to_path_buf());
        }
    }

    /// The games set up so far, including the one opened last (older settings
    /// only had that), without duplicates.
    pub fn known_games(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = Vec::new();
        for g in self.game_dir.iter().chain(&self.games) {
            if !out.contains(g) {
                out.push(g.clone());
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_settings_keep_their_game() {
        // Before the game list, the open game was only `game_dir`.
        let cfg = Config::parse("game_dir=/games/GTA V\ngame=/games/RDR2\n");
        assert_eq!(cfg.games, vec![PathBuf::from("/games/RDR2"), PathBuf::from("/games/GTA V")]);
        let mut switched = cfg.clone();
        switched.game_dir = Some(PathBuf::from("/games/RDR2"));
        assert!(switched.known_games().contains(&PathBuf::from("/games/GTA V")), "switching keeps GTA V");
    }

    #[test]
    fn every_setting_is_read() {
        let cfg = Config::parse(
            "game_dir=/g/one\ngame=/g/two\ndefault_game=/g/two\nmagic_path=/k/magic.dat\ntheme=dark\nui_language=de\naccent=#ff8800\n\
             history_window=true\nown_windows=false\ntrack_autoplay=false\ntrack_next=true\ntrack_hash=true\npreview_pane=false\ntext_size=125\nfile_view=icons\nicon_style=line\nreduce_motion=true\ngroup_by=category\nwrite_in_game=/g/one\nasi_hint_off=/g/two\nmod_loader_hint_off=/g/one\nkeep_originals=false\nviewer_grid=false\nviewer_shading=3\nviewer_background=2\nviewer_details=true\nx11_for_drops=true\ndrop_hint_off=true\ngta6_names=/n/list.txt\ngta6_names_asked=true\n\
             update_check=false\nupdate_prereleases=true\nupdate_skip=v0.8.0\nlog_level=debug\n\
             plugin=strings:read-game+write-mods\nplugin=bare\nthumb_pack=gta5:on\nthumb_pack=rdr2:off\nunknown=1\nno equals sign\n",
        );
        assert_eq!(cfg.game_dir.as_deref(), Some(std::path::Path::new("/g/one")));
        assert_eq!(cfg.games, [PathBuf::from("/g/two"), PathBuf::from("/g/one")]);
        assert_eq!(cfg.default_game.as_deref(), Some(std::path::Path::new("/g/two")));
        assert_eq!(cfg.magic_path.as_deref(), Some(std::path::Path::new("/k/magic.dat")));
        assert_eq!((cfg.theme.as_deref(), cfg.accent.as_deref()), (Some("dark"), Some("#ff8800")));
        assert_eq!(
            (cfg.history_window, cfg.text_size, cfg.file_view.as_deref()),
            (Some(true), Some(125), Some("icons"))
        );
        assert_eq!(cfg.ui_language.as_deref(), Some("de"));
        assert_eq!(cfg.preview_pane, Some(false));
        assert_eq!(cfg.own_windows, Some(false));
        assert_eq!((cfg.track_autoplay, cfg.track_next, cfg.track_hash), (Some(false), Some(true), Some(true)));
        assert_eq!(cfg.icon_style.as_deref(), Some("line"));
        assert_eq!(cfg.reduce_motion, Some(true));
        assert_eq!(cfg.group_by.as_deref(), Some("category"));
        assert_eq!(cfg.write_in_game, [PathBuf::from("/g/one")]);
        assert_eq!(cfg.keep_originals, Some(false));
        assert_eq!(cfg.viewer_grid, Some(false));
        assert_eq!((cfg.viewer_shading, cfg.viewer_background), (Some(3), Some(2)));
        assert_eq!(cfg.viewer_details, Some(true));
        assert_eq!(cfg.x11_for_drops, Some(true));
        assert_eq!(cfg.drop_hint_off, Some(true));
        assert_eq!(cfg.asi_hint_off, [PathBuf::from("/g/two")]);
        assert_eq!(cfg.mod_loader_hint_off, [PathBuf::from("/g/one")]);
        assert_eq!(cfg.gta6_names.as_deref(), Some(std::path::Path::new("/n/list.txt")));
        assert_eq!(cfg.gta6_names_asked, Some(true));
        assert_eq!((cfg.update_check, cfg.update_prereleases), (Some(false), Some(true)));
        assert_eq!(cfg.update_skip.as_deref(), Some("v0.8.0"));
        assert_eq!(cfg.log_level.as_deref(), Some("debug"));
        assert_eq!(
            cfg.plugins,
            [("strings".to_owned(), "read-game+write-mods".to_owned()), ("bare".to_owned(), String::new())]
        );
        assert_eq!(
            (cfg.thumb_pack("gta5"), cfg.thumb_pack("rdr2"), cfg.thumb_pack("gta4")),
            (Some(true), Some(false), None)
        );
    }

    #[test]
    fn a_picture_pack_answer_replaces_the_one_before() {
        let mut cfg = Config::parse("thumb_pack=gta5:off\nthumb_pack=gta5:on\n");
        assert_eq!(cfg.thumb_packs, [("gta5".to_owned(), true)]);
        cfg.set_thumb_pack("gta5", false);
        cfg.set_thumb_pack("rdr2", true);
        assert_eq!(cfg.to_text(), "thumb_pack=gta5:off\nthumb_pack=rdr2:on\n");
    }

    #[test]
    fn values_are_trimmed_and_bad_numbers_are_ignored() {
        let cfg = Config::parse("  theme  =  light  \ntext_size=big\nhistory_window=yes\nplugin= a : b \n");
        assert_eq!(cfg.theme.as_deref(), Some("light"));
        assert_eq!(cfg.text_size, None);
        assert_eq!(cfg.history_window, Some(false), "only `true` is true");
        assert_eq!(cfg.plugins, [("a".to_owned(), "b".to_owned())]);
    }

    #[test]
    fn settings_are_written_in_a_fixed_order_and_read_back() {
        let text = "game_dir=/g/one\ngame=/g/two\ngame=/g/one\ndefault_game=/g/two\nmagic_path=/k/magic.dat\n\
                    theme=dark\nui_language=de\naccent=#ff8800\nhistory_window=true\nown_windows=false\ntrack_autoplay=false\ntrack_next=true\n\
                    track_hash=true\npreview_pane=false\nviewer_grid=false\ntext_size=125\n\
                    file_view=icons\nicon_style=line\nreduce_motion=true\ngroup_by=category\nkeep_originals=false\nx11_for_drops=true\ndrop_hint_off=true\ngta6_names=/n/list.txt\ngta6_names_asked=true\nwrite_in_game=/g/one\n\
                    write_in_game=/g/two\nasi_hint_off=/g/two\nmod_loader_hint_off=/g/one\nupdate_check=false\n\
                    update_prereleases=true\nupdate_skip=v0.8.0\nlog_level=debug\nfavourite=/g/one\tCars\tVehicles\tx64e.rpf/levels\nfavourite=/g/one\t\tGTA V\n\
                    plugin=strings:read-game+write-mods\nplugin=bare:\nthumb_pack=gta5:on\nthumb_pack=rdr2:off\n";
        assert_eq!(Config::parse(text).to_text(), text);
        let favourites = Config::parse(text).favourites;
        assert_eq!((favourites.len(), favourites[0].name.as_str(), favourites[1].path.as_str()), (2, "Vehicles", ""));
        assert_eq!(Config::default().to_text(), "");
    }

    #[test]
    fn the_tours_seen_and_turned_off_are_kept() {
        let text = "tours_off=true\ntour_seen=files\ntour_seen=viewer\n";
        let cfg = Config::parse(text);
        assert_eq!(cfg.tours_off, Some(true));
        assert_eq!(cfg.tours_seen, ["files", "viewer"]);
        assert_eq!(cfg.to_text(), text);
    }

    #[test]
    fn empty_settings_are_the_defaults() {
        let cfg = Config::parse("");
        assert!(cfg.game_dir.is_none() && cfg.games.is_empty() && cfg.plugins.is_empty());
        assert!(cfg.known_games().is_empty());
    }

    #[test]
    fn a_game_is_remembered_once() {
        let mut cfg = Config::default();
        cfg.remember_game(std::path::Path::new("/g/a"));
        cfg.remember_game(std::path::Path::new("/g/b"));
        cfg.remember_game(std::path::Path::new("/g/a"));
        assert_eq!(cfg.games, [PathBuf::from("/g/a"), PathBuf::from("/g/b")]);
    }

    #[test]
    fn the_open_game_comes_first_in_the_known_games_without_duplicates() {
        let cfg = Config {
            game_dir: Some(PathBuf::from("/g/b")),
            games: vec![PathBuf::from("/g/a"), PathBuf::from("/g/b"), PathBuf::from("/g/c")],
            ..Config::default()
        };
        assert_eq!(cfg.known_games(), [PathBuf::from("/g/b"), PathBuf::from("/g/a"), PathBuf::from("/g/c")]);
    }

    /// An empty settings folder for one test. The tests pass it in, so they never touch the real settings.
    fn settings_folder(name: &str) -> PathBuf {
        // A scratch folder for a test, not a secret.
        // nosemgrep: rust.lang.security.temp-dir.temp-dir
        let dir = std::env::temp_dir().join(format!("openrage-config-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn text_in(dir: &Path) -> String {
        fs::read_to_string(dir.join("settings.conf")).unwrap()
    }

    #[test]
    fn an_older_copy_does_not_bring_back_what_a_setter_removed() {
        let dir = settings_folder("removed");
        Config::parse("write_in_game=/g/one\n").save_to(&dir).unwrap();
        let mut held = Config::load_from(&dir);
        let mut setter = Config::load_from(&dir);
        setter.write_in_game.clear();
        setter.save_to(&dir).unwrap();

        held.theme = Some("dark".to_owned());
        held.keep_originals = Some(false);
        held.save_merged_to(&dir).unwrap();

        assert_eq!(text_in(&dir), "theme=dark\nkeep_originals=false\n");
        assert!(held.write_in_game.is_empty());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_older_copy_keeps_what_a_setter_added() {
        let dir = settings_folder("added");
        let mut held = Config::load_from(&dir);
        let mut setter = Config::load_from(&dir);
        setter.write_in_game.push(PathBuf::from("/g/one"));
        setter.save_to(&dir).unwrap();

        held.theme = Some("dark".to_owned());
        held.save_merged_to(&dir).unwrap();

        assert_eq!(text_in(&dir), "theme=dark\nwrite_in_game=/g/one\n");
        assert_eq!(held.write_in_game, [PathBuf::from("/g/one")]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn saving_leaves_only_the_settings_file() {
        let dir = settings_folder("atomic");
        Config::parse("theme=light\n").save_to(&dir).unwrap();
        Config::parse("theme=dark\n").save_to(&dir).unwrap();
        let names: Vec<_> = fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, ["settings.conf"]);
        assert_eq!(text_in(&dir), "theme=dark\n");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// What another process does: load, change, save.
    fn change_elsewhere(dir: &Path, change: impl FnOnce(&mut Config)) {
        let mut cfg = Config::load_from(dir);
        change(&mut cfg);
        cfg.save_merged_to(dir).unwrap();
    }

    #[test]
    fn changes_made_elsewhere_survive_a_save_of_something_else() {
        let dir = settings_folder("elsewhere");
        Config::parse("magic_path=/k/old.dat\ntheme=dark\nplugin=a:\n").save_to(&dir).unwrap();
        let mut held = Config::load_from(&dir);
        change_elsewhere(&dir, |c| {
            c.theme = Some("light".to_owned());
            c.magic_path = None;
            c.gta6_names = Some(PathBuf::from("/n/list.txt"));
            c.plugins.push(("b".to_owned(), "read-game".to_owned()));
            c.remember_game(Path::new("/g/one"));
            c.game_dir = Some(PathBuf::from("/g/one"));
        });

        held.text_size = Some(125);
        held.save_merged_to(&dir).unwrap();

        let expected = "game_dir=/g/one\ngame=/g/one\ntheme=light\ntext_size=125\ngta6_names=/n/list.txt\nplugin=a:\nplugin=b:read-game\n";
        assert_eq!(text_in(&dir), expected);
        assert_eq!(held.to_text(), expected, "the held copy has the same now");

        // Another save must not take the merged values for changes of its own.
        change_elsewhere(&dir, |c| c.theme = Some("system".to_owned()));
        held.save_merged_to(&dir).unwrap();
        assert_eq!(held.theme.as_deref(), Some("system"));
        assert_eq!(text_in(&dir), expected.replace("theme=light", "theme=system"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn what_this_copy_changed_wins() {
        let dir = settings_folder("wins");
        Config::parse("theme=dark\nplugin=a:\n").save_to(&dir).unwrap();

        // Over an unchanged file.
        let mut held = Config::load_from(&dir);
        held.theme = None;
        held.plugins.clear();
        held.save_merged_to(&dir).unwrap();
        assert_eq!(text_in(&dir), "");

        // Over a change of the same setting elsewhere.
        change_elsewhere(&dir, |c| {
            c.theme = Some("light".to_owned());
            c.plugins.push(("b".to_owned(), String::new()));
        });
        held.theme = Some("system".to_owned());
        held.plugins.push(("c".to_owned(), String::new()));
        held.save_merged_to(&dir).unwrap();
        // The plugin added elsewhere is another item of the list, not a change of the same setting.
        assert_eq!(text_in(&dir), "theme=system\nplugin=b:\nplugin=c:\n");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_missing_file_takes_nothing_away() {
        let dir = settings_folder("missing");
        let mut held = Config::load_from(&dir);
        held.theme = Some("dark".to_owned());
        held.save_merged_to(&dir).unwrap();
        assert_eq!(text_in(&dir), "theme=dark\n");

        fs::remove_file(dir.join("settings.conf")).unwrap();
        held.text_size = Some(125);
        held.save_merged_to(&dir).unwrap();
        assert_eq!(text_in(&dir), "theme=dark\ntext_size=125\n");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_older_file_name_is_merged_too() {
        let dir = settings_folder("cli-conf");
        fs::write(dir.join("cli.conf"), "theme=dark\n").unwrap();
        let mut held = Config::load_from(&dir);
        fs::write(dir.join("cli.conf"), "theme=light\n").unwrap();
        held.save_merged_to(&dir).unwrap();
        assert_eq!(text_in(&dir), "theme=light\n");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_unreadable_file_is_not_overwritten() {
        let dir = settings_folder("invalid");
        let path = dir.join("settings.conf");
        fs::write(&path, b"theme=\xff\n").unwrap();
        let mut held = Config::load_from(&dir);
        held.text_size = Some(125);
        assert!(held.save_merged_to(&dir).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"theme=\xff\n");

        // Once it is repaired, what it says counts.
        fs::write(&path, "theme=dark\n").unwrap();
        held.save_merged_to(&dir).unwrap();
        assert_eq!(text_in(&dir), "theme=dark\ntext_size=125\n");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_failed_write_changes_nothing_in_the_copy() {
        let dir = settings_folder("failed");
        Config::parse("theme=dark\n").save_to(&dir).unwrap();
        let mut held = Config::load_from(&dir);
        held.text_size = Some(125);
        change_elsewhere(&dir, |c| c.theme = Some("light".to_owned()));

        // A folder where the temporary file goes makes the write fail.
        let part = dir.canonicalize().unwrap().join(format!("settings.conf.{}.part", std::process::id()));
        fs::create_dir(&part).unwrap();
        assert!(held.save_merged_to(&dir).is_err());
        assert_eq!(held.theme.as_deref(), Some("dark"));

        fs::remove_dir(&part).unwrap();
        change_elsewhere(&dir, |c| c.theme = Some("system".to_owned()));
        held.save_merged_to(&dir).unwrap();
        assert_eq!(text_in(&dir), "theme=system\ntext_size=125\n");
        fs::remove_dir_all(&dir).unwrap();
    }

    fn plugin(id: &str, grants: &str) -> (String, String) {
        (id.to_owned(), grants.to_owned())
    }

    fn favourite(name: &str, path: &str) -> crate::favourites::Favourite {
        let (game, path, name) = (PathBuf::from("/g/one"), path.to_owned(), name.to_owned());
        crate::favourites::Favourite { game, path, name, ..Default::default() }
    }

    #[test]
    fn both_sides_add_to_a_list_and_both_items_stay() {
        let dir = settings_folder("list-both");
        let mut held = Config::load_from(&dir);
        change_elsewhere(&dir, |c| {
            c.plugins.push(plugin("cli", "read-game"));
            c.tours_seen.push("files".to_owned());
            c.set_thumb_pack("gta5", true);
            c.favourites.push(favourite("A", "a.rpf"));
        });
        held.plugins.push(plugin("gui", ""));
        held.tours_seen.push("viewer".to_owned());
        held.set_thumb_pack("rdr2", false);
        held.favourites.push(favourite("B", "b.rpf"));
        held.save_merged_to(&dir).unwrap();

        assert_eq!(held.plugins, [plugin("cli", "read-game"), plugin("gui", "")]);
        assert_eq!(held.tours_seen, ["files", "viewer"]);
        assert_eq!((held.thumb_pack("gta5"), held.thumb_pack("rdr2")), (Some(true), Some(false)));
        assert_eq!(held.favourites, [favourite("A", "a.rpf"), favourite("B", "b.rpf")]);
        assert_eq!(held.to_text(), text_in(&dir));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_removal_and_an_addition_elsewhere_both_count_and_stay() {
        let dir = settings_folder("list-remove");
        Config::parse("write_in_game=/g/one\nwrite_in_game=/g/two\n").save_to(&dir).unwrap();
        let mut held = Config::load_from(&dir);
        change_elsewhere(&dir, |c| c.write_in_game.push(PathBuf::from("/g/three")));
        held.write_in_game.retain(|g| g != Path::new("/g/one"));
        held.save_merged_to(&dir).unwrap();
        let expected = "write_in_game=/g/two\nwrite_in_game=/g/three\n";
        assert_eq!(text_in(&dir), expected);

        // A second save neither brings the removed one back nor repeats the added one.
        held.save_merged_to(&dir).unwrap();
        assert_eq!(text_in(&dir), expected);

        // What was removed elsewhere stays removed.
        change_elsewhere(&dir, |c| c.write_in_game.retain(|g| g != Path::new("/g/two")));
        held.write_in_game.push(PathBuf::from("/g/four"));
        held.save_merged_to(&dir).unwrap();
        assert_eq!(text_in(&dir), "write_in_game=/g/three\nwrite_in_game=/g/four\n");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_key_changed_on_both_sides_is_as_this_copy_has_it_and_once() {
        let dir = settings_folder("list-same-key");
        Config::parse("plugin=a:one\nplugin=b:\n").save_to(&dir).unwrap();
        let mut held = Config::load_from(&dir);
        change_elsewhere(&dir, |c| {
            c.plugins[0] = plugin("a", "theirs");
            c.plugins.push(plugin("c", "theirs"));
        });
        held.plugins[0] = plugin("a", "mine");
        held.plugins.push(plugin("c", "mine"));
        held.save_merged_to(&dir).unwrap();
        assert_eq!(text_in(&dir), "plugin=a:mine\nplugin=b:\nplugin=c:mine\n");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_list_this_copy_reordered_keeps_its_order() {
        let [a, b, c, d] = ["a", "b", "c", "d"].map(|n| favourite(n, n));
        let dir = settings_folder("list-order");
        let start = Config { favourites: vec![a.clone(), b.clone(), c.clone()], ..Config::default() };
        start.save_to(&dir).unwrap();

        // Over an unchanged file.
        let mut held = Config::load_from(&dir);
        held.favourites.swap(0, 1);
        held.save_merged_to(&dir).unwrap();
        assert_eq!(Config::load_from(&dir).favourites, [b.clone(), a.clone(), c.clone()]);

        // Over a file that gained one and lost one meanwhile.
        change_elsewhere(&dir, |cfg| {
            cfg.favourites.retain(|f| f.name != "c");
            cfg.favourites.push(d.clone());
        });
        held.favourites.swap(0, 1);
        held.save_merged_to(&dir).unwrap();
        assert_eq!(held.favourites, [a, b, d]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_save_says_what_it_took_over() {
        let dir = settings_folder("taken");
        Config::parse("theme=dark\n").save_to(&dir).unwrap();
        let mut held = Config::load_from(&dir);
        held.text_size = Some(125);
        assert!(held.save_merged_to(&dir).unwrap().is_empty(), "only its own change");

        change_elsewhere(&dir, |c| {
            c.theme = Some("light".to_owned());
            c.plugins.push(plugin("a", ""));
        });
        let taken = held.save_merged_to(&dir).unwrap();
        assert_eq!(taken.0, ["theme", "plugins"]);
        assert!(taken.has("theme") && !taken.has("text_size"));
        assert!(held.save_merged_to(&dir).unwrap().is_empty());

        // The same change on both sides is nothing new here.
        change_elsewhere(&dir, |c| c.theme = None);
        held.theme = None;
        assert!(held.save_merged_to(&dir).unwrap().is_empty());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_game_chosen_again_is_saved_over_the_one_opened_elsewhere() {
        let dir = settings_folder("chosen");
        Config::parse("game_dir=/g/a\ngame=/g/a\n").save_to(&dir).unwrap();
        let mut held = Config::load_from(&dir);
        change_elsewhere(&dir, |c| c.choose_game(PathBuf::from("/g/b")));
        held.choose_game(PathBuf::from("/g/a"));
        held.save_merged_to(&dir).unwrap();
        let saved = Config::load_from(&dir);
        assert_eq!(saved.game_dir.as_deref(), Some(Path::new("/g/a")));
        assert_eq!(saved.games, [PathBuf::from("/g/a"), PathBuf::from("/g/b")]);

        // The choice is spent with that save.
        change_elsewhere(&dir, |c| c.choose_game(PathBuf::from("/g/b")));
        held.save_merged_to(&dir).unwrap();
        assert_eq!(held.game_dir.as_deref(), Some(Path::new("/g/b")));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_write_between_the_read_and_the_rename_is_merged() {
        let dir = settings_folder("slipped-in");
        Config::parse("theme=dark\n").save_to(&dir).unwrap();
        let mut held = Config::load_from(&dir);
        held.text_size = Some(125);
        let mut looks = 0;
        // A writer that ignores the lock, once.
        let taken = held.save_merged_checking(&dir, &mut || {
            looks += 1;
            if looks == 1 {
                fs::write(dir.join("settings.conf"), "theme=light\n").unwrap();
            }
        });
        assert_eq!(taken.unwrap().0, ["theme"]);
        assert_eq!(looks, 2);
        assert_eq!(text_in(&dir), "theme=light\ntext_size=125\n");
        assert_eq!(held.theme.as_deref(), Some("light"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_that_keeps_changing_does_not_hold_a_save_for_ever() {
        let dir = settings_folder("keeps-changing");
        let mut held = Config::load_from(&dir);
        held.text_size = Some(125);
        let mut looks = 0;
        held.save_merged_checking(&dir, &mut || {
            looks += 1;
            fs::write(dir.join("settings.conf"), format!("viewer_shading={looks}\n")).unwrap();
        })
        .unwrap();
        assert_eq!(looks, SAVE_ATTEMPTS);
        // The last change came after the last merge, so only the one before it is in.
        assert_eq!(text_in(&dir), format!("viewer_shading={}\ntext_size=125\n", SAVE_ATTEMPTS - 1));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2, "the settings and the lock, no temporary file");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_chosen_field_wins_though_this_copy_had_the_value() {
        let dir = settings_folder("chosen-field");
        Config::parse("theme=dark\ntext_size=100\ntours_off=true\ntour_seen=a\n").save_to(&dir).unwrap();
        let mut held = Config::load_from(&dir);
        change_elsewhere(&dir, |c| {
            c.theme = Some("light".to_owned());
            c.text_size = Some(130);
            c.ui_language = Some("de".to_owned());
            c.tours_seen.push("b".to_owned());
        });
        choose!(held, theme = Some("dark".to_owned()));
        // Choosing "unset" counts too.
        choose!(held, ui_language = None);
        // A chosen list wins as a whole.
        choose!(held, tours_seen = Vec::new());
        // Assigned but not chosen: the file's value stays.
        held.text_size = Some(100);
        held.save_merged_to(&dir).unwrap();
        assert_eq!(text_in(&dir), "theme=dark\ntext_size=130\ntours_off=true\n");

        // The choice is spent with that save.
        change_elsewhere(&dir, |c| c.theme = Some("system".to_owned()));
        held.save_merged_to(&dir).unwrap();
        assert_eq!(held.theme.as_deref(), Some("system"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_choice_outlasts_a_failed_save() {
        let dir = settings_folder("chosen-failed");
        Config::parse("theme=dark\n").save_to(&dir).unwrap();
        let mut held = Config::load_from(&dir);
        change_elsewhere(&dir, |c| c.theme = Some("light".to_owned()));
        choose!(held, theme = Some("dark".to_owned()));
        let part = dir.canonicalize().unwrap().join(format!("settings.conf.{}.part", std::process::id()));
        fs::create_dir(&part).unwrap();
        assert!(held.save_merged_to(&dir).is_err());

        fs::remove_dir(&part).unwrap();
        held.save_merged_to(&dir).unwrap();
        assert_eq!(text_in(&dir), "theme=dark\n");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A copy that holds `text` as it read it, while another process has changed the file since.
    fn outdated(name: &str, text: &str, elsewhere: impl FnOnce(&mut Config)) -> (PathBuf, Config) {
        let dir = settings_folder(name);
        Config::parse(text).save_to(&dir).unwrap();
        let held = Config::load_from(&dir);
        change_elsewhere(&dir, elsewhere);
        (dir, held)
    }

    #[test]
    fn an_item_set_again_wins_over_a_removal_elsewhere() {
        let text = "write_in_game=/g/one\nplugin=a:read-game\n";
        let (dir, mut held) = outdated("item-removed", text, |c| {
            c.plugins.clear();
            c.write_in_game.clear();
            c.tours_seen.push("files".to_owned());
        });
        choose_item!(held, plugins, plugin("a", "read-game"));
        choose_item!(held, write_in_game, PathBuf::from("/g/one"));
        held.save_merged_to(&dir).unwrap();
        // What was added elsewhere stays beside them.
        assert_eq!(text_in(&dir), "write_in_game=/g/one\ntour_seen=files\nplugin=a:read-game\n");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_item_set_again_wins_over_a_value_changed_elsewhere() {
        let text = "plugin=a:read-game\nplugin=b:\nthumb_pack=gta5:on\n";
        let (dir, mut held) = outdated("item-changed", text, |c| {
            c.plugins[0] = plugin("a", "theirs");
            c.plugins[1] = plugin("b", "theirs");
            c.set_thumb_pack("gta5", false);
        });
        choose_item!(held, plugins, plugin("a", "read-game"));
        held.set_thumb_pack("gta5", true);
        held.save_merged_to(&dir).unwrap();
        // Only the marked ones: `b` is as the file has it.
        assert_eq!(text_in(&dir), "plugin=a:read-game\nplugin=b:theirs\nthumb_pack=gta5:on\n");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_removal_wins_over_an_addition_this_copy_never_saw() {
        let (dir, mut held) = outdated("item-unseen", "", |c| {
            c.plugins.push(plugin("a", ""));
            c.plugins.push(plugin("b", ""));
            c.write_in_game.push(PathBuf::from("/g/one"));
        });
        choose_item!(held, plugins, plugin("a", ""));
        choose_item!(held, write_in_game, PathBuf::from("/g/one"));
        held.save_merged_to(&dir).unwrap();
        assert_eq!(text_in(&dir), "plugin=b:\n");
        assert_eq!(held.plugins, [plugin("b", "")]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_marked_item_is_spent_with_the_save() {
        let (dir, mut held) = outdated("item-spent", "write_in_game=/g/one\nplugin=a:\n", |_| {});
        choose_item!(held, plugins, plugin("a", ""));
        choose_item!(held, write_in_game, PathBuf::from("/g/one"));
        held.save_merged_to(&dir).unwrap();
        change_elsewhere(&dir, |c| {
            c.plugins.clear();
            c.write_in_game.clear();
        });
        held.save_merged_to(&dir).unwrap();
        assert_eq!(text_in(&dir), "");
        assert!(held.plugins.is_empty() && held.write_in_game.is_empty());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_marked_item_outlasts_a_failed_save() {
        let (dir, mut held) = outdated("item-failed", "write_in_game=/g/one\nplugin=a:\n", |c| {
            c.plugins.clear();
            c.write_in_game.clear();
        });
        choose_item!(held, plugins, plugin("a", ""));
        choose_item!(held, write_in_game, PathBuf::from("/g/one"));
        let part = dir.canonicalize().unwrap().join(format!("settings.conf.{}.part", std::process::id()));
        fs::create_dir(&part).unwrap();
        assert!(held.save_merged_to(&dir).is_err());

        fs::remove_dir(&part).unwrap();
        held.save_merged_to(&dir).unwrap();
        assert_eq!(text_in(&dir), "write_in_game=/g/one\nplugin=a:\n");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_unmarked_item_that_did_not_change_is_as_the_file_has_it() {
        let text = "write_in_game=/g/one\nplugin=a:read-game\n";
        let (dir, mut held) = outdated("item-unmarked", text, |c| {
            c.plugins[0] = plugin("a", "theirs");
            c.write_in_game.clear();
        });
        held.save_merged_to(&dir).unwrap();
        assert_eq!(text_in(&dir), "plugin=a:theirs\n");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_save_waits_for_the_lock_but_not_for_ever() {
        let dir = settings_folder("locked");
        let held = lock(&dir, LOCK_WAIT).expect("free");
        let start = Instant::now();
        assert!(lock(&dir, Duration::from_millis(30)).is_none());
        assert!(start.elapsed() >= Duration::from_millis(30));
        drop(held);
        assert!(lock(&dir, Duration::ZERO).is_some());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn saves_at_the_same_time_lose_no_change() {
        let dir = settings_folder("at-once");
        Config::default().save_to(&dir).unwrap();
        const ROUNDS: u32 = 30;
        // Longer than a waiting save sleeps between two tries: without it one side can keep the lock from the
        // other until that saves without it (see `lock`), which is slow disks' doing and not what is tested here.
        let let_the_other_in = || std::thread::sleep(Duration::from_millis(15));
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for i in 0..ROUNDS {
                    change_elsewhere(&dir, |c| {
                        c.text_size = Some(i);
                        c.tours_seen.push(format!("a{i}"));
                    });
                    let_the_other_in();
                }
            });
            scope.spawn(|| {
                for i in 0..ROUNDS {
                    change_elsewhere(&dir, |c| {
                        c.viewer_shading = Some(i);
                        c.tours_seen.push(format!("b{i}"));
                    });
                    let_the_other_in();
                }
            });
        });
        let cfg = Config::load_from(&dir);
        assert_eq!((cfg.text_size, cfg.viewer_shading), (Some(ROUNDS - 1), Some(ROUNDS - 1)));
        assert_eq!(cfg.tours_seen.len(), 2 * ROUNDS as usize, "no item of either lost");
        fs::remove_dir_all(&dir).unwrap();
    }
}
