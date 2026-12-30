//! The legend: what the marks, the words of the Info column, the icons and the file types mean.
//!
//! The words are produced elsewhere (`Mark::label`, the archive listings, the search); the producers use the
//! constants and functions of this module, and the tests check that every word the code can produce is
//! explained here. The Help → Legend… dialog and the tooltips of the file list read the same entries.

use std::sync::OnceLock;

use openrage_app::formats;
use rage_mods::ChangeKind;
use slint::Color;

use crate::browser::{Item, ItemKind, Mark};
use crate::*;

// Words of the Info column that are the same every time.
pub(crate) const DEFLATE: &str = "deflate";
pub(crate) const ENCRYPTED: &str = "enc";
pub(crate) const OODLE: &str = "oodle";
pub(crate) const ZLIB: &str = "zlib";
pub(crate) const PED: &str = "ped";
pub(crate) const VIDEO: &str = "video";
pub(crate) const SOUNDS: &str = "sounds";
pub(crate) const HIT_NAME: &str = "name";
pub(crate) const HIT_HASH: &str = "hash";
pub(crate) const HIT_TEXT: &str = "text";
pub(crate) const IN_THE_GAME: &str = "in the game";

// Words that carry a number or a name: how the legend writes them.
const VERSION: &str = "v<N>";
const CHUNKS: &str = "<n> chunks";
const TEXTURES: &str = "<n> textures";
const PICTURE: &str = "<W>×<H> <format>";
const DURATION: &str = "m:ss.s";
const CHANNELS: &str = "<n> ch";
const PACKAGE: &str = "package name";

/// `v171`: the version of a resource.
pub(crate) fn version(v: impl std::fmt::Display) -> String {
    format!("v{v}")
}

/// `64 chunks`: the number of compressed parts of a GTA VI file.
pub(crate) fn chunks(n: impl std::fmt::Display) -> String {
    format!("{n} chunks")
}

/// `64 textures`: the size of a page of a texture pool.
pub(crate) fn textures(n: impl std::fmt::Display) -> String {
    format!("{n} textures")
}

/// `512×256 BC1`: the size and the pixel format of a texture.
pub(crate) fn picture(width: u32, height: u32, format: &str) -> String {
    format!("{width}×{height} {format}")
}

/// `2 ch`: the channels of a sound.
pub(crate) fn channels(n: impl std::fmt::Display) -> String {
    format!("{n} ch")
}

/// A word (or a pattern such as `v<N>`) and what it means.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Entry {
    pub word: &'static str,
    pub meaning: &'static str,
}

const fn entry(word: &'static str, meaning: &'static str) -> Entry {
    Entry { word, meaning }
}

/// Words of the Info column that belong together.
pub(crate) struct Group {
    pub title: &'static str,
    pub entries: Vec<Entry>,
}

/// What a mark means: the stripe at the row's left edge and the first word of the Info column.
pub(crate) fn mark_meaning(mark: Mark) -> &'static str {
    match mark {
        Mark::Replaced => "A file in the mods folder replaces this file of the game",
        Mark::New => "This file exists only in the mods folder; the game has no file of this name",
        Mark::ContainsMods => "A folder with modified files somewhere inside",
        Mark::Added => "Inside a modded archive: this file is not in the original archive",
        Mark::Changed => "Inside a modded archive: this file differs from the original",
        Mark::Removed => "In the original, but removed by the mod (shown greyed out)",
    }
}

/// What a kind of change of the Changes view means.
fn change_meaning(kind: ChangeKind) -> &'static str {
    match kind {
        ChangeKind::NewFile => "A whole file that exists only in the mods folder",
        ChangeKind::ReplacedFile => "A file of the game replaced by a file of the mods folder",
        ChangeKind::IdenticalCopy => "A copy of a game file that is identical to the original (can be deleted)",
        ChangeKind::Added => "Inside a modded archive: a file that is not in the original",
        ChangeKind::Removed => "In the original, but removed by the mod",
        ChangeKind::Modified => "Inside a modded archive: a file that differs from the original",
    }
}

