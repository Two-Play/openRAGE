//! The soft shadow under a preview picture's model: the model drawn again,
//! pressed flat onto the ground and pushed a little away from the camera,
//! blurred, and laid under the model in a dark, see-through tone.

use std::sync::Arc;

use openrage_app::models::Look;
use openrage_app::render::Camera;
use rage_formats::math::{self, Mat4};

use crate::gpu::{Around, SceneItem, render_scene};

/// How dark the shadow is where it is fully covered (0..1).
const STRENGTH: f32 = 0.5;
/// How far the shadow falls away from the camera, per unit of the model's height.
const REACH: f32 = 0.45;
/// How far it falls to the camera's right as well (light from the upper left).
const SIDE: f32 = 0.35;
/// The blur's radius, in pixels of the rendered picture.
const BLUR: usize = 9;

/// What a preview picture shows: a model in its look, posed by `skin`
/// (weapons' parts hang on bones), with its bounds (the ground is at the
/// lower one's height).
pub(crate) struct Scene<'a> {
    pub preview: &'a Arc<crate::ModelPreview>,
    pub look: &'a Look,
    pub skin: Option<&'a [Mat4]>,
    pub bounds: ([f32; 3], [f32; 3]),
}

/// The model lit like a studio shot, with its shadow on the ground below it
/// when `shadow` is set: straight RGBA of `w` × `h`, or `None` without a
/// usable graphics card.
pub(crate) fn render(scene: &Scene, camera: &Camera, shadow: bool, (w, h): (u32, u32)) -> Option<Vec<u8>> {
    let around = Around { studio: true, ..Default::default() };
    let item = |model| SceneItem { preview: scene.preview, look: scene.look, model, skin: scene.skin };
    let image = render_scene(&[item(math::IDENTITY)], &around, camera, w, h)?.to_rgba8_premultiplied()?;
    let mut rgba = image.as_bytes().to_vec();
    if shadow {
        let (lo, hi) = scene.bounds;
        let flat = render_scene(&[item(flatten(camera, lo, hi))], &around, camera, w, h)?.to_rgba8_premultiplied()?;
        let mask: Vec<f32> = flat.as_bytes().as_chunks::<4>().0.iter().map(|p| f32::from(p[3]) / 255.0).collect();
        under(&mut rgba, &blur(&mask, w as usize, h as usize, BLUR));
    }
    openrage_app::assets::thumbs::from_premultiplied(&mut rgba);
    Some(rgba)
}

/// Presses the model onto the ground plane (`lo`'s height) along a light from
/// the upper left, so what stands higher lands a little farther back and to the right.
fn flatten(camera: &Camera, lo: [f32; 3], hi: [f32; 3]) -> Mat4 {
    let centre = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let (dx, dy) = (centre[0] - camera.eye[0], centre[1] - camera.eye[1]);
    let len = (dx * dx + dy * dy).sqrt().max(1e-6);
    let (rx, ry) = (camera.right[0], camera.right[1]);
    let (sx, sy) = (dx / len * REACH + rx * SIDE, dy / len * REACH + ry * SIDE);
    let ground = lo[2];
    // Column-major: x' = x + sx (z − g), y' = y + sy (z − g), z' = g (a hair above, to keep the area).
    let squash = 1e-3;
    [
        1.0,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
        0.0,
        0.0,
        sx,
        sy,
        squash,
        0.0,
        -sx * ground,
        -sy * ground,
        ground - squash * ground,
        1.0,
    ]
}

/// A box blur run three times each way (close to a Gaussian).
pub(crate) fn blur(mask: &[f32], w: usize, h: usize, radius: usize) -> Vec<f32> {
    let mut a = mask.to_vec();
    let mut b = vec![0.0; a.len()];
    for _ in 0..3 {
        box_pass(&a, &mut b, w, h, radius, true);
        box_pass(&b, &mut a, w, h, radius, false);
    }
    a
}

/// One box blur along rows (`horizontal`) or columns, with a running sum.
fn box_pass(from: &[f32], to: &mut [f32], w: usize, h: usize, radius: usize, horizontal: bool) {
    let (lines, len) = if horizontal { (h, w) } else { (w, h) };
    let at = |line: usize, i: usize| if horizontal { line * w + i } else { i * w + line };
    let span = (2 * radius + 1) as f32;
    for line in 0..lines {
        let mut sum = 0.0;
        for i in 0..=radius.min(len - 1) {
            sum += from[at(line, i)];
        }
        for i in 0..len {
            to[at(line, i)] = sum / span;
            if i + radius + 1 < len {
                sum += from[at(line, i + radius + 1)];
            }
            if i >= radius {
                sum -= from[at(line, i - radius)];
            }
        }
    }
}

/// Lays the shadow (`mask`, 0..1 per pixel) in black under premultiplied RGBA.
fn under(rgba: &mut [u8], mask: &[f32]) {
    for (p, &m) in rgba.as_chunks_mut::<4>().0.iter_mut().zip(mask) {
        let shade = (m * STRENGTH).clamp(0.0, 1.0);
        let cover = f32::from(p[3]) / 255.0;
        // Black needs no colour in premultiplied form: only the coverage grows.
        p[3] = ((cover + shade * (1.0 - cover)) * 255.0).round() as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_blur_keeps_the_amount_and_spreads_it() {
        let (w, h) = (21, 21);
        let mut mask = vec![0.0; w * h];
        mask[10 * w + 10] = 1.0;
        let out = blur(&mask, w, h, 2);
        let total: f32 = out.iter().sum();
        assert!((total - 1.0).abs() < 1e-3, "{total}");
        assert!(out[10 * w + 10] < 0.2);
        assert!(out[10 * w + 12] > 0.0);
    }

    #[test]
    fn the_shadow_goes_under_the_model_not_over_it() {
        // An opaque red pixel stays as it is; an empty one gets the shadow's darkness.
        let mut rgba = vec![255, 0, 0, 255, 0, 0, 0, 0];
        under(&mut rgba, &[1.0, 1.0]);
        assert_eq!(&rgba[..4], &[255, 0, 0, 255]);
        assert_eq!(&rgba[4..7], &[0, 0, 0]);
        assert_eq!(rgba[7], (STRENGTH * 255.0).round() as u8);
    }

    #[test]
    fn flattening_puts_everything_on_the_ground_away_from_the_camera() {
        let camera = Camera {
            eye: [-10.0, 0.0, 5.0],
            forward: [1.0, 0.0, 0.0],
            right: [0.0, 1.0, 0.0],
            up: [0.0, 0.0, 1.0],
            distance: 10.0,
            radius: 1.0,
            fov: 0.8,
        };
        let m = flatten(&camera, [-1.0, -1.0, 0.0], [1.0, 1.0, 2.0]);
        let top = math::transform_point(&m, [0.0, 0.0, 2.0]);
        assert!(top[2].abs() < 0.01, "{top:?}");
        assert!(top[0] > 0.5, "falls away from the camera: {top:?}");
        let foot = math::transform_point(&m, [0.0, 0.0, 0.0]);
        assert!(foot[0].abs() < 1e-5 && foot[2].abs() < 1e-5);
    }
}
