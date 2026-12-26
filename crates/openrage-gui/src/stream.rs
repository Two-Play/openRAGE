//! Loading the details of a game's map around the camera, in the background:
//! GTA VI's levels of detail, or what stands within a radius (GTA V, GTA IV).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Condvar, Mutex};

use openrage_app::gta6_world::{Close, Loaded, Lod, Quality};
use openrage_app::models::Look;
use openrage_app::render;
use openrage_app::world::Levels;
use rage_formats::math::Mat4;
use rayon::prelude::*;

use crate::ModelPreview;

mod around;
pub use around::Around;

/// Models loaded before the picture is renewed.
const AT_ONCE: usize = 96;
/// Map files read before the picture is renewed.
const FILES_AT_ONCE: usize = 200;
/// How many models that are not drawn are kept.
const KEPT: usize = 1500;

/// Models with their places, as a scene draws them.
pub type Drawn = Vec<(Arc<ModelPreview>, Look, Vec<Mat4>)>;

/// Nearer than this, models get their best textures (metres).
const UP_CLOSE: f32 = 70.0;

/// Where the camera is, and how far things are in detail.
pub type From = ([f32; 3], f32);

/// What to draw from a place, and what to load for it.
#[derive(Default)]
pub struct Plan {
    /// Models loaded by now, with their places.
    pub draw: HashMap<u32, Vec<Mat4>>,
    /// Models not loaded yet, the most wanted first.
    pub wanted: Vec<u32>,
    /// Loaded models that are not drawn yet because others they are shown with are still loading:
    /// they are not idle.
    pub waiting: Vec<u32>,
    /// There is more to read before all is known.
    pub more: bool,
    /// GTA VI: the level of detail each drawn model is placed as.
    pub levels: HashMap<u32, u8>,
}

/// What a stream shows around the camera: GTA VI's levels of detail
/// ([`Whole`]) or what stands within a radius ([`Around`]).
pub trait Source: Send {
    /// How far the camera moves before it is planned for again (metres).
    fn step(&self) -> f32 {
        2.0
    }
    /// How many models that are not drawn are kept.
    fn kept(&self) -> usize {
        KEPT
    }
    /// What to draw from `from`, with the models `loaded` by now; those that `failed` are not wanted again.
    fn plan(&mut self, from: &From, loaded: &dyn Fn(u32) -> bool, failed: &dyn Fn(u32) -> bool) -> Plan;
    /// The models, ready to be drawn; those that cannot be read are left out.
    fn load(&self, models: &[u32]) -> Vec<(u32, Arc<ModelPreview>)>;
    /// Whether models near the camera can get better textures ([`Source::load_better`]).
    fn sharpens(&self) -> bool {
        false
    }
    /// Better versions of models near the camera.
    fn load_better(&self, _models: &[u32]) -> Vec<(u32, Arc<ModelPreview>)> {
        Vec::new()
    }
    /// Which levels of detail to show from the next round on.
    fn set_levels(&mut self, _levels: Levels) {}
    /// Whether the decal shader of RDR2's wet mud means wet ground here
    /// (GTA VI draws coloured dirt with it).
    fn wet_tracks(&self) -> bool {
        true
    }
}

#[derive(Default)]
struct Wish {
    from: Option<From>,
    /// Other levels of detail to show, when they were changed.
    levels: Option<Levels>,
    /// Whether to tint models by their level of detail, when that was changed.
    level_colours: Option<bool>,
    stop: bool,
}

/// The thread that loads; ends when this is dropped.
pub struct Stream {
    wish: Arc<(Mutex<Wish>, Condvar)>,
    last: Option<From>,
    /// How far the camera moves before the thread hears of it.
    step: f32,
}