fn archive_words() -> Vec<Entry> {
    vec![
        entry(VERSION, "Resource version, the version of the file's format"),
        entry(DEFLATE, "Compressed with deflate"),
        entry(OODLE, "Compressed with Oodle (Red Dead Redemption 2)"),
        entry(ENCRYPTED, "Encrypted"),
        entry(PED, "A ped's outfit file (Red Dead Redemption 2); it also opens as the ped put together from its parts"),
    ]
}

/// The kinds of GTA IV resources: what `openrage_app::gta4::resource_type_name` returns.
fn gta4_words() -> Vec<Entry> {
    vec![
        entry(ZLIB, "Compressed with zlib"),
        entry("generic", "A generic GTA IV resource"),
        entry("texture dictionary", "A GTA IV resource that holds textures"),
        entry("bounds", "A GTA IV resource that holds collision shapes"),
        entry("drawable", "A GTA IV resource that holds a 3D model"),
        entry("fragment", "A GTA IV resource that holds a 3D model with parts that can break or move"),
        entry("resource", "A GTA IV resource of another kind"),
    ]
}

fn gta6_words() -> Vec<Entry> {
    vec![
        entry(VIDEO, "A Bink 2 video"),
        entry(SOUNDS, "An audio container"),
        entry(CHUNKS, "A compressed file stored in this many parts"),
        entry(TEXTURES, "A page of a texture pool: this many textures, which open like a folder"),
    ]
}

fn media_words() -> Vec<Entry> {
    vec![
        entry(PICTURE, "Size of a texture in pixels and its pixel format"),
        entry(DURATION, "Length of a sound in minutes, seconds and tenths"),
        entry(CHANNELS, "Number of channels of a sound (a stream such as music has several)"),
    ]
}

fn search_words() -> Vec<Entry> {
    vec![
        entry(HIT_NAME, "The name contains the search text"),
        entry(HIT_HASH, "The hash of the name (or of the name without extension) is the hash searched for"),
        entry(HIT_TEXT, "The text inside the file contains the search text"),
    ]
}

fn change_words() -> Vec<Entry> {
    let mut words = vec![entry(IN_THE_GAME, "The change is in the game's own files, not in the mods folder")];
    words.extend(ChangeKind::ALL.iter().map(|k| entry(k.label(), change_meaning(*k))));
    words.push(entry(PACKAGE, "History: the package (or other batch) that made the change"));
    words
}

/// The words of the Info column, by the kind of list they appear in.
pub(crate) fn info_groups() -> &'static [Group] {
    static GROUPS: OnceLock<Vec<Group>> = OnceLock::new();
    GROUPS.get_or_init(|| {
        vec![
            Group { title: "Archives (GTA V, Red Dead Redemption 2)", entries: archive_words() },
            Group { title: "GTA IV archives", entries: gta4_words() },
            Group { title: "GTA VI archives", entries: gta6_words() },
            Group { title: "Textures and sounds", entries: media_words() },
            Group { title: "Search results", entries: search_words() },
            Group { title: "Changes view and history", entries: change_words() },
        ]
    })
}

fn all_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn counted(token: &str, suffix: &str) -> bool {
    token.strip_suffix(suffix).is_some_and(all_digits)
}

fn is_picture(token: &str) -> bool {
    let Some((size, format)) = token.split_once(' ') else { return false };
    let Some((width, height)) = size.split_once('×') else { return false };
    all_digits(width) && all_digits(height) && !format.is_empty()
}

fn is_duration(token: &str) -> bool {
    let Some((minutes, rest)) = token.split_once(':') else { return false };
    let Some((seconds, tenths)) = rest.split_once('.') else { return false };
    all_digits(minutes) && all_digits(seconds) && all_digits(tenths)
}

