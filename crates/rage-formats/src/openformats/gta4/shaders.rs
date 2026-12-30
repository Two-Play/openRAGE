//! The shader lines of GTA IV's openFormats: which parameters a preset
//! writes, in which order.

use std::collections::HashMap;
use std::sync::OnceLock;

use rage_core::hash::joaat;
use rage_resource::{Resource, ResourceError};

use super::super::text::num;
use super::part;
use crate::drawable::floats;
use crate::model::wdr::{pointer_list, ptr, valid};
use crate::ytd::gta4_texture_name;

/// Every shader and the parameters OpenIV writes for it (those its shader
/// table marks as custom). A parameter with `*` is a vector.
pub(super) const PRESETS: &[(&str, &str)] = &[
    ("gta_default gta_alpha gta_decal gta_cutout gta_trees gta_cutout_fence gta_decal_amb_only", "texturesampler"),
    (
        "gta_normal gta_normal_alpha gta_normal_cutout gta_decal_normal_only gta_normal_decal",
        "texturesampler specularfactor specularcolorfactor bumpiness bumpsampler",
    ),
    (
        "gta_normal_spec gta_normal_spec_alpha gta_normal_spec_decal",
        "texturesampler specularfactor specularcolorfactor specmapintmask* bumpiness bumpsampler specsampler",
    ),
    (
        "gta_normal_spec_reflect gta_normal_spec_reflect_alpha gta_normal_spec_cubemap_reflect \
         gta_glass_normal_spec_reflect gta_normal_spec_reflect_decal",
        "texturesampler specularfactor specularcolorfactor specmapintmask* bumpiness reflectivepower \
         bumpsampler specsampler environmentsampler",
    ),
    (
        "gta_normal_spec_reflect_emissive gta_normal_spec_reflect_emissive_alpha \
         gta_normal_spec_reflect_emissivenight gta_normal_spec_reflect_emissivenight_alpha",
        "texturesampler zshift emissivemultiplier specularfactor specularcolorfactor specmapintmask* \
         bumpiness reflectivepower bumpsampler specsampler environmentsampler",
    ),
    (
        "gta_normal_reflect gta_normal_reflect_alpha gta_normal_cubemap_reflect gta_normal_reflect_decal",
        "texturesampler bumpiness reflectivepower bumpsampler environmentsampler",
    ),
    (
        "gta_spec gta_spec_alpha gta_spec_decal gta_glass_spec",
        "texturesampler specularfactor specularcolorfactor specmapintmask* specsampler",
    ),
    (
        "gta_spec_reflect gta_spec_reflect_alpha gta_spec_reflect_decal",
        "texturesampler specularfactor specularcolorfactor specmapintmask* reflectivepower specsampler \
         environmentsampler",
    ),
    (
        "gta_reflect gta_mirror gta_reflect_alpha gta_reflect_decal gta_cubemap_reflect",
        "texturesampler reflectivepower environmentsampler",
    ),
    (
        "gta_glass",
        "texturesampler specularfactor specularcolorfactor bumpiness reflectivepower bumpsampler \
         environmentsampler",
    ),
    ("gta_glass_reflect", "texturesampler specularfactor specularcolorfactor reflectivepower environmentsampler"),
    (
        "gta_glass_emissive gta_glass_emissive_alpha gta_glass_emissivenight gta_glass_emissivenight_alpha",
        "texturesampler zshift emissivemultiplier specularfactor specularcolorfactor bumpiness \
         reflectivepower bumpsampler environmentsampler",
    ),
    (
        "gta_parallax gta_parallax_steep",
        "texturesampler parallaxscalebias specularfactor specularcolorfactor bumpiness bumpsampler",
    ),
    (
        "gta_parallax_specmap",
        "texturesampler parallaxscalebias specularfactor specularcolorfactor specmapintmask* bumpiness \
         bumpsampler specsampler",
    ),
    (
        "gta_emissive gta_emissive_alpha gta_emissivestrong gta_emissivestrong_alpha gta_emissivenight \
         gta_emissivenight_alpha",
        "texturesampler zshift emissivemultiplier",
    ),
    ("gta_wire", "texturesampler fade_thickness"),
    ("gta_grass", "texturesampler matGrassTransform* plantColor* vecCameraPos* fadeAlphaDist* TextureGrassSampler"),
    ("gta_radar", "specularfactor specularcolorfactor bumpiness texturesampler bumpsampler"),
    ("null gta_spec_const gta_decal_glue gta_rmptfx_mesh", "texturesampler specularfactor specularcolorfactor"),
    ("gta_diffuse_instance", "texturesampler gWorldInstanceMatrix* gWorldInstanceInverseTranspose*"),
    ("gta_terrain_va_4lyr", "texturesampler_layer0 texturesampler_layer1 texturesampler_layer2 texturesampler_layer3"),
    ("gta_terrain_va_3lyr", "texturesampler_layer0 texturesampler_layer1 texturesampler_layer2"),
    ("gta_terrain_va_2lyr", "texturesampler_layer0 texturesampler_layer1"),
    ("gta_decal_dirt", "texturesampler dirtdecalmask* specularfactor specularcolorfactor"),
    (
        "gta_vehicle_badges gta_vehicle_generic",
        "texturesampler matdiffusecolor* specularfactored specularcolorfactored specmapintmask* bumpiness* \
         reflectivepowered bumpsampler specsampler",
    ),
    (
        "gta_vehicle_chrome gta_vehicle_rubber gta_vehicle_lights gta_vehicle_vehglass",
        "texturesampler matdiffusecolor* specularfactored specularcolorfactored specmapintmask* \
         reflectivepowered dirtsampler specsampler",
    ),
    (
        "gta_vehicle_interior gta_vehicle_shuts",
        "texturesampler matdiffusecolor* specularfactored specularcolorfactored specmapintmask* \
         reflectivepowered bumpsampler specsampler",
    ),
    (
        "gta_vehicle_interior2",
        "texturesampler matdiffusecolor* specularfactored specularcolorfactored specmapintmask* \
         reflectivepowered specsampler",
    ),
    (
        "gta_vehicle_lightsemissive",
        "texturesampler matdiffusecolor* emissivemultiplier dimmerset* specularfactored \
         specularcolorfactored specmapintmask* reflectivepowered dirtsampler specsampler",
    ),
    (
        "gta_vehicle_mesh gta_vehicle_tire",
        "texturesampler matdiffusecolor* specularfactored specularcolorfactored specmapintmask* \
         reflectivepowered dirtsampler bumpsampler specsampler",
    ),
    (
        "gta_vehicle_paint1 gta_vehicle_nosplash gta_vehicle_nowater gta_vehicle_paint2 gta_vehicle_rims2",
        "texturesampler matdiffusecolor* specularfactored specularcolorfactored specmapintmask* \
         specular2factored* specular2colorintensityed* reflectivepowered dirtsampler specsampler",
    ),
    (
        "gta_vehicle_paint3",
        "texturesampler matdiffusecolor* specularfactored specularcolorfactored specmapintmask* \
         specular2factored* specular2colorintensityed* reflectivepowered diffuse2specmod* texturesampler2 \
         dirtsampler specsampler",
    ),
    (
        "gta_ped gta_ped_alpha gta_hair_sorted_alpha gta_hair_sorted_alpha_expensive",
        "texturesampler bumpsampler specularfactor specularcolorfactor specmapintmask* specsampler bumpiness",
    ),
    (
        "gta_ped_reflect gta_ped_reflect_alpha",
        "texturesampler reflectivepower environmentsampler bumpsampler specularfactor specularcolorfactor \
         specmapintmask* specsampler bumpiness",
    ),
    (
        "gta_ped_skin gta_ped_skin_blendshape",
        "texturesampler subcolor* bumpsampler specularfactor specularcolorfactor specmapintmask* \
         specsampler bumpiness",
    ),
];