impl Stream {
    /// Starts with `far`, models always kept. `show` gets what to draw
    /// and whether there is more to come; it is called from the thread.
    pub fn start(
        mut source: impl Source + 'static,
        far: HashMap<u32, Arc<ModelPreview>>,
        show: impl Fn(Drawn, bool) -> bool + Send + 'static,
    ) -> Self {
        let wish = Arc::new((Mutex::new(Wish::default()), Condvar::new()));
        let theirs = Arc::clone(&wish);
        let step = source.step();
        std::thread::spawn(move || {
            let work = move || work(&mut source, far, &theirs, &show);
            match LOADING.as_ref() {
                Some(pool) => pool.install(work),
                None => work(),
            }
            // A round that was loading when the stream was stopped has uploaded its models since.
            crate::gpu::release_unused();
        });
        Self { wish, last: None, step }
    }

    /// The camera is here now; things are in detail `range` times as far as
    /// in the game.
    pub fn look_from(&mut self, eye: [f32; 3], range: f32) {
        // Small steps change nothing.
        let step = self.step;
        let moved =
            |(from, r): &From| *r != range || (0..3).map(|k| (from[k] - eye[k]).powi(2)).sum::<f32>() > step * step;
        if self.last.as_ref().is_none_or(moved) {
            self.last = Some((eye, range));
            let (lock, changed) = &*self.wish;
            lock.lock().unwrap_or_else(|e| e.into_inner()).from = Some((eye, range));
            changed.notify_one();
        }
    }
}

impl Stream {
    /// What is around the camera has changed though the camera has not moved: it is asked for again.
    pub fn look_again(&mut self) {
        if let Some((eye, range)) = self.last.take() {
            self.look_from(eye, range);
        }
    }

    /// Shows other levels of detail from the next round on.
    pub fn set_levels(&mut self, levels: Levels) {
        self.wish.0.lock().unwrap_or_else(|e| e.into_inner()).levels = Some(levels);
        self.look_again();
    }
}

impl Stream {
    /// Tints the models by the level of detail they are placed as, or not,
    /// from the next round on: for finding mistakes in the levels.
    pub fn set_level_colours(&mut self, on: bool) {
        self.wish.0.lock().unwrap_or_else(|e| e.into_inner()).level_colours = Some(on);
        self.look_again();
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let (lock, changed) = &*self.wish;
        lock.lock().unwrap_or_else(|e| e.into_inner()).stop = true;
        changed.notify_one();
    }
}

struct Kept {
    preview: Arc<ModelPreview>,
    look: Look,
    /// When it was drawn last.
    drawn: u64,
    /// Always kept.
    far: bool,
    /// With its best textures.
    best: bool,
}

/// How a model looks in a scene: with water, lamps and wet ground told from
/// the rest; `wet_tracks` where the game's decals of wet mud mean that (RDR2).
pub fn scene_look(preview: &ModelPreview, wet_tracks: bool) -> Look {
    let mut look = preview.loaded.default_look();
    let name = preview.name.to_ascii_lowercase();
    // GTA VI: boxes marking where water plants grow, which the game does not draw.
    let volume = name.contains("waterveg");
    // Named as water, but a prop: a crate of water bottles, a water cooler.
    let water = name.contains("water") && !volume && !name.starts_with("prop_");
    let kind = ModelKind { water, volume, wet_tracks };
    for (slot, l) in preview.loaded.materials.iter().zip(look.materials.iter_mut()) {
        material_look(slot, l, &kind);
    }
    look
}

/// What a model's name and its game say about how its materials look.
struct ModelKind {
    /// Named as water: untextured materials are water.
    water: bool,
    /// Marks where water plants grow: untextured materials are not drawn.
    volume: bool,
    wet_tracks: bool,
}

