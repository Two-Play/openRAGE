//! The names of shaders, presets and parameters, which the files (all but GTA IV's shaders) only have hashes of.

use std::collections::HashMap;
use std::sync::OnceLock;

use super::{Layout, preset_hash};
use crate::{openformats, shaders, ydr_xml};

/// The name of a parameter: known names, else `hash_XXXXXXXX` (Red Dead Redemption 2: `unk_0xXXXXXXXX`).
pub(super) fn param_name(layout: Layout, hash: u32) -> String {
    match layout {
        Layout::Rdr2 => ydr_xml::name_of(hash),
        Layout::Gta4 => {
            openformats::gta4::param_name(hash).map_or_else(|| openformats::param_name(hash).0, str::to_owned)
        }
        Layout::Legacy | Layout::Enhanced | Layout::Gta6 => openformats::param_name(hash).0,
    }
}

pub(super) fn shader_name(layout: Layout, hash: u32) -> String {
    if layout == Layout::Rdr2 { ydr_xml::name_of(hash) } else { openformats::shader_name(hash) }
}

/// The presets of GTA V that are not named like a shader.
const PRESETS: &str = "\
    albedo_alpha billboard_nobump blend_2lyr clouds_altitude clouds_anim clouds_animsoft clouds_billboard_fast \
    clouds_billboard_soft clouds_fast clouds_fog clouds_soft cpv_only cubemap_reflect cutout cutout_hard \
    cutout_spec_tnt cutout_tnt cutout_um decal_amb_only decal_diff_only_um decal_normal_blend_2lyr \
    decal_normal_spec_um grass_batch_camera_aligned grass_batch_camera_facing grass_camera_aligned \
    grass_camera_facing grass_fur_lod grass_fur_tnt gta_alpha gta_cubemap_reflect gta_cutout gta_cutout_fence \
    gta_decal gta_decal_amb_only gta_decal_dirt gta_decal_glue gta_decal_normal_only gta_default gta_emissive \
    gta_emissive_alpha gta_emissivenight gta_emissivenight_alpha gta_emissivestrong gta_emissivestrong_alpha \
    gta_glass gta_glass_emissive gta_glass_emissive_alpha gta_glass_emissivenight gta_glass_emissivenight_alpha \
    gta_glass_normal_spec_reflect gta_glass_reflect gta_glass_spec gta_hair_sorted_alpha_expensive gta_leaves \
    gta_mirror gta_normal gta_normal_alpha gta_normal_cubemap_reflect gta_normal_cutout gta_normal_decal \
    gta_normal_reflect gta_normal_reflect_alpha gta_normal_reflect_decal gta_normal_reflect_screendooralpha \
    gta_normal_screendooralpha gta_normal_spec gta_normal_spec_alpha gta_normal_spec_cubemap_reflect \
    gta_normal_spec_decal gta_normal_spec_decal_nopuddle gta_normal_spec_reflect gta_normal_spec_reflect_alpha \
    gta_normal_spec_reflect_decal gta_normal_spec_reflect_emissive gta_normal_spec_reflect_emissive_alpha \
    gta_normal_spec_reflect_emissivenight gta_normal_spec_reflect_emissivenight_alpha \
    gta_normal_spec_screendooralpha gta_parallax gta_parallax_specmap gta_parallax_steep gta_radar gta_reflect \
    gta_reflect_alpha gta_reflect_decal gta_rmptfx_mesh gta_spec gta_spec_alpha gta_spec_const gta_spec_decal \
    gta_spec_reflect gta_spec_reflect_alpha gta_spec_reflect_decal gta_spec_reflect_screendooralpha \
    gta_spec_screendooralpha gta_trees mirror normal_cutout normal_cutout_tnt normal_cutout_um \
    normal_decal_tnt_pxm normal_detail_tnt_dpm normal_diffspec_detail_dpm_tnt normal_diffspec_detail_dpm_wind \
    normal_diffspec_detail_tnt_dpm normal_diffspec_dpm normal_reflect_screendooralpha normal_spec_cutout \
    normal_spec_cutout_tnt normal_spec_detail_dpm_texdecal_tnt normal_spec_detail_tnt_dpm \
    normal_spec_reflect_alpha normal_spec_tnt_pxm normal_spec_twiddle_tnt normal_terrain_wet_pxm normal_tnt_pxm \
    normal_wind parallax_steep ped_decal_medals ped_default_cutout ped_hair_cutout_alpha_cloth \
    ped_hair_spiked_enveff ped_hair_spiked_mask ped_hair_spiked_noalpha ptfx_model rage_billboard_nobump \
    rage_default silhouettelayer spec_reflect_screendooralpha terrain_cb_4lyr_2tex_blend \
    terrain_cb_4lyr_2tex_blend_lod terrain_cb_4lyr_2tex_pxm terrain_cb_4lyr_cm terrain_cb_4lyr_cm_tnt \
    terrain_cb_4lyr_pxm terrain_cb_4lyr_spec terrain_cb_w_4lyr_2tex_blend_lod terrain_cb_w_4lyr_2tex_blend_pxm \
    terrain_cb_w_4lyr_2tex_blend_pxm_spm terrain_cb_w_4lyr_2tex_blend_pxm_tn_spm \
    terrain_cb_w_4lyr_2tex_blend_pxm_tt_spm terrain_cb_w_4lyr_2tex_blend_tt terrain_cb_w_4lyr_2tex_blend_ttn \
    terrain_cb_w_4lyr_2tex_pxm terrain_cb_w_4lyr_cm terrain_cb_w_4lyr_cm_pxm terrain_cb_w_4lyr_cm_pxm_tnt \
    terrain_cb_w_4lyr_cm_tnt terrain_cb_w_4lyr_cm_tnt_pxm terrain_cb_w_4lyr_pxm terrain_cb_w_4lyr_pxm_spm \
    terrain_cb_w_4lyr_spec terrain_cb_w_4lyr_spec_int terrain_cb_w_4lyr_spec_int_pxm terrain_cb_w_4lyr_spec_pxm \
    trees_camera_facing trees_lod2d trees_normal_diffspec_tnt trees_normal_spec_camera_aligned \
    trees_normal_spec_camera_aligned_tnt trees_normal_spec_camera_facing trees_normal_spec_camera_facing_tnt \
    trees_normal_spec_tnt trees_normal_spec_wind trees_shadow_proxy water_foam";

/// The name of the GTA V preset whose file name has this hash.
pub(super) fn preset_name(hash: u32) -> String {
    static TABLE: OnceLock<HashMap<u32, &'static str>> = OnceLock::new();
    let table =
        TABLE.get_or_init(|| shaders::names().chain(PRESETS.split_whitespace()).map(|n| (preset_hash(n), n)).collect());
    table.get(&hash).map_or_else(|| unknown_preset(hash), |n| (*n).to_owned())
}

/// What a preset is called whose name is not known: a mod's.
pub fn unknown_preset(hash: u32) -> String {
    format!("hash_{hash:08X}")
}
