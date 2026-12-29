//! The colours of Red Dead Redemption 2's weapons. The pictures of their wood are only shades (green), which are
//! places in a row of a palette; the game picks the row for each grip a player buys. Their metal has no picture
//! at all: it is blank, and what it looks like comes from what it mirrors.

use super::{dictionary, find_texture, keep_numbers, picture};
use rage_formats::drawable::{Drawable, Shader, param};
use rage_formats::texture::Texture;
use rage_formats::ytd::TextureDictionary;

/// The picture of weapons' bare metal.
const BLANK: &str = "w_blank_ab";
/// What it is shown as, as a viewer without surroundings to mirror would show it as white plastic: steel.
const STEEL: [u8; 4] = [122, 120, 118, 255];

/// Colours the wood of weapons with the first row of its palette, and their bare metal like steel.
pub(super) fn apply(drawables: &mut [(String, Drawable)], external: &mut Vec<(String, TextureDictionary)>) {
    let mut made: Vec<Texture> = Vec::new();
    for (_, d) in drawables {
        // Dropped weapons are blank as well but have no palette.
        let blank = |s: &Shader| s.base_texture().is_some_and(|t| t.eq_ignore_ascii_case(BLANK));
        let weapon = |s: &Shader| blank(s) || s.sampler(param::ALBEDO_PALETTE_TEX).is_some();
        if !d.shaders.iter().any(weapon) {
            continue;
        }
        keep_numbers(d);
        for i in 0..d.shaders.len() {
            let Some(base) = d.shaders[i].base_texture().filter(|_| weapon(&d.shaders[i])).map(str::to_owned) else {
                continue;
            };
            if blank(&d.shaders[i]) {
                for mesh in d.meshes.iter_mut().filter(|m| usize::from(m.shader) == i) {
                    mesh.tints.resize(mesh.positions.len(), [255; 4]);
                    for (tint, steel) in mesh.tints.iter_mut().flat_map(|t| t.iter_mut().zip(STEEL)) {
                        *tint = (u16::from(*tint) * u16::from(steel) / 255) as u8;
                    }
                }
            } else if let Some(wood) = wood(&d.shaders[i], &base, d.textures.as_ref(), external) {
                for (_, name) in d.shaders[i].samplers.iter_mut().filter(|(_, n)| *n == base) {
                    *name = wood.name.clone();
                }
                if !made.iter().any(|t| t.name == wood.name) {
                    made.push(wood);
                }
            }
        }
    }
    if !made.is_empty() {
        external.push(("weapon palettes (baked)".to_owned(), dictionary(made)));
    }
}

/// Whether a picture is all green, as those of shades are.
fn is_shades(rgba: &[u8]) -> bool {
    let sum = |k: usize| rgba.as_chunks::<4>().0.iter().map(|p| u64::from(p[k])).sum::<u64>();
    sum(1) > 4 * (sum(0) + sum(2))
}

/// The picture `base` of shades in the colours of the palette's first row.
fn wood(
    shader: &Shader,
    base: &str,
    own: Option<&TextureDictionary>,
    external: &[(String, TextureDictionary)],
) -> Option<Texture> {
    let shades = find_texture(own, external, base)?;
    let mut rgba = shades.to_rgba()?;
    if !base.to_ascii_lowercase().contains("tintcontrol") && !is_shades(&rgba) {
        return None;
    }
    let palette = find_texture(own, external, shader.sampler(param::ALBEDO_PALETTE_TEX)?)?;
    let colours = palette.to_rgba()?;
    let row = colours.as_chunks::<4>().0.get(..palette.width as usize).filter(|r| !r.is_empty())?;
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let [r, g, b, _] = row[usize::from(pixel[1]) * row.len() / 256];
        pixel[..3].copy_from_slice(&[r, g, b]);
    }
    Some(picture(format!("{base}+{}", palette.name), shades, rgba))
}
