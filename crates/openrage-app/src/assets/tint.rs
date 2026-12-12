//! Weapon colours for the viewer and the preview pictures. The `weapon_*_palette` shaders draw
//! a light grey picture whose alpha picks a colour from a small palette
//! texture (`…_Dpal`): one row per weapon tint, the first the game's own.
//! Here the default tint is baked into the picture, so the renderer needs
//! no palette of its own.

use rage_formats::texture::Texture;
use rage_formats::ytd::TextureDictionary;

use crate::models::LoadedModel;

/// Base and palette texture names of every palette shader of the model.
fn palette_pairs(model: &LoadedModel) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for (_, d) in &model.drawables {
        for shader in &d.shaders {
            let name = rage_formats::shaders::name(shader.name_hash).unwrap_or("");
            if !name.contains("palette") {
                continue;
            }
            let palette = shader.textures.iter().find(|t| t.to_ascii_lowercase().ends_with("pal"));
            if let (Some(base), Some(palette)) = (shader.base_texture(), palette) {
                let pair = (base.to_owned(), palette.clone());
                if !out.contains(&pair) {
                    out.push(pair);
                }
            }
        }
    }
    out
}

/// Every texture dictionary of the model: the drawables' own and those found next to them.
fn dictionaries(model: &mut LoadedModel) -> impl Iterator<Item = &mut TextureDictionary> {
    let own = model.drawables.iter_mut().filter_map(|(_, d)| d.textures.as_mut());
    own.chain(model.external.iter_mut().map(|(_, d)| d))
}

fn find(model: &mut LoadedModel, name: &str) -> Option<Texture> {
    dictionaries(model).find_map(|d| d.textures.iter().find(|t| t.name.eq_ignore_ascii_case(name)).cloned())
}

/// The colours of the base picture times the palette colour its alpha picks
/// in the first row (the default tint); opaque.
pub fn bake(base: &[u8], palette: &[u8], palette_width: usize) -> Vec<u8> {
    let width = palette_width.max(1);
    let mut out = Vec::with_capacity(base.len());
    for px in base.as_chunks::<4>().0 {
        let column = (usize::from(px[3]) * width / 256).min(width - 1);
        let colour = palette.get(column * 4..column * 4 + 3).unwrap_or(&[255, 255, 255]);
        let mul = |c: u8, p: u8| ((u16::from(c) * u16::from(p) + 127) / 255) as u8;
        out.extend([mul(px[0], colour[0]), mul(px[1], colour[1]), mul(px[2], colour[2]), 255]);
    }
    out
}

/// Whether a base picture has its tint baked in already (opaque all over):
/// the game's own keep the palette column in their alpha.
fn is_baked(rgba: &[u8]) -> bool {
    rgba.as_chunks::<4>().0.iter().all(|px| px[3] == 255)
}

fn baked(base: &Texture, palette: &Texture) -> Option<Texture> {
    let base_rgba = base.to_rgba()?;
    if is_baked(&base_rgba) {
        return None;
    }
    let rgba = bake(&base_rgba, &palette.to_rgba()?, palette.width as usize);
    rage_formats::ydr_write::uncompressed_texture_from_rgba(&base.name, base.width, base.height, &rgba).ok()
}

/// Bakes the default tint into the textures of the model's palette shaders,
/// once: the model loader does it, and again after more dictionaries came.
pub fn bake_palettes(model: &mut LoadedModel) {
    for (base, palette) in palette_pairs(model) {
        let (Some(b), Some(p)) = (find(model, &base), find(model, &palette)) else { continue };
        let Some(new) = baked(&b, &p) else { continue };
        for dict in dictionaries(model) {
            for t in dict.textures.iter_mut().filter(|t| t.name.eq_ignore_ascii_case(&base)) {
                *t = new.clone();
            }
        }
    }
}
