//! The navigation bar's areas and the asset explorer: the vehicles, weapons,
//! peds and props of a GTA V game as cards with preview pictures, filters by
//! class and a detail column. Pictures come ready-made (shipped with the
//! program, or made on this computer into the cache folder); none is
//! rendered while browsing.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use anyhow::Context as _;
use openrage_app::assets::paint::{self, Kinds};
use openrage_app::assets::{self, Asset, Category, thumbs};
use rayon::prelude::*;
use slint::{Image, Model, ModelNotify, ModelRc, ModelTracker, Rgba8Pixel, SharedPixelBuffer, VecModel};

use crate::*;

#[cfg(test)]
mod tests;

/// The pictures that come with the program: path below `thumbs/`, WebP.
static EMBEDDED: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/thumbs.rs"));

/// The game folder name of pictures.
const GAME: &str = "gta5";

/// Section numbers of the navigation bar (`Sections` in nav.slint): the
/// asset categories follow the vehicles in the order of `Category::ALL`.
const SECTION_FILES: i32 = 0;
const SECTION_VEHICLES: i32 = 10;

/// What the asset explorer shows (asset-state in main.slint).
const STATE_SHOWN: i32 = 0;
const STATE_READING: i32 = 1;
const STATE_NO_MATCH: i32 = 2;
const STATE_UNAVAILABLE: i32 = 3;

/// The categories whose pictures ship with the program (the props are too
/// many: their pictures are made on this computer).
const SHIPPED: [Category; 3] = [Category::Vehicles, Category::Weapons, Category::Peds];

/// The asset category of a section of the navigation bar.
pub(crate) fn category_of(section: i32) -> Option<Category> {
    let index = usize::try_from(section.checked_sub(SECTION_VEHICLES)?).ok()?;
    Category::ALL.get(index).copied()
}

/// What one category's page holds; each keeps its own while switching.
#[derive(Default)]
struct Shelf {
    /// The game the list belongs to; `None` until it was read.
    game: Option<PathBuf>,
    reading: bool,
    list: Arc<Vec<Asset>>,
    /// Classes with their counts, most common first.
    classes: Vec<(String, usize)>,
    /// 0 = all, else index + 1 into `classes`.
    chip: usize,
    /// The DLC packs with their counts, the base game (`None`) first.
    dlcs: Vec<(Option<String>, usize)>,
    /// 0 = all, else index + 1 into `dlcs`.
    dlc: usize,
    search: String,
    /// Indices into `list` of the cards shown.
    shown: Rc<Vec<usize>>,
    /// Index into `shown` of the card whose details are open.
    selected: Option<usize>,
}