/// The pattern (`v<N>`, `<n> chunks`, …) a word with a number in it follows.
fn pattern_of(token: &str) -> Option<&'static str> {
    if token.strip_prefix('v').is_some_and(all_digits) {
        Some(VERSION)
    } else if counted(token, " chunks") {
        Some(CHUNKS)
    } else if counted(token, " textures") {
        Some(TEXTURES)
    } else if counted(token, " ch") {
        Some(CHANNELS)
    } else if is_picture(token) {
        Some(PICTURE)
    } else {
        is_duration(token).then_some(DURATION)
    }
}

/// The entry that explains one word of the Info column.
pub(crate) fn explain_word(token: &str) -> Option<Entry> {
    let word = pattern_of(token).unwrap_or(token);
    info_groups().iter().flat_map(|g| g.entries.iter()).find(|e| e.word == word).copied()
}

/// The words of an Info cell (`mod · v171, enc` has three).
fn words(info: &str) -> impl Iterator<Item = &str> {
    info.split([',', '·']).map(str::trim).filter(|w| !w.is_empty())
}

fn explained(word: &str, meaning: &str) -> String {
    format!("{word} — {meaning}")
}

/// The tooltip of the colour stripe at a row's left edge ("" without a mark).
pub(crate) fn mark_tip(mark: Option<Mark>) -> String {
    mark.map(|m| explained(m.label(), mark_meaning(m))).unwrap_or_default()
}

/// The tooltip of the Info cell: every word of it, explained ("" when there is nothing to explain).
/// The mark's word is part of the cell for items of folders and archives (not for search hits and
/// the Changes view), so it is explained there too.
pub(crate) fn info_tip(item: &Item) -> String {
    if item.detail.is_some() {
        let package = explain_word(PACKAGE).map(|e| e.meaning).unwrap_or_default();
        return if item.info.is_empty() { String::new() } else { explained(&item.info, package) };
    }
    let mark = item.mark.filter(|_| item.vpath.is_none()).map(|m| mark_tip(Some(m)));
    let parts: Vec<String> = mark
        .into_iter()
        .chain(words(&item.info).filter_map(|w| explain_word(w).map(|e| explained(w, e.meaning))))
        .collect();
    parts.join(" · ")
}

/// The tooltip of the Type cell: the type's name and what it is ("" for types OpenRAGE does not know).
/// For search hits and history entries the cell shows a place, which the tooltip gives in full.
pub(crate) fn kind_tip(item: &Item, type_name: &str) -> String {
    let meaning = crate::badges::type_meaning(&item.name, item.kind);
    let what = if meaning.is_empty() { String::new() } else { explained(type_name, &meaning) };
    let place = match (&item.detail, &item.vpath) {
        (Some(place), _) => place.clone(),
        (None, Some(vpath)) => browser::parent(vpath).unwrap_or_default(),
        (None, None) => String::new(),
    };
    [what, place].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" · ")
}

/// One line of the legend dialog.
#[derive(Debug, Clone)]
pub(crate) struct Line {
    /// 0 for an entry, 1 for a section heading, 2 for the heading of a group.
    pub level: i32,
    pub word: String,
    pub detail: String,
    pub meaning: String,
    pub mark: i32,
    pub icon: &'static str,
    pub tint: Color,
    pub container: bool,
}

impl Line {
    fn heading(level: i32, title: &str) -> Self {
        Self::entry(title, "", "").with_level(level)
    }

    fn entry(word: &str, detail: &str, meaning: &str) -> Self {
        Line {
            level: 0,
            word: word.into(),
            detail: detail.into(),
            meaning: meaning.into(),
            mark: 0,
            icon: "",
            tint: badges::NEUTRAL,
            container: false,
        }
    }

    fn with_level(self, level: i32) -> Self {
        Line { level, ..self }
    }

    fn matches(&self, needle: &str) -> bool {
        [&self.word, &self.detail, &self.meaning].iter().any(|t| t.to_lowercase().contains(needle))
    }
}

