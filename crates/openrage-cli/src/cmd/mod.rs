//! One module per group of commands; `main.rs` dispatches to them.

mod archive;
mod asi;
mod audiodata;
mod collision_xml;
mod compare;
mod dlc;
mod edit;
mod formats;
mod gta6;
mod materials;
mod new_archive;
mod oiv;
mod openformats;
mod plugin;
mod rdr2;
mod rdr2_collision;
mod rdr2_model_xml;
mod resource;
mod search;
mod shaders;
mod update;
mod verify;
mod verify_gta4;
mod verify_rdr2;
pub(crate) mod verify_route;
mod view;
mod ypt;

pub(crate) use archive::*;
pub(crate) use asi::*;
pub(crate) use audiodata::*;
pub(crate) use compare::*;
pub(crate) use dlc::*;
pub(crate) use edit::*;
pub(crate) use formats::*;
pub(crate) use gta6::*;
pub(crate) use materials::*;
pub(crate) use new_archive::*;
pub(crate) use oiv::*;
pub(crate) use openformats::*;
pub(crate) use plugin::*;
pub(crate) use rdr2::*;
pub(crate) use resource::*;
pub(crate) use search::*;
pub(crate) use shaders::*;
pub(crate) use update::*;
pub(crate) use verify::*;
pub(crate) use verify_gta4::*;
pub(crate) use verify_rdr2::*;
pub(crate) use view::*;
pub(crate) use ypt::*;

/// What a path is for commands that read files. GTA VI's changed files are only seen in OpenRAGE, so they
/// are read in place of the game's; for the other games these commands read the game's own files.
pub(crate) fn shown(
    game_dir: &std::path::Path,
    path: &str,
    keys: Option<std::sync::Arc<rage_crypto::GtaVKeys>>,
) -> anyhow::Result<rage_rpf::vfs::Node> {
    Ok(if openrage_app::gta6::install::is_gta6(game_dir) {
        rage_mods::resolve(game_dir, path, keys)?.0
    } else {
        rage_rpf::vfs::resolve(game_dir, path, keys)?
    })
}
