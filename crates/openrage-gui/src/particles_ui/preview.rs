//! The chosen effect played in 3D over a grid: turned with the mouse, started again when it is over.

use std::time::Instant;

use openrage_app::particles::file::Preview as Effect;
use openrage_app::particles::{Instance, Library, Sprite, soft, sprites_at};
use openrage_app::render::{Camera, View, orbit_camera};

use crate::ParticleWindow;
use crate::grid::{self, LineVertex};

/// How long what goes on by itself is kept running, in seconds.
const RUN: f32 = 4.0;
/// The effect starts again after this long at the latest, in seconds.
const LONGEST: f32 = 20.0;
/// Looks at the effect, over its whole length, to find out how large it is.
const LOOKS: u16 = 24;
const RADIANS_PER_PIXEL: f32 = 0.01;
/// Most pixels along a side.
const MOST: f32 = 1600.0;

type Bounds = ([f32; 3], [f32; 3]);

const NOTHING: Bounds = ([-1.0; 3], [1.0; 3]);

pub(super) struct Preview {
    library: Library,
    guessed: bool,
    run: Instance,
    length: f32,
    bounds: Bounds,
    empty: bool,
    grid: Vec<LineVertex>,
    view: View,
    since: Instant,
    /// The number of this view for the graphics card.
    number: u64,
}

impl Preview {
    pub fn new(effect: Effect) -> Self {
        let run = Instance { list: 0, effect: 0, start: 0.0, end: RUN, track: Vec::new(), seed: 1 };
        let mut preview = Self {
            library: Library::default(),
            guessed: false,
            run,
            length: RUN,
            bounds: NOTHING,
            empty: true,
            grid: Vec::new(),
            view: View { pitch: 0.3, ..View::default() },
            since: Instant::now(),
            number: crate::scene::scene_number(),
        };
        preview.show(effect);
        preview
    }

    /// Plays another effect, or the same one changed, seen from the same side.
    pub fn show(&mut self, Effect { library, guessed }: Effect) {
        (self.library, self.guessed) = (library, guessed);
        self.length = if self.nothing() { RUN } else { self.run.length(&self.library).clamp(0.1, LONGEST) };
        let looks = (0..LOOKS).map(|i| self.length * (f32::from(i) + 0.5) / f32::from(LOOKS));
        let reach = bounds(looks.flat_map(|time| self.sprites(time)));
        self.empty = reach.is_none();
        self.bounds = reach.unwrap_or(NOTHING);
        self.grid = grid::lines(self.bounds.0, self.bounds.1);
        self.restart();
    }

    pub fn restart(&mut self) {
        self.since = Instant::now();
    }

    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.view.yaw -= dx * RADIANS_PER_PIXEL;
        self.view.pitch = (self.view.pitch + dy * RADIANS_PER_PIXEL).clamp(-1.5, 1.5);
    }

    pub fn zoom(&mut self, delta: f32) {
        self.view.zoom = (self.view.zoom * 1.1f32.powf(delta / 120.0)).clamp(0.2, 20.0);
    }

    /// The file holds no effect.
    fn nothing(&self) -> bool {
        self.library.lists.first().is_none_or(|l| l.effects.is_empty())
    }

    fn sprites(&self, time: f32) -> Vec<Sprite> {
        if self.nothing() {
            return Vec::new();
        }
        sprites_at(&self.library, std::slice::from_ref(&self.run), time)
    }

    pub fn draw(&self, win: &ParticleWindow) {
        let scale = slint::ComponentHandle::window(win).scale_factor();
        let pixels = |side: f32| (side * scale).clamp(16.0, MOST) as u32;
        let size = (pixels(win.get_preview_width()), pixels(win.get_preview_height()));
        let camera = orbit_camera(self.bounds.0, self.bounds.1, self.view);
        let sprites = self.sprites(self.since.elapsed().as_secs_f32() % self.length);
        win.set_preview(self.on_card(&sprites, &camera, size).unwrap_or_else(|| in_software(&sprites, &camera, size)));
        win.set_preview_empty(self.empty);
        win.set_preview_guessed(self.guessed && !self.empty);
    }

    fn on_card(&self, sprites: &[Sprite], camera: &Camera, (w, h): (u32, u32)) -> Option<slint::Image> {
        let around = crate::gpu::Around { sprites, lines: &self.grid, live: Some(self.number), ..Default::default() };
        crate::gpu::render_scene(&[], &around, camera, w, h)
    }
}

/// Without a graphics card: smaller, and without the grid.
fn in_software(sprites: &[Sprite], camera: &Camera, (w, h): (u32, u32)) -> slint::Image {
    let (w, h) = ((w / 2).max(16), (h / 2).max(16));
    let rgba = soft::draw(sprites, camera, w as usize, h as usize);
    slint::Image::from_rgba8_premultiplied(slint::SharedPixelBuffer::clone_from_slice(&rgba, w, h))
}

/// The box around the place the effect is at and most of what can be seen, `None` without anything. What is large and
/// solid counts more: a few sparks that fly far away would make the rest tiny.
fn bounds(sprites: impl Iterator<Item = Sprite>) -> Option<Bounds> {
    let weight = |s: &Sprite| s.size[0] * s.size[1] * s.colour[3];
    let seen: Vec<Sprite> = sprites.filter(|s| weight(s) > 0.0).collect();
    let most = seen.iter().map(weight).sum::<f32>() * 0.95;
    let end = |k: usize, sign: f32| {
        let reach = |s: &Sprite| (s.position[k] * sign + s.size[0].max(s.size[1]) / 2.0).max(0.0);
        let mut ends: Vec<(f32, f32)> = seen.iter().map(|s| (reach(s), weight(s))).collect();
        ends.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut sum = 0.0;
        let last = ends.iter().find(|(_, weight)| {
            sum += weight;
            sum >= most
        });
        sign * last.or(ends.last()).map_or(0.0, |(reach, _)| *reach)
    };
    let (mut lo, hi) = (std::array::from_fn(|k| end(k, -1.0)), std::array::from_fn(|k| end(k, 1.0)));
    // In the game there is a ground to fall on.
    lo[2] = lo[2].max(-[hi[2], hi[0] - lo[0], hi[1] - lo[1]].into_iter().fold(0.0, f32::max));
    (!seen.is_empty()).then_some((lo, hi))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use openrage_app::particles::Image;

    use super::*;

    fn sprite(position: [f32; 3], size: f32, alpha: f32) -> Sprite {
        let texture = Arc::new(Image::spot());
        let colour = [1.0, 1.0, 1.0, alpha];
        Sprite { position, size: [size; 2], rotation: 0.0, colour, uv: [0.0, 0.0, 1.0, 1.0], texture, additive: false }
    }

    #[test]
    fn the_view_holds_what_is_large_and_not_every_spark() {
        let fire = || sprite([0.0, 0.0, 2.0], 2.0, 1.0);
        let (lo, hi) = bounds([fire(), sprite([0.0, 0.0, -50.0], 0.05, 1.0)].into_iter()).unwrap();
        assert_eq!((lo, hi), ([-1.0, -1.0, 0.0], [1.0, 1.0, 3.0]));
        let (lo, _) = bounds([fire(), sprite([0.0, 0.0, -50.0], 2.0, 1.0)].into_iter()).unwrap();
        assert_eq!(lo[2], -3.0, "what falls on and on does not pull the view down");
        assert!(bounds([sprite([1.0; 3], 1.0, 0.0)].into_iter()).is_none(), "nothing that can be seen");
    }
}