fn mark_lines() -> Vec<Line> {
    Mark::ALL
        .iter()
        .map(|m| Line { mark: navigate::mark_index(Some(*m)), ..Line::entry(m.label(), "", mark_meaning(*m)) })
        .collect()
}

fn info_lines() -> Vec<Line> {
    let mut lines = Vec::new();
    for group in info_groups() {
        lines.push(Line::heading(2, group.title));
        lines.extend(group.entries.iter().map(|e| Line::entry(e.word, "", e.meaning)));
    }
    lines
}

/// The icon groups: the icon, a file name that gets it, the group's name and what it stands for.
const ICON_GROUPS: &[(&str, &str, &str, &str)] = &[
    ("folder", "a", "Folder", "Folders"),
    ("archive", "a.rpf", "Archive", "Archives (.rpf, .img); they open like folders"),
    ("folder-models", "models", "Models folder", "Folders named models, vehicles, peds or props"),
    ("folder-maps", "maps", "Maps folder", "Folders named maps, levels or world"),
    ("folder-sounds", "audio", "Sounds folder", "Folders named audio, sfx, sounds or music"),
    ("folder-movies", "movies", "Movies folder", "Folders named movies, videos or cutscenes"),
    ("folder-text", "text", "Texts folder", "Folders named text, lang or languages"),
    ("folder-data", "data", "Data folder", "Folders named data or metadata"),
    ("folder-config", "config", "Settings folder", "Folders named config or settings"),
    ("folder-images", "textures", "Pictures folder", "Folders named textures, images or screenshots"),
    ("folder-update", "update", "Update folder", "Folders named update, patch, dlc or dlcpacks; blue"),
    ("folder-temp", "temp", "Temporary folder", "Folders named temp, tmp or cache"),
    ("folder-user", "profiles", "User folder", "Folders named profiles, user, saves or savegames"),
    ("folder-mods", "mods", "Mods folder", "Folders named mods or plugins; purple"),
    ("folder-x64", "x64", "Game files folder", "Folders named x64, with the game's own archives; green"),
    ("texture", "a.ytd", "Texture", "Textures and texture dictionaries"),
    ("image", "a.png", "Picture", "Picture files (.dds, .png, .jpg, …)"),
    ("model", "a.ydr", "Model", "3D models, model dictionaries and cloth"),
    ("fragment", "a.yft", "Fragment", "3D models with moving or breakable parts, such as vehicles"),
    ("particles", "a.ypt", "Particles", "Particle effects"),
    ("collision", "a.ybn", "Collision", "Collision shapes"),
    ("path", "a.ynv", "Paths", "Path nodes, navigation meshes and cover"),
    ("map", "a.ymap", "Map", "Map placements and definitions"),
    ("terrain", "a.#hdat", "Terrain", "Height data and mask tiles of the map"),
    ("data", "a.ymt", "Data", "Metadata and other data"),
    ("xml", "a.xml", "XML", "Data as XML text (.xml, .meta)"),
    ("table", "a.csv", "Table", "Tables (.csv, .nametable)"),
    ("anim", "a.ycd", "Animation", "Animations and cutscenes"),
    ("video", "a.bik", "Video", "Videos and interface movies (.bik, .bk2, .gfx)"),
    ("text", "a.txt", "Text", "Plain text files"),
    ("settings", "a.ini", "Settings", "Settings files (.ini, .cfg)"),
    ("audio", "a.awc", "Audio", "Sound containers (.awc) and audio data (.rel, .dat54, …)"),
    ("script", "a.ysc", "Script", "Scripts and programs (.ysc, .asi, .dll, …)"),
    ("lang", "a.gxt2", "Language", "Text tables with the game's texts"),
    ("package", "a.oiv", "Package", "Packages (.oiv, .orp, .zip, …)"),
    ("file", "a.bin", "Other file", "Other files; plugins can add types with their own icons"),
];