#[derive(Default)]
struct State {
    shelves: [Shelf; 4],
    /// The category on screen.
    current: Category,
    stop_pictures: Arc<AtomicBool>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

/// The shelf of the category on screen.
fn with_shelf<R>(f: impl FnOnce(&mut Shelf) -> R) -> R {
    with_state(|s| f(&mut s.shelves[s.current.index()]))
}

fn current() -> Category {
    with_state(|s| s.current)
}

pub(crate) fn wire_assets(ui: &AppWindow) {
    ui.set_nav_collapsed(with_app(|a| a.cfg.nav_collapsed.unwrap_or(false)));
    ui.on_nav_collapse_toggled(|folded| {
        if let Err(e) = with_app(|a| {
            a.cfg.nav_collapsed = Some(folded);
            a.cfg.save()
        }) {
            log::warn!("Saving the settings: {e:#}");
        }
    });
    let w = ui.as_weak();
    ui.on_section_chosen(move |s| with_ui(&w, |ui| section_chosen(ui, s)));
    let w = ui.as_weak();
    ui.on_asset_chip_chosen(move |i| with_ui(&w, |ui| chip_chosen(ui, i)));
    let w = ui.as_weak();
    ui.on_asset_dlc_chosen(move |i| with_ui(&w, |ui| dlc_chosen(ui, i)));
    let w = ui.as_weak();
    ui.on_asset_search_edited(move |t| with_ui(&w, |ui| search_edited(ui, &t)));
    let w = ui.as_weak();
    ui.on_asset_card_chosen(move |i| with_ui(&w, |ui| card_chosen(ui, i)));
    let w = ui.as_weak();
    ui.on_asset_show_in_files(move || with_ui(&w, show_in_files));
    let w = ui.as_weak();
    ui.on_asset_open_3d(move || with_ui(&w, open_3d));
    let w = ui.as_weak();
    ui.on_asset_copy(move |t| with_ui(&w, |ui| copy(ui, &t)));
    let w = ui.as_weak();
    ui.on_asset_make_pictures(move || with_ui(&w, make_pictures));
    ui.on_asset_stop_pictures(|| with_state(|s| s.stop_pictures.store(true, Ordering::Relaxed)));
}

/// A game was opened: the asset explorer starts over (and is there for GTA V only).
pub(crate) fn game_opened(ui: &AppWindow) {
    let available = with_app(|a| a.game_dir.as_deref().is_some_and(has_assets));
    with_state(|s| {
        s.stop_pictures.store(true, Ordering::Relaxed);
        *s = State { current: s.current, ..State::default() };
    });
    ui.set_assets_available(available);
    ui.set_asset_selected(-1);
    if ui.get_section() >= SECTION_VEHICLES {
        section_chosen(ui, if available { ui.get_section() } else { SECTION_FILES });
    }
}

fn has_assets(dir: &Path) -> bool {
    detect::is_gta5_dir(dir) && !is_rdr2_dir(dir) && !is_gta4_dir(dir)
}

fn section_chosen(ui: &AppWindow, section: i32) {
    ui.set_section(section);
    let Some(category) = category_of(section) else { return };
    with_state(|s| s.current = category);
    let Some(dir) = with_app(|a| a.game_dir.clone()).filter(|d| has_assets(d)) else {
        ui.set_asset_state(STATE_UNAVAILABLE);
        return;
    };
    let (fresh, reading) = with_shelf(|s| (s.game.as_deref() == Some(dir.as_path()), s.reading));
    if fresh {
        show_shelf(ui);
    } else if reading {
        ui.set_asset_state(STATE_READING);
    } else {
        read_catalogue(ui, category, dir);
    }
}

/// Puts the current shelf on the page: its chips, search and cards.
fn show_shelf(ui: &AppWindow) {
    ui.set_asset_search(with_shelf(|s| s.search.clone()).into());
    show_chips(ui);
    show_dlcs(ui);
    apply_filter(ui);
}

fn read_catalogue(ui: &AppWindow, category: Category, dir: PathBuf) {
    with_shelf(|s| s.reading = true);
    ui.set_asset_state(STATE_READING);
    ui.set_asset_selected(-1);
    let keys = with_app(|a| a.keys.clone());
    let w = ui.as_weak();
    std::thread::spawn(move || {
        let list = assets::catalogue(category, &dir, keys);
        log::info!("Asset explorer: {} {} in {}", list.len(), category.key(), dir.display());
        let _ = w.upgrade_in_event_loop(move |ui| catalogue_read(&ui, category, dir, list));
    });
}

fn catalogue_read(ui: &AppWindow, category: Category, dir: PathBuf, list: Vec<Asset>) {
    // Another game was opened meanwhile.
    if with_app(|a| a.game_dir.as_deref() != Some(dir.as_path())) {
        return;
    }
    let classes = class_counts(&list);
    let dlcs = dlc_counts(&list);
    with_state(|s| {
        s.shelves[category.index()] =
            Shelf { game: Some(dir), list: Arc::new(list), classes, dlcs, ..Shelf::default() };
    });
    if current() == category {
        show_shelf(ui);
    }
}

/// The classes of `list` and how many each has, most common first.
pub(crate) fn class_counts(list: &[Asset]) -> Vec<(String, usize)> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for v in list {
        *counts.entry(v.class.as_str()).or_default() += 1;
    }
    let mut out: Vec<(String, usize)> = counts.into_iter().map(|(c, n)| (c.to_owned(), n)).collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}

