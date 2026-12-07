//! The picture of terrain's four layers side by side, which the graphics
//! card repeats each of on its own (see [`super::Materials::terrain`]).

use rage_formats::texture::{Dimension, Format, Texture};

/// The four layers in the corners of one picture `side` wide and high (the
/// first top left, along the rows), each fitted to half of it; named `name`.
pub fn terrain_atlas(name: &str, layers: [&Texture; 4], side: u32) -> Option<Texture> {
    let half = (side / 2).max(4);
    let side = half * 2;
    let mut data = vec![0u8; (side * side * 4) as usize];
    for (k, layer) in layers.into_iter().enumerate() {
        let picture = fitted(layer, half)?;
        let (x0, y0) = ((k as u32 % 2) * half, (k as u32 / 2) * half);
        for y in 0..half {
            let from = (y * half * 4) as usize;
            let to = (((y0 + y) * side + x0) * 4) as usize;
            data[to..to + (half * 4) as usize].copy_from_slice(&picture[from..from + (half * 4) as usize]);
        }
    }
    Some(Texture {
        name: name.to_owned(),
        width: side,
        height: side,
        depth: 1,
        levels: 1,
        format: Format::R8G8B8A8_UNORM,
        dimension: Dimension::Texture2D,
        usage: 0,
        data,
    })
}

/// The pixels of a texture `side` wide and high, each the mean of those of
/// its largest level it covers.
pub(crate) fn fitted(texture: &Texture, side: u32) -> Option<Vec<u8>> {
    let rgba = texture.to_rgba()?;
    let (w, h) = (texture.width.max(1), texture.height.max(1));
    let first = rgba.get(..(w * h * 4) as usize)?;
    let mut out = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            let (xa, xb) = (x * w / side, ((x + 1) * w / side).max(x * w / side + 1));
            let (ya, yb) = (y * h / side, ((y + 1) * h / side).max(y * h / side + 1));
            let mut sum = [0u32; 4];
            for yy in ya..yb.min(h) {
                for xx in xa..xb.min(w) {
                    let i = ((yy * w + xx) * 4) as usize;
                    (0..4).for_each(|c| sum[c] += u32::from(first[i + c]));
                }
            }
            let n = (yb.min(h) - ya) * (xb.min(w) - xa);
            out.extend(sum.map(|v| (v / n.max(1)) as u8));
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(side: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> Texture {
        let data = (0..side * side).flat_map(|i| pixel(i % side, i / side)).collect();
        Texture {
            name: "t".into(),
            width: side,
            height: side,
            depth: 1,
            levels: 1,
            format: Format::R8G8B8A8_UNORM,
            dimension: Dimension::Texture2D,
            usage: 0,
            data,
        }
    }

    #[test]
    fn a_layer_is_fitted_with_the_mean_of_the_pixels_it_covers() {
        let texture = plain(4, |x, _| [if x < 2 { 0 } else { 200 }, 10, 20, 255]);
        let small = fitted(&texture, 2).unwrap();
        assert_eq!(small, [[0, 10, 20, 255], [200, 10, 20, 255], [0, 10, 20, 255], [200, 10, 20, 255]].concat());
        // Larger than it is: its pixels repeated.
        assert_eq!(fitted(&texture, 8).unwrap().len(), 8 * 8 * 4);
    }

    #[test]
    fn the_layers_lie_in_the_corners_along_the_rows() {
        let layers = [10, 20, 30, 40].map(|v| plain(8, move |_, _| [v, 0, 0, 255]));
        let atlas = terrain_atlas("a", layers.each_ref(), 16).unwrap();
        let at = |x: u32, y: u32| atlas.data[((y * 16 + x) * 4) as usize];
        assert_eq!((atlas.width, atlas.height), (16, 16));
        assert_eq!([at(0, 0), at(15, 0), at(0, 15), at(15, 15)], [10, 20, 30, 40]);
    }
}
