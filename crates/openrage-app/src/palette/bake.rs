//! Baking one colour texture of a palette shader for one slot.

use rage_formats::texture::{Format, Texture};
use rage_formats::ytd::TextureDictionary;

use super::{Kind, VehicleSlot, bake_tint, bake_vehicle, palette_at};

/// What a baked colour texture is made from.
pub(super) struct Bake<'a> {
    pub kind: &'a Kind,
    pub slot: u8,
    pub vehicle_slots: Option<&'a Vec<VehicleSlot>>,
    pub shade_name: &'a str,
    pub palette_name: &'a str,
}

/// Bakes the texture `new_name` into `baked` unless it is there already;
/// `None` when its textures are missing.
pub(super) fn ensure_baked(
    baked: &mut Vec<Texture>,
    own: Option<&TextureDictionary>,
    external: &[(String, TextureDictionary)],
    bake: &Bake,
    new_name: &str,
) -> Option<()> {
    if !baked.iter().any(|t| t.name == new_name) {
        baked.push(bake_texture(own, external, bake, new_name)?);
    }
    Some(())
}

/// A texture by name: from the model's own dictionary, else from the external ones.
fn find_texture(
    own: Option<&TextureDictionary>,
    external: &[(String, TextureDictionary)],
    name: &str,
) -> Option<Texture> {
    let f = |t: &TextureDictionary| t.textures.iter().find(|x| x.name.eq_ignore_ascii_case(name)).cloned();
    own.and_then(f).or_else(|| external.iter().find_map(|(_, t)| f(t)))
}

/// The colour texture `new_name`: the shade coloured from the palette.
fn bake_texture(
    own: Option<&TextureDictionary>,
    external: &[(String, TextureDictionary)],
    bake: &Bake,
    new_name: &str,
) -> Option<Texture> {
    let shade = find_texture(own, external, bake.shade_name)?;
    let palette = find_texture(own, external, bake.palette_name)?;
    let (rgba, pal) = (shade.to_rgba()?, palette.to_rgba()?);
    let (w, h) = (palette.width.max(1) as usize, palette.height.max(1) as usize);
    let data = baked_pixels(bake, &rgba, &pal, w, h)?;
    Some(Texture {
        name: new_name.to_owned(),
        width: shade.width.max(1),
        height: shade.height.max(1),
        depth: 1,
        levels: 1,
        format: Format::R8G8B8A8_UNORM,
        dimension: shade.dimension,
        usage: shade.usage,
        data,
    })
}

/// The shade's pixels (RGBA) coloured from a `w` × `h` palette (RGBA).
fn baked_pixels(bake: &Bake, rgba: &[u8], pal: &[u8], w: usize, h: usize) -> Option<Vec<u8>> {
    Some(match bake.kind {
        Kind::Vehicle { .. } => bake_vehicle(rgba, pal, w, h, *bake.vehicle_slots?.get(bake.slot as usize)?),
        Kind::Tint { .. } => bake_tint(rgba, palette_at(pal, w, h, 0, bake.slot as f32)),
    })
}