/// A parameter of a shader as the file has it.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// A texture by its name, and whether it is inside the model.
    Texture { name: Option<String>, inside: bool },
    /// Numbers, each with its address in the file.
    Numbers(Vec<(u64, f32)>),
}

/// A shader of a drawable.
#[derive(Debug, Clone, PartialEq)]
pub struct ShaderLine {
    /// Its file, `gta_default.sps`.
    pub preset: String,
    pub values: Vec<Value>,
}

impl ShaderLine {
    /// The line of the shader, textures inside the model being in the folder `dir`.
    pub fn text(&self, dir: &str) -> String {
        let mut line = self.preset.clone();
        for v in &self.values {
            line.push(' ');
            line.push_str(&match v {
                Value::Texture { name: None, .. } => "null".to_owned(),
                Value::Texture { name: Some(name), inside: true } => format!("{dir}\\{}.dds", part(name)),
                Value::Texture { name: Some(name), inside: false } => part(name),
                Value::Numbers(values) => values.iter().map(|&(_, v)| num(v)).collect::<Vec<_>>().join(";"),
            });
        }
        line
    }
}

/// The shaders of the drawable at `root`; none for one that uses those of another.
pub fn shader_lines(res: &Resource, root: u64) -> Result<Vec<ShaderLine>, ResourceError> {
    let group = ptr(res, root + 0x08)?;
    if !valid(res, group) {
        return Ok(Vec::new());
    }
    let dictionary = ptr(res, group + 0x04)?;
    let inside = if valid(res, dictionary) { pointer_list(res, dictionary + 0x18)? } else { Vec::new() };
    pointer_list(res, group + 0x08)?.into_iter().map(|s| shader(res, s, &inside)).collect()
}