fn show_chips(ui: &AppWindow) {
    let (chips, chip): (Vec<AssetChip>, usize) = with_shelf(|s| {
        let all = AssetChip { label: "".into(), count: s.list.len() as i32 };
        let chips = std::iter::once(all)
            .chain(s.classes.iter().map(|(c, n)| AssetChip { label: c.into(), count: *n as i32 }))
            .collect();
        (chips, s.chip)
    });
    ui.set_asset_chips(ModelRc::new(VecModel::from(chips)));
    ui.set_asset_chip(chip as i32);
}

/// The DLC packs the assets of `list` come from and how many each brings:
/// the base game first, then the packs by name.
pub(crate) fn dlc_counts(list: &[Asset]) -> Vec<(Option<String>, usize)> {
    let mut counts: HashMap<Option<&str>, usize> = HashMap::new();
    for v in list {
        *counts.entry(v.dlc()).or_default() += 1;
    }
    let mut out: Vec<(Option<String>, usize)> = counts.into_iter().map(|(d, n)| (d.map(str::to_owned), n)).collect();
    out.sort_by(|a, b| a.0.as_deref().map(str::to_lowercase).cmp(&b.0.as_deref().map(str::to_lowercase)));
    out
}

/// The DLC choices: the base game gets an empty name (the page writes "Base game").
fn show_dlcs(ui: &AppWindow) {
    let (dlcs, dlc): (Vec<AssetChip>, usize) = with_shelf(|s| {
        let dlcs = s
            .dlcs
            .iter()
            .map(|(d, n)| AssetChip { label: d.clone().unwrap_or_default().into(), count: *n as i32 })
            .collect();
        (dlcs, s.dlc)
    });
    ui.set_asset_dlcs(ModelRc::new(VecModel::from(dlcs)));
    ui.set_asset_dlc(dlc as i32);
}

fn dlc_chosen(ui: &AppWindow, index: i32) {
    with_shelf(|s| s.dlc = usize::try_from(index).unwrap_or(0));
    ui.set_asset_dlc(index);
    apply_filter(ui);
}

fn chip_chosen(ui: &AppWindow, index: i32) {
    with_shelf(|s| s.chip = usize::try_from(index).unwrap_or(0));
    ui.set_asset_chip(index);
    apply_filter(ui);
}

fn search_edited(ui: &AppWindow, text: &str) {
    with_shelf(|s| s.search = text.trim().to_owned());
    apply_filter(ui);
}

/// Whether `v` matches a search: part of its name or display name, or
/// its hash (`0x…` or decimal).
pub(crate) fn matches(v: &Asset, search: &str) -> bool {
    if search.is_empty() {
        return true;
    }
    let needle = search.to_lowercase();
    if v.name.to_lowercase().contains(&needle) || v.title.to_lowercase().contains(&needle) {
        return true;
    }
    let hash = v.hash();
    let hex = needle.strip_prefix("0x").and_then(|h| u32::from_str_radix(h, 16).ok());
    hex == Some(hash) || needle.parse::<i64>().is_ok_and(|n| n == i64::from(hash) || n == i64::from(hash as i32))
}

fn apply_filter(ui: &AppWindow) {
    let (list, shown) = with_shelf(|s| {
        let class = s.chip.checked_sub(1).and_then(|i| s.classes.get(i)).map(|(c, _)| c.clone());
        let dlc = s.dlc.checked_sub(1).and_then(|i| s.dlcs.get(i)).map(|(d, _)| d.as_deref());
        let shown: Vec<usize> = (0..s.list.len())
            .filter(|&i| {
                let v = &s.list[i];
                class.as_ref().is_none_or(|c| &v.class == c)
                    && dlc.is_none_or(|d| v.dlc() == d)
                    && matches(v, &s.search)
            })
            .collect();
        s.shown = Rc::new(shown);
        s.selected = None;
        (s.list.clone(), s.shown.clone())
    });
    ui.set_asset_total(list.len() as i32);
    ui.set_asset_state(if shown.is_empty() { STATE_NO_MATCH } else { STATE_SHOWN });
    ui.set_asset_cards(ModelRc::new(CardModel::new(list.clone(), shown.clone())));
    ui.set_asset_selected(-1);
    ui.set_asset_missing_pictures(missing(&list, &shown).len() as i32);
}

