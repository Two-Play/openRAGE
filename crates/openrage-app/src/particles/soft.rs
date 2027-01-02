//! Particles drawn without a graphics card: squares facing the camera, farthest first, each with its texture.

use super::Sprite;
use crate::render::Camera;

/// A square on the screen: its middle and its half sides, in pixels.
struct Square<'a> {
    sprite: &'a Sprite,
    middle: [f32; 2],
    half: [f32; 2],
    depth: f32,
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Draws the sprites into an RGBA picture of `w` × `h` with a transparent background, its colours multiplied by the
/// opacity.
pub fn draw(sprites: &[Sprite], camera: &Camera, w: usize, h: usize) -> Vec<u8> {
    let mut picture = vec![[0.0f32; 4]; w * h];
    let mut squares: Vec<Square> = sprites.iter().filter_map(|s| on_screen(s, camera, w, h)).collect();
    squares.sort_by(|a, b| b.depth.total_cmp(&a.depth));
    for square in &squares {
        fill(&mut picture, square, w, h);
    }
    picture.iter().flat_map(|p| p.map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8)).collect()
}

/// `None` behind the camera or too close to it.
fn on_screen<'a>(sprite: &'a Sprite, camera: &Camera, w: usize, h: usize) -> Option<Square<'a>> {
    let to: [f32; 3] = std::array::from_fn(|k| sprite.position[k] - camera.eye[k]);
    let depth = dot(to, camera.forward);
    if depth <= camera.distance * 0.01 {
        return None;
    }
    // The field of view is that of the shorter side.
    let scale = w.min(h) as f32 / 2.0 / (camera.fov / 2.0).tan() / depth;
    let middle = [w as f32 / 2.0 + dot(to, camera.right) * scale, h as f32 / 2.0 - dot(to, camera.up) * scale];
    Some(Square { sprite, middle, half: sprite.size.map(|s| s / 2.0 * scale), depth })
}

fn fill(picture: &mut [[f32; 4]], square: &Square, w: usize, h: usize) {
    let [hw, hh] = square.half;
    let reach = hw.hypot(hh).min((w + h) as f32);
    let span = |middle: f32, end: usize| {
        let from = (middle - reach).clamp(0.0, end as f32) as usize;
        from..((middle + reach).ceil().clamp(0.0, end as f32) as usize)
    };
    let (sin, cos) = square.sprite.rotation.sin_cos();
    for y in span(square.middle[1], h) {
        for x in span(square.middle[0], w) {
            let (dx, dy) = (x as f32 + 0.5 - square.middle[0], square.middle[1] - y as f32 - 0.5);
            // Turned back into the square: -1 to 1 along its sides.
            let (u, v) = ((dx * cos + dy * sin) / hw.max(1e-3), (dy * cos - dx * sin) / hh.max(1e-3));
            if u.abs() <= 1.0 && v.abs() <= 1.0 {
                let colour = texel(square.sprite, [(u + 1.0) / 2.0, (1.0 - v) / 2.0]);
                blend(&mut picture[y * w + x], colour, square.sprite.additive);
            }
        }
    }
}

/// The sprite's colour at a place of it, 0 to 1 from its top left corner.
fn texel(sprite: &Sprite, [u, v]: [f32; 2]) -> [f32; 4] {
    let [u0, v0, u1, v1] = sprite.uv;
    let image = &sprite.texture;
    let at = |from: f32, to: f32, f: f32, size: u32| (((from + (to - from) * f) * size as f32) as u32).min(size - 1);
    let (x, y) = (at(u0, u1, u, image.width), at(v0, v1, v, image.height));
    let i = (y * image.width + x) as usize * 4;
    let Some(pixel) = image.rgba.get(i..i + 4) else { return [0.0; 4] };
    std::array::from_fn(|c| f32::from(pixel[c]) / 255.0 * sprite.colour[c])
}

fn blend(under: &mut [f32; 4], [r, g, b, a]: [f32; 4], additive: bool) {
    let keep = if additive { 1.0 } else { 1.0 - a };
    let over = [r * a, g * a, b * a, if additive { 0.0 } else { a }];
    *under = std::array::from_fn(|c| under[c] * keep + over[c]);
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::particles::Image;
    use crate::render::{View, orbit_camera};

    fn sprite(position: [f32; 3], colour: [f32; 4], additive: bool) -> Sprite {
        let texture = Arc::new(Image { width: 1, height: 1, rgba: vec![255; 4] });
        Sprite { position, size: [0.5; 2], rotation: 0.3, colour, uv: [0.0, 0.0, 1.0, 1.0], texture, additive }
    }

    fn middle(sprites: &[Sprite]) -> [u8; 4] {
        let view = View { yaw: 0.0, pitch: 0.0, zoom: 1.0 };
        let camera = orbit_camera([-1.0; 3], [1.0; 3], view);
        let picture = draw(sprites, &camera, 40, 20);
        assert_eq!((picture.len(), &picture[..4]), (40 * 20 * 4, &[0u8; 4][..]), "nothing in the corner");
        let at = (10 * 40 + 20) * 4;
        [picture[at], picture[at + 1], picture[at + 2], picture[at + 3]]
    }

    #[test]
    fn the_nearer_sprite_covers_and_light_adds_up() {
        // The camera looks from +X.
        let (red, green) = ([1.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 1.0]);
        let (near, far) = (sprite([0.5, 0.0, 0.0], red, false), sprite([-0.5, 0.0, 0.0], green, false));
        assert_eq!(middle(&[near.clone(), far.clone()]), [255, 0, 0, 255]);
        let light = Sprite { additive: true, ..near };
        assert_eq!(middle(&[light, far]), [255, 255, 0, 255]);
        assert_eq!(middle(&[sprite([50.0, 0.0, 0.0], red, false)]), [0; 4], "behind the camera");
    }
}
