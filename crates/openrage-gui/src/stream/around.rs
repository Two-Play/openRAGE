//! A map streamed around the camera (GTA V, RDR2, GTA IV): what stands
//! within a radius of it, and the low-detail stand-ins seen beyond.

use std::collections::HashMap;
use std::sync::Arc;

use openrage_app::world::{Levels, NearField};
use rage_formats::math::Mat4;

use super::{From, Plan, Source, ready};
use crate::ModelPreview;

/// How many models that are not drawn are kept: fewer than GTA VI's, as
/// every model here comes with all of its textures.
const KEPT: usize = 400;

/// The objects within `radius` of the camera, asked for again when the
/// camera has moved a quarter of it.
pub struct Around {
    field: Box<dyn NearField>,
    radius: f32,
    /// Model names by number, and numbers by name.
    pub(super) names: Vec<String>,
    pub(super) numbers: HashMap<String, u32>,
    /// Where the field was asked last and its revision then, and the models there with their places.
    asked: Option<(([f32; 3], u64), Places)>,
    /// The low-detail stand-ins among them, and how far away each takes over from finer ones.
    takes_over: HashMap<u32, f32>,
    /// The last picture with nothing missing, and where it was seen from: what
    /// left it stays drawn until what replaces it is loaded, so no holes open.
    settled: Option<([f32; 3], Places)>,
}

/// Models by number with their places.
type Places = HashMap<u32, Vec<Mat4>>;

impl Around {
    pub fn new(field: Box<dyn NearField>, radius: f32) -> Self {
        Self {
            field,
            radius,
            names: Vec::new(),
            numbers: HashMap::new(),
            asked: None,
            takes_over: HashMap::new(),
            settled: None,
        }
    }

    /// The number of a model's name.
    fn number(&mut self, name: String) -> u32 {
        if let Some(&n) = self.numbers.get(&name) {
            return n;
        }
        let n = self.names.len() as u32;
        self.names.push(name.clone());
        self.numbers.insert(name, n);
        n
    }

    /// The models near `eye` with their places, and the low-detail ones seen beyond.
    fn ask(&mut self, eye: [f32; 3]) -> HashMap<u32, Vec<Mat4>> {
        let mut places: HashMap<u32, Vec<Mat4>> = HashMap::new();
        for (name, at) in self.field.objects_near(eye, self.radius) {
            let n = self.number(name);
            places.entry(n).or_default().push(at);
        }
        self.takes_over.clear();
        for (name, at, from) in self.field.objects_far(eye, self.radius) {
            let n = self.number(name);
            places.entry(n).or_default().push(at);
            let reach = self.takes_over.entry(n).or_insert(0.0);
            *reach = reach.max(from);
        }
        places
    }
}

/// How far the nearest of the places is from `eye` (squared).
fn nearest(eye: &[f32; 3], places: &[Mat4]) -> f32 {
    places.iter().map(|t| (0..3).map(|k| (t[12 + k] - eye[k]).powi(2)).sum::<f32>()).fold(f32::MAX, f32::min)
}

fn distance(a: &[f32; 3], b: &[f32; 3]) -> f32 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt()
}

/// Adds the models of the settled picture that are not wanted here any more:
/// a stand-in stays until the detail it hands over to is there, and the other way round.
fn hold(draw: &mut Places, settled: &Places, places: &Places, loaded: &dyn Fn(u32) -> bool) {
    for (m, at) in settled {
        if !places.contains_key(m) && loaded(*m) {
            draw.insert(*m, at.clone());
        }
    }
}

impl Source for Around {
    fn step(&self) -> f32 {
        self.radius / 4.0
    }

    fn kept(&self) -> usize {
        KEPT
    }

    fn plan(&mut self, (eye, _): &From, loaded: &dyn Fn(u32) -> bool, failed: &dyn Fn(u32) -> bool) -> Plan {
        // Rounds that load more from the same place do not ask again.
        let now = (*eye, self.field.revision());
        if self.asked.as_ref().is_none_or(|(then, _)| *then != now) {
            let places = self.ask(*eye);
            self.asked = Some((now, places));
        }
        let Some((_, places)) = &self.asked else { return Plan::default() };
        // The ground first, then the nearest; a stand-in by how far beyond where it takes over
        // it is, so that distant land comes before the small things near it.
        let above = |m: u32| !self.names.get(m as usize).is_some_and(|n| self.field.is_ground(n));
        let ahead = |m: u32, at: &[Mat4]| nearest(eye, at).sqrt() - self.takes_over.get(&m).copied().unwrap_or(0.0);
        let mut wanted: Vec<(bool, f32, u32)> = places
            .iter()
            .filter(|(m, _)| !loaded(**m) && !failed(**m))
            .map(|(m, at)| (above(*m), ahead(*m, at), *m))
            .collect();
        wanted.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)));
        let mut draw: HashMap<u32, Vec<Mat4>> =
            places.iter().filter(|(m, _)| loaded(**m)).map(|(m, at)| (*m, at.clone())).collect();
        wanted.truncate(self.field.most().saturating_sub(draw.len()));
        if wanted.is_empty() {
            self.settled = Some((*eye, draw.clone()));
        } else if let Some((seen, before)) = &self.settled
            && distance(seen, eye) <= self.radius / 2.0
        {
            hold(&mut draw, before, places, loaded);
        }
        Plan { draw, wanted: wanted.into_iter().map(|(_, _, m)| m).collect(), more: false, ..Plan::default() }
    }

    fn load(&self, models: &[u32]) -> Vec<(u32, Arc<ModelPreview>)> {
        let names: Vec<String> = models.iter().filter_map(|m| self.names.get(*m as usize).cloned()).collect();
        if names.is_empty() {
            return Vec::new();
        }
        let loaded = self.field.load(&names);
        ready(loaded.into_iter().filter_map(|(name, model)| Some((*self.numbers.get(&name)?, name, model))).collect())
    }

    fn set_levels(&mut self, levels: Levels) {
        self.field.set_levels(levels);
        // Asked again; the picture before showed other levels and is not held.
        (self.asked, self.settled) = (None, None);
    }
}