/// The shown assets with a model but no picture yet.
fn missing(list: &[Asset], shown: &[usize]) -> Vec<Asset> {
    let Some(category) = shown.first().map(|&i| list[i].category) else { return Vec::new() };
    let cached = cached_names(category);
    shown
        .iter()
        .map(|&i| &list[i])
        .filter(|a| {
            a.model_path.is_some() && !cached.contains(&file_name(&a.name)) && embedded(a.category, &a.name).is_none()
        })
        .cloned()
        .collect()
}

fn file_name(name: &str) -> String {
    format!("{}.webp", name.to_ascii_lowercase())
}

fn relative(category: Category, name: &str) -> String {
    thumbs::relative_path(GAME, category, name).to_string_lossy().replace('\\', "/")
}

/// The pictures of `category` made on this computer, by file name.
fn cached_names(category: Category) -> HashSet<String> {
    let Some(dir) = thumbs::cache_root().map(|r| r.join(GAME).join(category.key())) else { return HashSet::new() };
    let Ok(entries) = std::fs::read_dir(dir) else { return HashSet::new() };
    entries.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()
}

fn cached_file(category: Category, name: &str) -> Option<PathBuf> {
    Some(thumbs::cache_root()?.join(relative(category, name))).filter(|p| p.is_file())
}

fn embedded(category: Category, name: &str) -> Option<&'static [u8]> {
    static BY_PATH: OnceLock<HashMap<&'static str, &'static [u8]>> = OnceLock::new();
    BY_PATH.get_or_init(|| EMBEDDED.iter().copied().collect()).get(relative(category, name).as_str()).copied()
}

/// The preview picture of an asset: made on this computer, else shipped.
fn picture(category: Category, name: &str) -> Option<Image> {
    let cached = cached_file(category, name).and_then(|f| std::fs::read(f).ok());
    let data = cached.as_deref().or_else(|| embedded(category, name))?;
    let p = openrage_app::pictures::decode("picture.webp", data).ok()?;
    Some(Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&p.rgba, p.width, p.height)))
}

/// The cards of the shown assets. Pictures are decoded when a card comes
/// into view, and only the recent ones are kept.
struct CardModel {
    list: Arc<Vec<Asset>>,
    shown: Rc<Vec<usize>>,
    pictures: RefCell<HashMap<usize, Option<Image>>>,
    notify: ModelNotify,
}

/// Pictures kept decoded at most.
const KEPT_PICTURES: usize = 240;

impl CardModel {
    fn new(list: Arc<Vec<Asset>>, shown: Rc<Vec<usize>>) -> Self {
        Self { list, shown, pictures: RefCell::default(), notify: ModelNotify::default() }
    }

    fn picture(&self, index: usize) -> Option<Image> {
        let mut cache = self.pictures.borrow_mut();
        if cache.len() > KEPT_PICTURES {
            cache.clear();
        }
        let a = &self.list[index];
        cache.entry(index).or_insert_with(|| picture(a.category, &a.name)).clone()
    }
}

impl Model for CardModel {
    type Data = AssetCard;

    fn row_count(&self) -> usize {
        self.shown.len()
    }

