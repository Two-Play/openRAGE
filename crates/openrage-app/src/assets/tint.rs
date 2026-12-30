//! Weapon colours for the viewer and the preview pictures. The `weapon_*_palette` shaders draw
//! a light grey picture whose alpha picks a colour from a small palette
//! texture (`…_Dpal`): one row per weapon tint, the first the game's own.
//! Here the default tint is baked into the picture, so the renderer needs
//! no palette of its own.
//!
//! Props (shaders `…_tnt`) are coloured by palettes too ([`tint_props`]), but there a vertex picks the
//! colour, so each gets a shader of its own as in GTA VI.

use rage_formats::drawable::{Drawable, Mesh, Shader, TintPalette, param};
use rage_formats::texture::Texture;
use rage_formats::ytd::TextureDictionary;

use crate::gta6::tints;
use crate::models::{Liveries, LoadedModel};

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

/// The alphas of a weapon's picture that pick a colour, from the first column of the palette to its last:
/// so the game's shaders have it. With any other alpha the picture has its own colours, and the alpha
/// is opacity in shaders with holes.
const PICKS: std::ops::RangeInclusive<u8> = 32..=160;

/// The column of a palette `width` wide that a pixel's alpha picks.
fn column(alpha: u8, width: usize) -> Option<usize> {
    let steps = usize::from(PICKS.end() - PICKS.start());
    PICKS.contains(&alpha).then(|| (usize::from(alpha - PICKS.start()) * width / steps).min(width - 1))
}

/// The colours of the base picture times the palette colour its alpha picks
/// in the first row (the default tint), opaque there.
pub fn bake(base: &[u8], palette: &[u8], palette_width: usize) -> Vec<u8> {
    let width = palette_width.max(1);
    let mut out = Vec::with_capacity(base.len());
    for px in base.as_chunks::<4>().0 {
        let Some(column) = column(px[3], width) else {
            out.extend(px);
            continue;
        };
        let colour = palette.get(column * 4..column * 4 + 3).unwrap_or(&[255, 255, 255]);
        let mul = |c: u8, p: u8| ((u16::from(c) * u16::from(p) + 127) / 255) as u8;
        out.extend([mul(px[0], colour[0]), mul(px[1], colour[1]), mul(px[2], colour[2]), 255]);
    }
    out
}

/// Whether no pixel of a base picture picks a colour, or none does any more: the tint is baked in.
fn is_baked(rgba: &[u8]) -> bool {
    rgba.as_chunks::<4>().0.iter().all(|px| !PICKS.contains(&px[3]))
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

/// The palette of a prop's shader, by Legacy's name of the parameter or Enhanced's. Trees take the slot from a second vertex colour, which is not read.
fn prop_palette(shader: &Shader) -> Option<&str> {
    let name = rage_formats::shaders::name(shader.name_hash)?;
    let palette = shader.sampler(param::TINT_PALETTE_SAMPLER).or_else(|| shader.sampler(param::TINT_PALETTE_TEX))?;
    (name.contains("_tnt") && !name.starts_with("trees") && shader.tint.is_none()).then_some(palette)
}

fn prop_palette_of(drawable: &Drawable, shader: u16) -> Option<usize> {
    let name = prop_palette(drawable.shaders.get(usize::from(shader))?)?;
    drawable.palettes.iter().position(|p| p.name.eq_ignore_ascii_case(name))
}

/// The slot of each vertex: the blue of its colour.
fn colour_slots(mesh: &Mesh) -> Vec<u8> {
    mesh.colors.iter().map(|c| (c[2].clamp(0.0, 1.0) * 255.0).round() as u8).collect()
}

fn palette_from(texture: &Texture) -> Option<TintPalette> {
    let (slots, rows) = (texture.width as usize, texture.height as usize);
    let rgba = texture.to_rgba()?;
    let colours: Vec<[u8; 3]> = rgba.as_chunks::<4>().0.iter().take(slots * rows).map(|c| [c[0], c[1], c[2]]).collect();
    (slots > 0 && colours.len() == slots * rows).then(|| TintPalette { name: texture.name.clone(), slots, colours })
}

/// Colours GTA V's props with a row of their palettes, the first as far as it shows anything
/// ([`start_visible`]), and offers the others like liveries. What has its colours already, or lacks the
/// palette's texture, stays as it is; so it is called again after more textures came. The model's own
/// shaders keep their numbers.
pub fn tint_props(model: &mut LoadedModel) {
    let mut changed = false;
    for k in 0..model.drawables.len() {
        let mut wanted: Vec<String> = Vec::new();
        for name in model.drawables[k].1.shaders.iter().filter_map(prop_palette) {
            if !wanted.iter().any(|w| w.eq_ignore_ascii_case(name)) {
                wanted.push(name.to_owned());
            }
        }
        for name in wanted {
            let known = model.drawables[k].1.palettes.iter().any(|p| p.name.eq_ignore_ascii_case(&name));
            if let Some(palette) = find(model, &name).filter(|_| !known).as_ref().and_then(palette_from) {
                model.drawables[k].1.palettes.push(palette);
            }
        }
        let drawable = &mut model.drawables[k].1;
        if !drawable.palettes.is_empty() {
            crate::palette::keep_numbers(drawable);
            changed |= !tints::colour(drawable, &prop_palette_of, &colour_slots).is_empty();
        }
    }
    if changed {
        model.sort_materials();
        if !model.liveries.has_choice() {
            model.liveries = Liveries::of_palettes(&model.drawables);
            start_visible(model);
        }
    }
}

/// Colours no brighter than this count as black.
const BLACK: u8 = 32;

/// The first row of the race blocks and arrows is black: maps name another one for each object
/// (`tintValue`). A model on its own starts with the first row that is not all black.
fn start_visible(model: &mut LoadedModel) {
    let visible = |row: usize| {
        model.drawables.iter().any(|(_, d)| {
            let colours =
                d.shaders.iter().filter_map(|s| s.tint).filter_map(|t| d.palettes.get(t.palette)?.colour(row, t.slot));
            colours.into_iter().any(|c| c.iter().any(|part| *part > BLACK))
        })
    };
    if let Some(first) = model.liveries.rows.iter().position(|row| visible(*row)) {
        model.choose_livery(first);
    }
}

/// Shows the row of its palettes a map names for an object.
pub(crate) fn show_row(model: &mut LoadedModel, row: u16) {
    let palettes = |d: &Drawable| !d.palettes.is_empty();
    model.drawables.iter_mut().filter(|(_, d)| palettes(d)).for_each(|(_, d)| tints::show(d, usize::from(row)));
}