/// How one material of a model looks in a scene.
fn material_look(
    slot: &openrage_app::models::MaterialSlot,
    l: &mut openrage_app::models::MaterialLook,
    kind: &ModelKind,
) {
    let shader = rage_formats::names::value(slot.name_hash);
    if kind.volume && !slot.textured {
        l.visible = false;
    } else if shader.starts_with("water") || (!slot.textured && kind.water) {
        l.tint = [0.16, 0.3, 0.36, crate::gpu::WATER];
    } else if !slot.textured {
        // A colour the game computes; what lies on others would hide them.
        l.visible = !shader.contains("decal");
        l.tint = [0.45, 0.45, 0.44, 1.0];
    } else if shader.contains("emissive") {
        l.tint[3] = crate::gpu::LAMP;
    } else if kind.wet_tracks && rage_formats::shaders::is_wetness(slot.name_hash) {
        l.tint[3] = crate::gpu::WET;
    } else if rage_formats::shaders::is_backdrop(slot.name_hash) {
        l.tint[3] = crate::gpu::BACKDROP;
    }
}

/// Whether a placement is near the camera.
fn near_to(eye: &[f32; 3], place: &Mat4) -> bool {
    (0..3).map(|k| (place[12 + k] - eye[k]).powi(2)).sum::<f32>() < UP_CLOSE * UP_CLOSE
}

/// Models ready to be drawn. What can be done here is not done while a
/// picture is drawn.
pub fn ready(loaded: Vec<Loaded>) -> Vec<(u32, Arc<ModelPreview>)> {
    let prepare = |(m, name, mut loaded): Loaded| {
        let materials = render::Materials::new(&loaded);
        let look = std::sync::RwLock::new(loaded.default_look());
        loaded.forget_shared();
        (m, Arc::new(ModelPreview { loaded, look, materials, name }))
    };
    let (keys, previews): (Vec<u32>, Vec<Arc<ModelPreview>>) = loaded.into_par_iter().map(prepare).unzip();
    crate::gpu::prepare(&previews);
    keys.into_iter().zip(previews).collect()
}

fn kept(preview: Arc<ModelPreview>, far: bool, wet_tracks: bool) -> Kept {
    Kept { look: scene_look(&preview, wet_tracks), preview, drawn: 0, far, best: false }
}

/// GTA VI's whole map: its levels of detail, and the close objects of the map files near the camera.
pub struct Whole {
    lod: Arc<Lod>,
    levels: Levels,
    close: HashMap<u32, Close>,
    /// Wanted models that are only seen from afar: their textures can be small.
    afar: HashSet<u32>,
}

impl Whole {
    pub fn new(lod: Arc<Lod>) -> Self {
        Self { lod, levels: Levels::Auto, close: HashMap::new(), afar: HashSet::new() }
    }
}

impl Source for Whole {
    fn plan(&mut self, (eye, range): &From, loaded: &dyn Fn(u32) -> bool, failed: &dyn Fn(u32) -> bool) -> Plan {
        let near = self.lod.near(eye, *range);
        self.close.retain(|file, _| near.contains(file));
        let more = read_close_files(&self.lod, &mut self.close, &near);
        let cut = self.lod.cut_as(self.levels, eye, *range, (loaded, failed), self.close.values());
        self.afar = cut.wanted[cut.near..].iter().copied().collect();
        Plan { draw: cut.draw, wanted: cut.wanted, more, levels: cut.levels, ..Plan::default() }
    }

    fn load(&self, models: &[u32]) -> Vec<(u32, Arc<ModelPreview>)> {
        let (afar, near): (Vec<u32>, Vec<u32>) = models.iter().partition(|m| self.afar.contains(m));
        // Made ready apart: what is seen from afar stays for long, and what
        // is made ready together shares its buffers on the graphics card.
        let mut loaded = ready(self.lod.load(&near, Quality::Near, &|_, _| {}));
        loaded.extend(ready(self.lod.load(&afar, Quality::Far, &|_, _| {})));
        loaded
    }

    fn sharpens(&self) -> bool {
        true
    }

    fn load_better(&self, models: &[u32]) -> Vec<(u32, Arc<ModelPreview>)> {
        ready(self.lod.load(models, Quality::Close, &|_, _| {}))
    }

    fn set_levels(&mut self, levels: Levels) {
        self.levels = levels;
    }

    fn wet_tracks(&self) -> bool {
        false
    }
}

