//! The frosted glass of the viewer's cards: a small, blurred copy of the picture.

/// How many pixels of the picture become one of the copy, each way.
const STEP: usize = 8;
/// The blur's radius in pixels of the copy.
const RADIUS: usize = 2;

/// A copy of `image` a [`STEP`]th of its size, blurred; shown stretched it is
/// softer still. `None` when the picture's pixels cannot be read.
pub fn blurred(image: &slint::Image) -> Option<slint::Image> {
    let buffer = image.to_rgba8_premultiplied()?;
    let (w, h) = (buffer.width() as usize, buffer.height() as usize);
    if w == 0 || h == 0 {
        return None;
    }
    let (sw, sh) = (w.div_ceil(STEP), h.div_ceil(STEP));
    let small = shrink(buffer.as_bytes(), (w, h), (sw, sh));
    let mut out = vec![0u8; sw * sh * 4];
    for channel in 0..4 {
        let plane: Vec<f32> = small.iter().map(|p| p[channel]).collect();
        let soft = crate::thumb_shadow::blur(&plane, sw, sh, RADIUS);
        for (k, v) in soft.iter().enumerate() {
            out[k * 4 + channel] = v.round().clamp(0.0, 255.0) as u8;
        }
    }
    let pixels = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&out, sw as u32, sh as u32);
    Some(slint::Image::from_rgba8_premultiplied(pixels))
}

/// The average of each [`STEP`] × [`STEP`] block of premultiplied RGBA.
fn shrink(rgba: &[u8], (w, h): (usize, usize), (sw, sh): (usize, usize)) -> Vec<[f32; 4]> {
    let mut sums = vec![[0.0f32; 5]; sw * sh];
    for (k, p) in rgba.as_chunks::<4>().0.iter().enumerate() {
        let cell = &mut sums[(k / w / STEP) * sw + (k % w) / STEP];
        for c in 0..4 {
            cell[c] += f32::from(p[c]);
        }
        cell[4] += 1.0;
    }
    debug_assert_eq!(sums.len(), sw * sh, "{h} rows");
    sums.iter().map(|s| std::array::from_fn(|c| s[c] / s[4].max(1.0))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_are_averaged() {
        // 16 × 8: the left half white, the right half clear.
        let rgba: Vec<u8> = (0..16 * 8).flat_map(|k| if k % 16 < 8 { [255; 4] } else { [0; 4] }).collect();
        let small = shrink(&rgba, (16, 8), (2, 1));
        assert_eq!(small, vec![[255.0; 4], [0.0; 4]]);
    }

    #[test]
    fn the_copy_is_smaller() {
        let pixels = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(100, 50);
        let image = slint::Image::from_rgba8_premultiplied(pixels);
        let copy = blurred(&image).expect("readable");
        assert_eq!((copy.size().width, copy.size().height), (13, 7));
    }
}