    fn row_data(&self, row: usize) -> Option<AssetCard> {
        let index = *self.shown.get(row)?;
        let v = &self.list[index];
        let picture = self.picture(index);
        Some(AssetCard {
            name: v.name.as_str().into(),
            title: v.title.as_str().into(),
            class: v.class.as_str().into(),
            info: v.info.as_str().into(),
            has_picture: picture.is_some(),
            picture: picture.unwrap_or_default(),
        })
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
}

fn fields(list: &[(String, String)]) -> ModelRc<AssetField> {
    let rows: Vec<AssetField> =
        list.iter().map(|(k, v)| AssetField { key: k.as_str().into(), value: v.as_str().into() }).collect();
    ModelRc::new(VecModel::from(rows))
}

/// The identifying rows of the detail column (keys are labelled in Slint):
/// the hash of the name, then the asset's own rows (files, handling …).
pub(crate) fn id_rows(v: &Asset) -> Vec<(String, String)> {
    let hash = v.hash();
    let mut rows = vec![
        ("hash".to_owned(), format!("0x{hash:08X}")),
        ("unsigned".to_owned(), hash.to_string()),
        ("signed".to_owned(), (hash as i32).to_string()),
    ];
    rows.extend(v.ids.iter().cloned());
    rows
}

fn stat_rows(v: &Asset) -> Vec<AssetStat> {
    v.stats
        .iter()
        .map(|(key, value, unit)| AssetStat {
            label: (*key).into(),
            value: value.as_str().into(),
            unit: (*unit).into(),
        })
        .collect()
}

fn card_chosen(ui: &AppWindow, row: i32) {
    let asset = with_shelf(|s| {
        s.selected = usize::try_from(row).ok().filter(|&r| r < s.shown.len());
        s.selected.map(|r| s.list[s.shown[r]].clone())
    });
    ui.set_asset_selected(if asset.is_some() { row } else { -1 });
    let Some(v) = asset else { return };
    show_detail(ui, &v);
}

fn show_detail(ui: &AppWindow, v: &Asset) {
    ui.set_asset_detail_name(v.name.as_str().into());
    ui.set_asset_detail_has_model(v.model_path.is_some());
    ui.set_asset_detail_title(v.title.as_str().into());
    let tags: Vec<slint::SharedString> = tags(v).into_iter().map(Into::into).collect();
    ui.set_asset_detail_tags(ModelRc::new(VecModel::from(tags)));
    let pic = picture(v.category, &v.name);
    ui.set_asset_detail_has_picture(pic.is_some());
    ui.set_asset_detail_picture(pic.unwrap_or_default());
    ui.set_asset_detail_stats(ModelRc::new(VecModel::from(stat_rows(v))));
    ui.set_asset_detail_ids(fields(&id_rows(v)));
    ui.set_asset_detail_meta(fields(&v.fields));
    ui.set_asset_detail_handling(fields(&v.extra));
}

/// The tags under the name: class and second tag (once when they are the same).
pub(crate) fn tags(v: &Asset) -> Vec<&str> {
    let mut out: Vec<&str> = vec![&v.class, &v.info];
    out.retain(|t| !t.is_empty());
    out.dedup();
    out
}

fn selected_asset() -> Option<Asset> {
    with_shelf(|s| s.selected.map(|r| s.list[s.shown[r]].clone()))
}

fn show_in_files(ui: &AppWindow) {
    let Some(v) = selected_asset() else { return };
    let path = v.model_path.unwrap_or(v.meta_path);
    ui.set_section(SECTION_FILES);
    show_in_folder(ui, &path);
}

/// Opens the selected asset's model in a 3D viewer window.
/// Opens the chosen asset in the 3D view as its picture shows it: with the
/// textures beside it, the weapon tints, the paint and, for weapons, the
/// parts at their bones. It loads in the background.
fn open_3d(ui: &AppWindow) {
    let Some(v) = selected_asset().filter(|v| v.model_path.is_some()) else { return };
    let Some((game_dir, keys)) = with_app(|a| a.game_dir.clone().map(|d| (d, a.keys.clone()))) else { return };
    ui.set_status(format!("Opening {} …", v.name).into());
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let result = load(&game_dir, keys, &v);
        let _ = weak.upgrade_in_event_loop(move |ui| match result {
            Ok(preview) => show_in_3d(&ui, &v, preview),
            Err(e) => crate::show_error(&ui, format!("Cannot open {}: {e:#}", v.name)),
        });
    });
}