/// The models the thread keeps, and those it could not read.
struct Worker {
    models: HashMap<u32, Kept>,
    /// Models that cannot be read are not tried again.
    failed: HashSet<u32>,
    turn: u64,
    /// Models are tinted by their level of detail.
    level_colours: bool,
}

/// What a round loads after the picture is shown.
#[derive(Debug, Default, PartialEq)]
struct Next {
    wanted: Vec<u32>,
    better: Vec<u32>,
    /// Another round follows without the camera moving.
    more: bool,
}

impl Worker {
    fn new(far: HashMap<u32, Arc<ModelPreview>>) -> Self {
        // Only GTA VI keeps models from the start, and has no wet tracks.
        let models = far.into_iter().map(|(m, p)| (m, kept(p, true, false))).collect();
        Self { models, failed: HashSet::new(), turn: 0, level_colours: false }
    }

    /// A round from the camera: what to draw now, and what to load next.
    fn plan(&mut self, source: &mut dyn Source, from: &From) -> (Drawn, Next) {
        self.turn += 1;
        let (models, failed) = (&self.models, &self.failed);
        let plan = source.plan(from, &|m| models.contains_key(&m), &|m| failed.contains(&m));
        for m in &plan.waiting {
            if let Some(kept) = self.models.get_mut(m) {
                kept.drawn = self.turn;
            }
        }
        let (mut drawn, mut better) = drawn_models(&mut self.models, plan.draw, &from.0, self.turn);
        if self.level_colours {
            colour_levels(&mut drawn, &plan.levels, |preview| {
                self.models.iter().find(|(_, k)| Arc::ptr_eq(&k.preview, preview)).map(|(m, _)| *m)
            });
        }
        let wanted: Vec<u32> = plan.wanted.into_iter().take(AT_ONCE).collect();
        if !source.sharpens() {
            better.clear();
        }
        better.truncate(if wanted.is_empty() { AT_ONCE } else { 8 });
        let more = plan.more || !wanted.is_empty() || !better.is_empty();
        (drawn, Next { wanted, better, more })
    }

    /// Forgets idle models, then loads the next ones.
    fn load(&mut self, source: &dyn Source, next: &Next) {
        drop_idle(&mut self.models, self.turn, source.kept());
        load_models(source, &mut self.models, &mut self.failed, (&next.wanted, &next.better), self.turn);
    }
}

/// The threads streams load with: all but two, which are left to draw the
/// pictures while they load.
static LOADING: std::sync::LazyLock<Option<rayon::ThreadPool>> = std::sync::LazyLock::new(|| {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(2).max(1));
    rayon::ThreadPoolBuilder::new().num_threads(threads).thread_name(|i| format!("stream-{i}")).build().ok()
});

fn work(
    source: &mut dyn Source,
    far: HashMap<u32, Arc<ModelPreview>>,
    wish: &(Mutex<Wish>, Condvar),
    show: &dyn Fn(Drawn, bool) -> bool,
) {
    let mut worker = Worker::new(far);
    let mut from = None;
    let mut more = false;
    loop {
        if !wait_for_wish(wish, &mut from, more) {
            return;
        }
        if let Some(levels) = wish.0.lock().unwrap_or_else(|e| e.into_inner()).levels.take() {
            source.set_levels(levels);
        }
        if let Some(on) = wish.0.lock().unwrap_or_else(|e| e.into_inner()).level_colours.take() {
            worker.level_colours = on;
        }
        let Some(at) = from else { continue };
        let (drawn, next) = worker.plan(source, &at);
        more = next.more;
        if !show(drawn, more) {
            return;
        }
        worker.load(source, &next);
    }
}

/// Waits until the camera moved or there is more to load; false when the stream is to stop.
fn wait_for_wish(wish: &(Mutex<Wish>, Condvar), from: &mut Option<From>, more: bool) -> bool {
    let (lock, changed) = wish;
    let mut now = lock.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        if now.stop {
            return false;
        }
        if let Some(wanted) = now.from.take() {
            *from = Some(wanted);
            return true;
        }
        if more {
            return true;
        }
        now = changed.wait(now).unwrap_or_else(|e| e.into_inner());
    }
}

