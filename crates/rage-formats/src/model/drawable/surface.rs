//! What the surfaces of RDR2 are made of. A picture (`…_ma`) says it pixel by pixel; its shaders read it in
//! two ways, and numbers of the file weigh it.

use rage_resource::Resource;

use super::{Gen, Shader, param, sga_number};

/// How a shader of RDR2 reads the picture of [`Shader::specular_texture`]: how much of a metal the surface is, how
/// rough, how much light its hollows get and how much it is cloth.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Surface {
    /// The order of the channels.
    pub channels: Channels,
    /// Hollows are as dark as the picture says divided by this: all lighter ones get the whole light. At 0 all do.
    pub cavity: f32,
    /// How much more than other things that are no metal it mirrors: twice as much at 1, nothing at -1.
    pub fresnel: f32,
    /// How much smoother dark colours are than light ones, 0 to 1.
    pub by_colour: f32,
    /// Clear glass: what it mirrors shows even where its picture is see-through, which it nearly is everywhere.
    pub clear: bool,
}

/// What red, green, blue and alpha hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channels {
    /// Of peds and horses: metal, roughness, cloth, light in hollows.
    Ped,
    /// Of all else: metal, roughness, light in hollows, and how little it is cloth.
    Other,
}

/// How the shader at `s` reads its picture; `None` if it has none, or is not one of these.
pub(super) fn read(res: &Resource, s: u64, shader: &Shader, layout_gen: Gen) -> Option<Surface> {
    if layout_gen != Gen::Rdr2 || !param::MATERIAL.iter().any(|p| shader.sampler(*p).is_some()) {
        return None;
    }
    let name = crate::ydr_xml::names::known(shader.name_hash).unwrap_or_default();
    let of_ped = name.starts_with("ped_") || name.starts_with("horse_");
    let number = |names: [u32; 2]| names.into_iter().find_map(|name| sga_number(res, s, name));
    // All shaders that work like this have that number.
    let cavity = number(param::CAVITY)?;
    Some(Surface {
        channels: if of_ped { Channels::Ped } else { Channels::Other },
        cavity: cavity.max(0.0),
        fresnel: number([param::FRESNEL, param::LYR0_FRESNEL]).unwrap_or(0.0).max(-1.0),
        by_colour: sga_number(res, s, param::ROUGHNESS_BY_COLOUR).unwrap_or(0.0).clamp(0.0, 1.0),
        clear: name.contains("glass"),
    })
}
