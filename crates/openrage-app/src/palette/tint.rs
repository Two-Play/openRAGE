//! The colours of a tint palette on the vertices of a mesh ([`Mesh::tints`]).

use super::{DEBUG_PALETTE, find_texture, keep_numbers, picture};
use rage_formats::drawable::{Drawable, Mesh, Shader, param};
use rage_formats::texture::Texture;
use rage_formats::ytd::TextureDictionary;

/// The first row of a palette.
struct Row(Vec<[u8; 3]>);

impl Row {
    fn of(palette: &Texture) -> Option<Self> {
        let rgba = palette.to_rgba()?;
        let row = rgba.as_chunks::<4>().0.iter().take(palette.width as usize).map(|[r, g, b, _]| [*r, *g, *b]);
        Some(Self(row.collect())).filter(|r| !r.0.is_empty())
    }

    /// The colour of a vertex: as in the game its blue, from 0 to 1, is the place in the row.
    fn at(&self, colour: &[f32; 4]) -> [u8; 3] {
        let place = (colour[2].clamp(0.0, 1.0) * self.0.len() as f32) as usize;
        self.0[place.min(self.0.len() - 1)]
    }
}

/// What a shader's palette colours.
enum Where {
    /// The colour texture, this much.
    Base(f32),
    /// The overlay: a copy of the colour texture as opaque as the palette colours it.
    Overlay(Texture),
}

/// Colours the vertices of all meshes whose shaders have a tint palette; the pictures that takes are added to
/// `external`.
pub(super) fn apply(drawables: &mut [(String, Drawable)], external: &mut Vec<(String, TextureDictionary)>) {
    let mut made: Vec<Texture> = Vec::new();
    for (_, d) in drawables {
        let palettes: Vec<Option<Row>> = d.shaders.iter().map(|s| palette(s, d, external)).collect();
        if palettes.iter().all(Option::is_none) {
            continue;
        }
        keep_numbers(d);
        for (i, row) in palettes.iter().enumerate() {
            let Some(row) = row else { continue };
            let is_tinted = |m: &Mesh| usize::from(m.shader) == i && m.colors.len() == m.positions.len();
            if !d.meshes.iter().any(is_tinted) {
                continue;
            }
            let own = d.textures.as_ref();
            let (amount, overlay) = match place(&d.shaders[i], own, external) {
                Where::Base(amount) => (amount, None),
                Where::Overlay(texture) => (d.shaders[i].tinting.amount, Some(texture)),
            };
            let second = d.shaders[i].tinting.second;
            for mesh in d.meshes.iter_mut().filter(|m| is_tinted(m)) {
                let part = match (&overlay, second) {
                    (Some(_), _) => 0,
                    (None, true) => 128,
                    (None, false) => 255,
                };
                let colour = |c: &[f32; 4]| {
                    let [r, g, b] = row.at(c).map(|v| (255.0 - (255.0 - f32::from(v)) * amount).round() as u8);
                    [r, g, b, part]
                };
                mesh.tints = mesh.colors.iter().map(colour).collect();
                if overlay.is_some() {
                    mesh.uvs1 = mesh.uvs.clone();
                }
            }
            if let Some(texture) = overlay {
                d.shaders[i].samplers.push((param::DIFFUSE_TEX2, texture.name.clone()));
                if !made.iter().any(|t| t.name == texture.name) {
                    made.push(texture);
                }
            }
        }
    }
    if !made.is_empty() {
        external.push(("tint masks (baked)".to_owned(), super::dictionary(made)));
    }
}

/// The shaders of leaves. Their vertex colours say how the wind moves them; the few that name a palette (the bald
/// cypress' moss) name one made from those, of random colours.
const LEAVES: [&str; 2] = ["trees_standard", "trees_standard_frag"];

/// The palette a shader's colour texture is multiplied with.
fn palette(shader: &Shader, d: &Drawable, external: &[(String, TextureDictionary)]) -> Option<Row> {
    shader.base_texture()?;
    if LEAVES.iter().any(|name| rage_core::hash::joaat(name) == shader.name_hash) {
        return None;
    }
    if shader.sampler(param::VEH_TINT_PALETTE_TEX).is_some() || shader.tinting.amount <= 0.0 {
        return None;
    }
    let name = shader.sampler(param::TINT_PALETTE_TEX).filter(|p| !p.eq_ignore_ascii_case(DEBUG_PALETTE))?;
    Row::of(find_texture(d.textures.as_ref(), external, name)?)
}

/// Where a shader's palette colours. A shader that has an overlay already is coloured evenly, as much as its mask on
/// average.
fn place(shader: &Shader, own: Option<&TextureDictionary>, external: &[(String, TextureDictionary)]) -> Where {
    let all = Where::Base(shader.tinting.amount);
    let mask = param::MATERIAL_B.iter().find_map(|p| shader.sampler(*p)).filter(|_| shader.tinting.masked);
    let Some(mask) = mask.and_then(|name| find_texture(own, external, name)) else { return all };
    let Some(pixels) = mask.to_rgba() else { return all };
    let alpha = || pixels.as_chunks::<4>().0.iter().map(|p| p[3]);
    let (Some(least), Some(most)) = (alpha().min(), alpha().max()) else { return all };
    if most - least > 24
        && shader.overlay_texture().is_none()
        && let Some(texture) = masked(shader, own, external, mask, &pixels)
    {
        return Where::Overlay(texture);
    }
    let mean = alpha().map(f64::from).sum::<f64>() / alpha().count().max(1) as f64 / 255.0;
    Where::Base(shader.tinting.amount * mean as f32)
}

/// The colour texture of `shader` with the alpha of `mask`, whose pixels are `pixels`.
fn masked(
    shader: &Shader,
    own: Option<&TextureDictionary>,
    external: &[(String, TextureDictionary)],
    mask: &Texture,
    pixels: &[u8],
) -> Option<Texture> {
    let base = find_texture(own, external, shader.base_texture()?)?;
    let mut rgba = base.to_rgba()?;
    let (w, h) = (base.width.max(1) as usize, base.height.max(1) as usize);
    let (mw, mh) = (mask.width.max(1) as usize, mask.height.max(1) as usize);
    for (i, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i % w * mw / w, i / w * mh / h);
        pixel[3] = pixels.get((y.min(mh - 1) * mw + x) * 4 + 3).copied().unwrap_or(255);
    }
    Some(picture(format!("{}+{}", base.name, mask.name), base, rgba))
}