/// Opens a viewer on `preview`, dressed like the picture of `v`.
fn show_in_3d(ui: &AppWindow, v: &Asset, preview: Arc<ModelPreview>) {
    if let Ok(mut look) = preview.look.write() {
        paint::apply(&preview.loaded, &mut look, v.paint, None);
    }
    let path = v.model_path.clone().unwrap_or_default();
    let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
    let (icon, tint) = crate::badges::icon(&name, ItemKind::Resource);
    let labels =
        crate::viewer::Labels { heading: name, path, icon: icon.into(), tint, rows: slint::ModelRc::default() };
    let rest = rest_pose(&preview, v.category);
    crate::viewer::open_posed(ui, crate::viewer::Content::Model(preview), labels, None, rest);
    ui.set_status(slint::SharedString::new());
}

fn copy(ui: &AppWindow, text: &str) {
    let msg = match copy_to_clipboard(text) {
        Ok(()) => format!("Copied {text}"),
        Err(e) => format!("Cannot copy to the clipboard: {e}"),
    };
    ui.set_status(msg.into());
}

/// Makes the missing pictures of the shown assets on this computer, into
/// the cache folder (after a game update brought new ones; the props).
fn make_pictures(ui: &AppWindow) {
    let Some(root) = thumbs::cache_root() else { return };
    let (Some(dir), keys) = with_app(|a| (a.game_dir.clone(), a.keys.clone())) else { return };
    let todo = with_shelf(|s| missing(&s.list, &s.shown));
    let stop = Arc::new(AtomicBool::new(false));
    with_state(|s| s.stop_pictures = stop.clone());
    ui.set_asset_pictures_running(true);
    ui.set_asset_pictures_done(0);
    ui.set_asset_pictures_total(todo.len() as i32);
    let w = ui.as_weak();
    std::thread::spawn(move || {
        let progress = |n: usize| {
            let _ = w.upgrade_in_event_loop(move |ui| ui.set_asset_pictures_done(n as i32));
        };
        make_all(&dir, keys, &todo, &root, &stop, progress);
        let _ = w.upgrade_in_event_loop(|ui| {
            ui.set_asset_pictures_running(false);
            apply_filter(&ui);
        });
    });
}

/// Pictures loaded at once: models are read side by side, drawn one by one.
const BATCH: usize = 8;

/// Renders the pictures of `todo` into `root` (`gta5/<category>/<name>.webp`),
/// calling `progress` with the number done, until `stop` is set.
fn make_all(
    game_dir: &Path,
    keys: Option<Arc<GtaVKeys>>,
    todo: &[Asset],
    root: &Path,
    stop: &AtomicBool,
    progress: impl Fn(usize),
) {
    let mut done = 0;
    for batch in todo.chunks(BATCH) {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let loaded: Vec<_> = batch.par_iter().map(|v| (v, load(game_dir, keys.clone(), v))).collect();
        for (v, model) in loaded {
            let written = model.and_then(|m| render_picture(m, v)).and_then(|webp| write(root, v, &webp));
            if let Err(e) = written {
                log::warn!("Preview picture of {}: {e:#}", v.name);
            }
            done += 1;
            progress(done);
        }
    }
}

fn load(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, v: &Asset) -> anyhow::Result<Arc<ModelPreview>> {
    Ok(Arc::new(model_preview(openrage_app::assets::dress::load(game_dir, keys, v)?)))
}

fn write(root: &Path, v: &Asset, data: &[u8]) -> anyhow::Result<()> {
    let file = root.join(relative(v.category, &v.name));
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(file, data)?;
    Ok(())
}

/// What paint and glass are for the GPU's studio light.
const KINDS: Kinds = Kinds { paint: crate::gpu::PAINT, glass: crate::gpu::GLASS };

