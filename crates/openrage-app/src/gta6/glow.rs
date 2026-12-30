//! GTA VI: what glows by itself: lamps, screens, neon.
//!
//! Its shaders have a second picture ([`param::GLOW_TEX`]), of the light they give off, and a colour for it
//! ([`rage_formats::drawable::Shader::emits`]). For lamps that is plain white or the shape of the bulb, for
//! screens what they show. The game adds it to the lit surface. Here the picture takes the place of the
//! surface's colour, where it is not mostly black.

use std::path::Path;

use rage_formats::drawable::{Drawable, param};
use rage_formats::texture::Texture;

/// The size at which pictures are looked at.
const GLANCE: u32 = 64;
/// How bright a picture has to be on average to be shown (chosen): below it, only spots glow.
const BRIGHT: usize = 48;

/// Whether a picture gives light all over, not only in spots.
fn is_bright(picture: &Texture) -> bool {
    let rgba = super::kits::pixels(picture).unwrap_or_default();
    let pixels = rgba.as_chunks::<4>().0;
    let sum: usize = pixels.iter().map(|[r, g, b, _]| usize::from(*r.max(g).max(b))).sum();
    sum.checked_div(pixels.len()).is_some_and(|mean| mean >= BRIGHT)
}

/// Shows what glows in these drawables as it is when it is on.
pub(crate) fn show(game: &Path, drawables: &mut [(String, Drawable)]) {
    let bright = |name: &str| {
        let key = u64::from_str_radix(name, 16).ok();
        key.and_then(|key| crate::gta6_textures::catalog(game).shared(key, GLANCE)).is_some_and(|t| is_bright(&t))
    };
    show_if(drawables, &bright);
}

/// [`show`], with `bright` to say whether the picture of this name is.
fn show_if(drawables: &mut [(String, Drawable)], bright: &dyn Fn(&str) -> bool) {
    for shader in drawables.iter_mut().flat_map(|(_, d)| &mut d.shaders) {
        let name = shader.sampler(param::GLOW_TEX).map(str::to_owned);
        let Some(name) = name.filter(|name| shader.emits.is_some() && bright(name)) else { continue };
        shader.glow = shader.emits;
        shader.samplers.retain(|(parameter, _)| *parameter != param::DIFFUSE_TEX);
        shader.samplers.insert(0, (param::DIFFUSE_TEX, name.clone()));
        shader.textures = vec![name];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rage_formats::drawable::Shader;
    use rage_formats::texture::{Dimension, Format};

    fn picture(pixels: &[[u8; 4]]) -> Texture {
        Texture {
            name: "p".to_owned(),
            width: pixels.len() as u32,
            height: 1,
            depth: 1,
            levels: 1,
            format: Format::R8G8B8A8_UNORM,
            dimension: Dimension::Texture2D,
            usage: 0,
            data: pixels.concat(),
        }
    }

    #[test]
    fn a_picture_with_a_few_spots_is_not_bright() {
        assert!(is_bright(&picture(&[[0, 0, 200, 0], [0, 10, 0, 255]])));
        assert!(!is_bright(&picture(&[[255; 4], [0; 4], [0; 4], [0; 4], [0; 4], [0; 4]])));
    }

    #[test]
    fn what_glows_is_shown_with_the_picture_of_its_light() {
        let shader = |emits, light: &str| Shader {
            samplers: vec![(param::DIFFUSE_TEX, "shade".to_owned()), (param::GLOW_TEX, light.to_owned())],
            textures: vec!["shade".to_owned()],
            emits,
            ..Default::default()
        };
        let shaders = vec![shader(Some([255, 0, 0]), "lit"), shader(Some([255; 3]), "dark"), shader(None, "lit")];
        let mut drawables = [(String::new(), Drawable { shaders, ..Default::default() })];
        show_if(&mut drawables, &|name| name == "lit");
        let found: Vec<_> = drawables[0].1.shaders.iter().map(|s| (s.base_texture().unwrap(), s.glow)).collect();
        assert_eq!(found, [("lit", Some([255, 0, 0])), ("shade", None), ("shade", None)]);
    }
}
