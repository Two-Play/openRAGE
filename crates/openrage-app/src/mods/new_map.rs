//! New `.ymap` and `.ytyp` files of GTA V and Red Dead Redemption 2 that hold nothing yet, to be edited as XML.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Result, bail};
use rage_core::game::{Game, Gta5Edition};
use rage_crypto::GtaVKeys;
use rage_formats::meta::new::{self, Kind};

use crate::batch::game_of;
use crate::formats::extension;
use crate::mods::install;

/// Whether a new map or object type file can be put into the folder of `game` that is open: one inside an archive,
/// or on disk. (Files beside the archives of Red Dead Redemption 2 are not loaded.)
pub fn possible(game: Game, on_disk: bool) -> bool {
    match game {
        Game::Gta5(_) => true,
        Game::Rdr2 => !on_disk,
        _ => false,
    }
}

/// The bytes of a new file to put at `vpath`, which ends in `.ymap` or `.ytyp`. Refused when something is there
/// already.
pub fn empty(game_dir: &Path, vpath: &str, keys: Option<Arc<GtaVKeys>>) -> Result<Vec<u8>> {
    let name = vpath.rsplit('/').next().unwrap_or(vpath);
    let Some(kind) = Kind::of_extension(&extension(name)) else {
        bail!("{name}: the name has to end in .ymap or .ytyp");
    };
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    if stem.is_empty() {
        bail!("{name}: the file needs a name");
    }
    let game = game_of(game_dir);
    if !possible(game, install::split(game_dir, vpath).is_none()) {
        match game {
            Game::Rdr2 => bail!(
                "Red Dead Redemption 2 loads no files beside its archives; open a folder inside one of them to create \
                 one there"
            ),
            other => {
                bail!("new maps can only be created for GTA V and Red Dead Redemption 2, not for {}", other.name())
            }
        }
    }
    if rage_mods::resolve(game_dir, vpath, keys).is_ok() {
        bail!("{vpath} is there already");
    }
    if game == Game::Rdr2 {
        return Ok(rage_rpf::rpf8::stream_file(&new::rdr2(kind, stem)?, true)?);
    }
    Ok(new::gta5(kind, game == Game::Gta5(Gta5Edition::Enhanced), stem)?)
}