/// The name of the preset: the shader's file, which few shaders leave out.
fn preset(res: &Resource, shader: u64) -> Result<String, ResourceError> {
    let name = |at: u64| -> Result<Option<String>, ResourceError> {
        let p = ptr(res, at)?;
        Ok(if valid(res, p) { Some(res.string(p)?).filter(|n| !n.is_empty()) } else { None })
    };
    Ok(match (name(shader + 0x48)?, name(shader + 0x44)?) {
        (_, Some(effect)) if effect.eq_ignore_ascii_case("rage_default") => "null.sps".to_owned(),
        (Some(preset), _) => part(&preset),
        (None, Some(effect)) => format!("{}.sps", part(&effect)),
        (None, None) => format!("0x{:08X}.sps", res.u32(shader + 0x28)?),
    })
}

fn shader(res: &Resource, shader: u64, inside: &[u64]) -> Result<ShaderLine, ResourceError> {
    let preset = preset(res, shader)?;
    let stem = preset.rsplit_once('.').map_or(preset.as_str(), |(s, _)| s);
    let known = PRESETS.iter().find(|(presets, _)| presets.split(' ').any(|p| p.eq_ignore_ascii_case(stem)));
    let count = u64::from(res.u32(shader + 0x1C)?);
    let (pointers, types, hashes) = (ptr(res, shader + 0x14)?, ptr(res, shader + 0x24)?, ptr(res, shader + 0x34)?);
    let find = |hash: u32| -> Result<Option<(u64, u8)>, ResourceError> {
        for i in 0..count {
            if res.u32(hashes + i * 4)? == hash {
                return Ok(Some((ptr(res, pointers + i * 4)?, res.u8(types + i)?)));
            }
        }
        Ok(None)
    };
    let mut values = Vec::new();
    // A shader OpenIV does not know (a mod's) is written with its textures only.
    let Some((_, parameters)) = known else {
        for i in 0..count {
            if res.u8(types + i)? == 0 {
                values.push(texture(res, ptr(res, pointers + i * 4)?, inside)?);
            }
        }
        return Ok(ShaderLine { preset, values });
    };
    for name in parameters.split(' ') {
        let vector = name.ends_with('*');
        let Some((at, kind)) = find(joaat(name.trim_end_matches('*')))? else {
            values.push(Value::Texture { name: None, inside: false });
            continue;
        };
        values.push(match kind {
            0 => texture(res, at, inside)?,
            _ if !valid(res, at) => Value::Texture { name: None, inside: false },
            rows => numbers(res, at, rows, vector)?,
        });
    }
    Ok(ShaderLine { preset, values })
}

fn texture(res: &Resource, at: u64, inside: &[u64]) -> Result<Value, ResourceError> {
    if !valid(res, at) {
        return Ok(Value::Texture { name: None, inside: false });
    }
    let name = ptr(res, at + 0x14)?;
    let name = if valid(res, name) { gta4_texture_name(&res.string(name)?).to_owned() } else { String::new() };
    Ok(Value::Texture { name: Some(name).filter(|n| !n.is_empty()), inside: inside.contains(&at) })
}

/// A number, or a vector, whose fourth number may not be set.
fn numbers(res: &Resource, at: u64, rows: u8, vector: bool) -> Result<Value, ResourceError> {
    let mut values = Vec::new();
    for row in 0..u64::from(rows) {
        let v: [f32; 4] = floats(res, at + row * 16)?;
        let count = if vector || rows > 1 { v.iter().take_while(|x| !x.is_nan()).count() } else { 1 };
        values.extend((0..).zip(&v[..count]).map(|(k, &x)| (at + row * 16 + k * 4, x)));
    }
    Ok(Value::Numbers(values))
}

/// The name of a shader parameter from its hash.
pub(crate) fn param_name(hash: u32) -> Option<&'static str> {
    static TABLE: OnceLock<HashMap<u32, &'static str>> = OnceLock::new();
    let names = || PRESETS.iter().flat_map(|(_, p)| p.split(' ')).map(|n| n.trim_end_matches('*'));
    TABLE.get_or_init(|| names().map(|n| (joaat(n), n)).collect()).get(&hash).copied()
}