/// Reads the next map files near the camera; true if there were any to read.
fn read_close_files(lod: &Lod, close: &mut HashMap<u32, Close>, near: &HashSet<u32>) -> bool {
    let unread: Vec<u32> = near.iter().filter(|f| !close.contains_key(f)).copied().take(FILES_AT_ONCE).collect();
    let files_left = !unread.is_empty();
    close.extend(lod.read(&unread));
    // A file that cannot be read stays away from the next round, too.
    for file in unread {
        close.entry(file).or_default();
    }
    files_left
}

/// The tint of a level of detail: close objects keep their colours, then
/// green (1), yellow (2), orange (3), red (4), and violet above.
fn level_colour(level: u8) -> Option<[f32; 3]> {
    match level {
        0 => None,
        1 => Some([0.45, 1.0, 0.45]),
        2 => Some([1.0, 1.0, 0.35]),
        3 => Some([1.0, 0.65, 0.3]),
        4 => Some([1.0, 0.35, 0.35]),
        _ => Some([0.8, 0.45, 1.0]),
    }
}

/// Tints what is drawn by its level of detail, for finding mistakes in the levels.
fn colour_levels(drawn: &mut Drawn, levels: &HashMap<u32, u8>, model_of: impl Fn(&Arc<ModelPreview>) -> Option<u32>) {
    for (preview, look, _) in drawn.iter_mut() {
        let level = model_of(preview).and_then(|m| levels.get(&m)).copied().unwrap_or(0);
        let Some(colour) = level_colour(level) else { continue };
        for material in &mut look.materials {
            for (c, tint) in material.tint.iter_mut().zip(colour) {
                *c *= tint;
            }
        }
    }
}

/// What to draw of the models kept, and those near the camera that could have better textures.
fn drawn_models(
    models: &mut HashMap<u32, Kept>,
    draw: HashMap<u32, Vec<Mat4>>,
    eye: &[f32; 3],
    turn: u64,
) -> (Drawn, Vec<u32>) {
    let mut better: Vec<u32> = Vec::new();
    let drawn: Drawn = draw
        .into_iter()
        .filter_map(|(m, places)| {
            let kept = models.get_mut(&m)?;
            kept.drawn = turn;
            if !kept.best && places.iter().any(|t| near_to(eye, t)) {
                better.push(m);
            }
            Some((Arc::clone(&kept.preview), kept.look.clone(), places))
        })
        .collect();
    (drawn, better)
}

/// The ones not drawn for longest go first, until `limit` are left of those not drawn.
fn drop_idle(models: &mut HashMap<u32, Kept>, turn: u64, limit: usize) {
    let mut idle: Vec<(u64, u32)> =
        models.iter().filter(|(_, k)| !k.far && k.drawn < turn).map(|(m, k)| (k.drawn, *m)).collect();
    if idle.len() > limit {
        idle.sort_unstable();
        for (_, m) in &idle[..idle.len() - limit] {
            models.remove(m);
        }
    }
}

/// Loads the `wanted` models and better versions of the `better` ones.
fn load_models(
    source: &dyn Source,
    models: &mut HashMap<u32, Kept>,
    failed: &mut HashSet<u32>,
    (wanted, better): (&[u32], &[u32]),
    turn: u64,
) {
    let loaded = source.load(wanted);
    for (m, preview) in source.load_better(better) {
        if let Some(kept) = models.get_mut(&m) {
            (kept.look, kept.preview, kept.best) = (scene_look(&preview, source.wet_tracks()), preview, true);
        }
    }
    // Those that could not be read again are not tried for ever.
    for m in better {
        if let Some(kept) = models.get_mut(m) {
            kept.best = true;
        }
    }
    failed.extend(wanted.iter().copied());
    for (m, preview) in loaded {
        failed.remove(&m);
        models.insert(m, Kept { drawn: turn, ..kept(preview, false, source.wet_tracks()) });
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod source_tests;
