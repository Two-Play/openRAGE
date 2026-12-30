//! How the materials of GTA V and RDR2 shine. Each shader reads the picture of it in its own way and
//! weighs it with numbers of the file, which Legacy and Enhanced have alike. RDR2's pictures say what a surface is
//! made of ([`Surface`]).

use rage_resource::Resource;

use super::{Gen, Surface, numbers, param};

/// How a material shines, from the shader's numbers and what it reads in the
/// picture of [`super::Shader::specular_texture`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shine {
    /// Whether the picture says it pixel by pixel; without, it shines alike everywhere, as if
    /// the picture were white.
    pub mapped: bool,
    /// How much the picture's red and green (each squared) and its blue count for how strongly it shines.
    pub strength: [f32; 3],
    pub gloss: Gloss,
    /// How much less it mirrors seen from the front than from the side; `None`: one less the picture's blue.
    pub fresnel: Option<f32>,
    /// How strong the second, wide highlight of a weapon's metal is; 0 for none.
    pub sheen: f32,
}

/// How narrow the highlight is, up to 500 in the units of the game, where the picture is brightest.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Gloss {
    /// By the picture's green, squared.
    Green(f32),
    /// By its alpha.
    Alpha(f32),
    /// By how rough the picture says the surface is, which says all the rest too (RDR2).
    Rough(Surface),
}

impl Shine {
    /// Does not shine, whatever its picture says.
    pub const DULL: Self =
        Self { mapped: false, strength: [0.0; 3], gloss: Gloss::Alpha(0.0), fresnel: Some(0.98), sheen: 0.0 };

    /// As the picture says what it is made of.
    pub(super) fn of(surface: Surface) -> Self {
        Self { mapped: true, strength: [0.0; 3], gloss: Gloss::Rough(surface), fresnel: None, sheen: 0.0 }
    }

    /// How the picture says what it is made of (RDR2).
    pub fn surface(&self) -> Option<Surface> {
        match self.gloss {
            Gloss::Rough(surface) => Some(surface),
            Gloss::Green(_) | Gloss::Alpha(_) => None,
        }
    }
}

/// How the shader called `name` (empty if not known) at `s` shines; `mapped`: it has a picture of it.
pub(super) fn read(res: &Resource, s: u64, name: &str, mapped: bool, layout_gen: Gen) -> Option<Shine> {
    if layout_gen == Gen::Rdr2 {
        return None;
    }
    let number =
        |legacy, enhanced| numbers(res, s, (legacy, enhanced), layout_gen).map(|[v]| v).filter(|v: &f32| *v >= 0.0);
    let is = |starts: &[&str]| starts.iter().any(|start| name.starts_with(start));
    if is(&["ped_default", "vehicle_interior", "vehicle_cloth", "vehicle_dash"]) || name == "ped_decal" {
        return Some(Shine::DULL);
    }
    if is(&["vehicle_mesh", "vehicle_tire"]) {
        // The game's shader has these two numbers itself.
        let (strength, gloss) = ([0.6, 0.0, 0.0], Gloss::Green(460.0));
        return Some(if mapped { Shine { mapped, strength, gloss, fresnel: None, sheen: 0.0 } } else { Shine::DULL });
    }
    let strength = number(param::SPECULAR_INTENSITY, param::SPECULAR_COLOR);
    let gloss = number(param::SPECULAR_FALLOFF, param::SPECULAR_EXPONENT);
    let fresnel = number(param::SPECULAR_FRESNEL, param::FRESNEL).map(|v| v.min(1.0));
    let mask = numbers::<3>(res, s, (param::SPECULAR_MASK, param::SPECULAR_MASK_ENHANCED), layout_gen);
    if !mapped {
        return Some(match strength {
            Some(v) if mask.is_none() => Shine {
                mapped,
                strength: [v, 0.0, 0.0],
                gloss: Gloss::Alpha(gloss.unwrap_or_default()),
                fresnel: Some(fresnel.unwrap_or(0.98)),
                sheen: 0.0,
            },
            _ => Shine::DULL,
        });
    }
    let weapon = is(&["weapon_"]);
    let own = strength.unwrap_or(1.0);
    let sheen = number(param::SPECULAR2_INTENSITY, param::SPECULAR2_INTENSITY).filter(|_| weapon).unwrap_or(0.0);
    let (strength, gloss) = if mask.is_none() && (weapon || is(&["ped"])) {
        ([own, 0.0, 0.0], Gloss::Green(gloss.unwrap_or(0.0)))
    } else {
        // Those without a number take the picture's alpha as it is, in 512ths of the most.
        (mask.unwrap_or([1.0, 0.0, 0.0]).map(|v| v * own), Gloss::Alpha(gloss.unwrap_or(510.0)))
    };
    // The game multiplies the sheen with the other.
    let sheen = sheen * fresnel.unwrap_or(1.0);
    Some(Shine { mapped, strength, gloss, fresnel: Some(fresnel.unwrap_or(0.97)), sheen })
}