/// The preview picture of `v` from its model: its paint (vehicles), studio
/// light, cropped to the model; WebP.
fn render_picture(preview: Arc<ModelPreview>, v: &Asset) -> anyhow::Result<Vec<u8>> {
    let mut look = preview.loaded.default_look();
    paint::apply(&preview.loaded, &mut look, v.paint, Some(KINDS));
    let (lo, hi) = openrage_app::render::bounds(&preview.loaded, &look.parts).context("nothing to show")?;
    let camera = openrage_app::render::orbit_camera(lo, hi, thumbs::view(v.category));
    let skin = rest_pose(&preview, v.category);
    // Weapons lie in the air, seen from the side: no ground for a shadow.
    let shadow = v.category != Category::Weapons;
    let scene = crate::thumb_shadow::Scene { preview: &preview, look: &look, skin: skin.as_deref(), bounds: (lo, hi) };
    let rgba =
        crate::thumb_shadow::render(&scene, &camera, shadow, thumbs::RENDER).context("no usable graphics card")?;
    let small = thumbs::fit(&rgba, thumbs::RENDER, thumbs::SIZE, thumbs::MARGIN);
    thumbs::encode_webp(&small, thumbs::SIZE.0, thumbs::SIZE.1)
}

/// Weapons keep each part at its bone: their skeleton's rest pose places them.
fn rest_pose(preview: &ModelPreview, category: Category) -> Option<Vec<rage_formats::math::Mat4>> {
    let skeleton = preview.loaded.skeleton.as_ref().filter(|_| category == Category::Weapons)?;
    Some(skeleton.world_transforms())
}

/// What `--thumbs` was asked for.
struct ThumbsArgs {
    root: PathBuf,
    categories: Vec<Category>,
    only: Vec<String>,
    missing: bool,
}

fn thumbs_args(args: &[String]) -> anyhow::Result<ThumbsArgs> {
    let values = |flag: &str| args.windows(2).filter(|w| w[0] == flag).map(|w| w[1].clone()).collect::<Vec<_>>();
    let is_value = |i: usize| i > 0 && matches!(args[i - 1].as_str(), "--only" | "--category");
    let root = match args.iter().enumerate().find(|(i, a)| !a.starts_with("--") && !is_value(*i)) {
        Some((_, out)) => PathBuf::from(out),
        None => thumbs::cache_root().context("no cache folder")?,
    };
    let mut categories = Vec::new();
    for key in values("--category") {
        categories.push(Category::from_key(&key).with_context(|| format!("no category {key}"))?);
    }
    if categories.is_empty() {
        categories = SHIPPED.to_vec();
    }
    Ok(ThumbsArgs { root, categories, only: values("--only"), missing: args.iter().any(|a| a == "--missing") })
}

/// `openrage-gui --thumbs [<folder>] [--category <vehicles|weapons|peds|props>]…
/// [--missing] [--only <name>]…`: makes the preview pictures of the
/// configured GTA V game without opening a window (for the set shipped with
/// the program: `crates/openrage-gui/thumbs`; without `--category` the
/// vehicles, weapons and peds). Default folder: the cache, which the asset
/// explorer reads first.
pub(crate) fn thumbs_command(args: &[String]) -> anyhow::Result<()> {
    let cfg = Config::load();
    let dir = cfg.default_game.clone().or(cfg.game_dir.clone()).filter(|d| has_assets(d));
    let dir = dir.context("the default game is no GTA V (Settings → Game)")?;
    let keys = load_keys()?;
    let a = thumbs_args(args)?;
    for category in &a.categories {
        let todo: Vec<Asset> = assets::catalogue(*category, &dir, keys.clone())
            .into_iter()
            .filter(|v| {
                v.model_path.is_some() && (a.only.is_empty() || a.only.iter().any(|o| o.eq_ignore_ascii_case(&v.name)))
            })
            .filter(|v| !a.missing || !a.root.join(relative(v.category, &v.name)).exists())
            .collect();
        let started = std::time::Instant::now();
        let total = todo.len();
        make_all(&dir, keys.clone(), &todo, &a.root, &AtomicBool::new(false), |n| eprint!("\r{n} / {total}"));
        let secs = started.elapsed().as_secs_f32();
        eprintln!("\n{total} {} drawn into {} ({secs:.0} s)", category.key(), a.root.display());
    }
    Ok(())
}