/// The category a file belongs to: the name of its icon's group ("Folder" for every folder).
pub(crate) fn category(name: &str, kind: ItemKind) -> &'static str {
    let icon = badges::icon(name, kind).0;
    let icon = if icon.starts_with("folder") { "folder" } else { icon };
    ICON_GROUPS.iter().find(|g| g.0 == icon).map_or("Other file", |g| g.2)
}

/// Whether an icon group is one of folders (archives open like folders and stand with them).
fn of_folders(icon: &str) -> bool {
    icon.starts_with("folder") || icon == "archive"
}

/// The folders and archives with their icons, and the badge of files that hold other files.
fn folder_lines() -> Vec<Line> {
    let mut lines = Vec::new();
    for (icon, sample, title, meaning) in ICON_GROUPS.iter().filter(|g| of_folders(g.0)) {
        let kind = if *icon == "archive" { ItemKind::Archive } else { ItemKind::Dir };
        let (name, tint) = badges::icon(sample, kind);
        lines.push(Line { icon: name, tint, ..Line::entry(title, "", meaning) });
    }
    lines.push(Line {
        icon: "texture",
        tint: badges::icon("a.ytd", ItemKind::Resource).1,
        container: true,
        ..Line::entry(
            "Stacked lines",
            "badge on an icon",
            "The file holds other files, for example textures or sounds; double-click opens it like a folder",
        )
    });
    lines
}

/// The file types OpenRAGE knows, one line per kind with the extensions it has in the games.
fn known_types() -> Vec<(Line, &'static str)> {
    let mut lines: Vec<(Line, &'static str)> = Vec::new();
    // (Archives stand with the folders.)
    for row in formats::TABLE.iter().filter(|r| r.kind.name != "Archive") {
        let name = text(row.kind.name);
        let i = lines.iter().position(|(l, _)| l.word == name).unwrap_or_else(|| {
            let icon = row.kind.category.icon();
            let line = Line { icon, tint: badges::tint(icon), ..Line::entry(&name, "", &text(row.kind.meaning)) };
            lines.push((line, icon));
            lines.len() - 1
        });
        add_extensions(&mut lines[i].0.detail, row.extensions);
    }
    lines.sort_by_key(|(l, _)| l.word.to_lowercase());
    lines
}

/// Adds the extensions that `detail` does not list yet; files without one are told in words.
fn add_extensions(detail: &mut String, extensions: &[&str]) {
    for ext in extensions {
        let ext = if ext.is_empty() { text("no extension") } else { format!(".{ext}") };
        if !detail.split(", ").any(|known| known == ext) {
            let comma = if detail.is_empty() { "" } else { ", " };
            detail.push_str(&format!("{comma}{ext}"));
        }
    }
}

/// The file types under the icon they are shown with: a heading per icon, then the types that get it.
fn type_lines() -> Vec<Line> {
    let mut types = known_types();
    let mut lines = Vec::new();
    for (icon, sample, title, meaning) in ICON_GROUPS.iter().filter(|g| !of_folders(g.0)) {
        let tint = badges::icon(sample, ItemKind::File).1;
        lines.push(Line { icon, tint, meaning: (*meaning).into(), ..Line::heading(2, title) });
        // The last group takes what has an icon of no group.
        let last = *icon == "file";
        let (mine, rest): (Vec<_>, Vec<_>) = types.into_iter().partition(|(_, i)| last || i == icon);
        types = rest;
        lines.extend(mine.into_iter().map(|(line, _)| line));
    }
    lines
}

/// The pages of the legend, in the order of its tabs.
pub(crate) struct Pages {
    pub types: Vec<Line>,
    pub folders: Vec<Line>,
    pub marks: Vec<Line>,
    pub info: Vec<Line>,
}

/// The pages of the legend. With a `filter`, only the entries that contain it (any case) are kept, and the
/// headings above them.
pub(crate) fn pages(filter: &str) -> Pages {
    let needle = filter.trim().to_lowercase();
    let kept = |lines: Vec<Line>| if needle.is_empty() { lines } else { keep_matching(lines, &needle) };
    Pages {
        types: kept(type_lines()),
        folders: kept(folder_lines()),
        marks: kept(mark_lines()),
        info: kept(info_lines()),
    }
}

/// The whole legend as one list, each page under its title (pages without entries left out).
#[cfg(test)]
pub(crate) fn lines(filter: &str) -> Vec<Line> {
    let pages = pages(filter);
    let sections =
        [("File types", pages.types), ("Folders", pages.folders), ("Marks", pages.marks), ("Info column", pages.info)];
    let mut out: Vec<Line> = Vec::new();
    for (title, entries) in sections {
        if !entries.is_empty() {
            out.push(Line::heading(1, title));
            out.extend(entries);
        }
    }
    out
}

/// Keeps the entries that match, and the headings that have one below them.
fn keep_matching(lines: Vec<Line>, needle: &str) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    let mut pending: Vec<Line> = Vec::new();
    for line in lines {
        if line.level > 0 {
            pending.retain(|p| p.level < line.level);
            pending.push(line);
        } else if line.matches(needle) {
            out.append(&mut pending);
            out.push(line);
        }
    }
    out
}

fn legend_row(l: &Line) -> LegendRow {
    LegendRow {
        level: l.level,
        word: l.word.as_str().into(),
        detail: l.detail.as_str().into(),
        meaning: l.meaning.as_str().into(),
        mark: l.mark,
        icon: l.icon.into(),
        tint: l.tint,
        container: l.container,
    }
}

thread_local! {
    /// The legend window, once it was opened.
    static WINDOW: std::cell::RefCell<Option<LegendWindow>> = const { std::cell::RefCell::new(None) };
}

/// The legend window, if it was opened.
pub(crate) fn window() -> Option<LegendWindow> {
    WINDOW.with(|w| w.borrow().as_ref().map(ComponentHandle::clone_strong))
}

fn rows(lines: &[Line]) -> ModelRc<LegendRow> {
    ModelRc::new(VecModel::from(lines.iter().map(legend_row).collect::<Vec<_>>()))
}

fn show_pages(win: &LegendWindow, filter: &str) {
    let pages = pages(filter);
    win.set_types(rows(&pages.types));
    win.set_folders(rows(&pages.folders));
    win.set_marks(rows(&pages.marks));
    win.set_info(rows(&pages.info));
}

fn create() -> Option<LegendWindow> {
    let win = LegendWindow::new().ok()?;
    let own = win.as_weak();
    win.on_filter_edited(move |f| {
        if let Some(win) = own.upgrade() {
            show_pages(&win, &f);
        }
    });
    let own = win.as_weak();
    win.on_close_window(move || {
        if let Some(win) = own.upgrade() {
            let _ = win.hide();
        }
    });
    WINDOW.with(|w| *w.borrow_mut() = Some(win.clone_strong()));
    Some(win)
}

/// Help → Legend: shows the legend window, unfiltered.
pub(crate) fn open(ui: &AppWindow) {
    let Some(win) = window().or_else(create) else { return };
    win.set_theme_mode(ui.get_theme_mode());
    accent::apply(&win);
    win.set_filter(SharedString::new());
    show_pages(&win, "");
    let _ = win.show();
}

/// The legend window follows the main window's theme and accent.
pub(crate) fn set_theme(mode: i32) {
    if let Some(win) = window() {
        win.set_theme_mode(mode);
    }
}

pub(crate) fn set_accent() {
    if let Some(win) = window() {
        accent::apply(&win);
    }
}

pub(crate) fn register_legend(ui: &AppWindow) {
    let w = ui.as_weak();
    ui.on_legend_open(move || with_ui(&w, open));
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod ui_tests;
