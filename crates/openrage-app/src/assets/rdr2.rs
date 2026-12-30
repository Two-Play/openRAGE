//! The asset explorer's catalogues for Red Dead Redemption 2: vehicles, weapons, peds and props from the game's own
//! metadata (`.meta`, `.ymt`, `.ytyp`), which has the shape of GTA V's. Much of it names things by their hash only: a
//! name is shown when the game has it as text somewhere the reader looks, else the hash stands in its place.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use anyhow::{Context as _, Result};
use rage_crypto::GtaVKeys;

use super::game::Source;
use super::{Asset, Category, dlc_pack};
use crate::models::LoadedModel;
use crate::rdr2::files::{self, File};

pub mod peds;
pub mod props;
pub mod vehicles;
pub mod weapons;

#[cfg(test)]
mod tests;

pub(crate) use peds::PED_FILES;

/// The largest side of a texture for a preview picture, which is drawn at [`super::thumbs::RENDER`].
const PICTURE_TEXTURES: u32 = 1024;

pub struct Rdr2;

impl Source for Rdr2 {
    fn key(&self) -> &'static str {
        "rdr2"
    }

    fn name(&self) -> &'static str {
        "RDR2"
    }

    fn open(&self, game_dir: &Path) -> Result<Option<Arc<GtaVKeys>>> {
        crate::rdr2::collect_missing(game_dir)?;
        crate::rdr2::register(game_dir)?;
        self.prepare(game_dir, &AtomicBool::new(false))?;
        Ok(None)
    }

    fn catalogue(&self, category: Category, game_dir: &Path, _keys: Option<Arc<GtaVKeys>>) -> Vec<Asset> {
        super::thumbs::drop_outdated_rdr2(game_dir);
        catalogue(category, game_dir)
    }

    fn load(&self, game_dir: &Path, _keys: Option<Arc<GtaVKeys>>, asset: &Asset) -> Result<LoadedModel> {
        let path = asset.model_path.as_ref().with_context(|| format!("{} has no model", asset.name))?;
        match asset.category {
            Category::Weapons => crate::models::load_rdr2_weapon(game_dir, path, asset.hash()),
            _ => crate::models::load(game_dir, None, path),
        }
    }

    fn load_for_picture(&self, game_dir: &Path, keys: Option<Arc<GtaVKeys>>, asset: &Asset) -> Result<LoadedModel> {
        crate::models::with_small_textures(PICTURE_TEXTURES, || self.load(game_dir, keys, asset))
    }

    fn prepare(&self, game_dir: &Path, stop: &AtomicBool) -> Result<()> {
        crate::rdr2::finish_indexes(game_dir, stop)?;
        super::thumbs::drop_outdated_rdr2(game_dir);
        Ok(())
    }

    fn dlc<'a>(&self, path: &'a str) -> Option<&'a str> {
        dlc_pack(path)
    }

    /// Weapons and peds are named by hash until some file of the game tells the name: the picture is the same.
    fn picture_name(&self, asset: &Asset) -> String {
        match asset.category {
            Category::Weapons | Category::Peds => format!("{:08x}", asset.hash()),
            Category::Vehicles | Category::Props => asset.name.clone(),
        }
    }
}

/// The `category` assets of the game in `game_dir`. What cannot be read is left out.
pub fn catalogue(category: Category, game_dir: &Path) -> Vec<Asset> {
    let (label, read): (_, fn(&Path) -> Vec<Asset>) = match category {
        Category::Vehicles => ("Reading the vehicles", vehicles::catalogue),
        Category::Weapons => ("Reading the weapons", weapons::catalogue),
        Category::Peds => ("Reading the peds", peds::catalogue),
        Category::Props => ("Reading the props", props::catalogue),
    };
    crate::progress::set(label, 0, 0);
    let assets = rage_rpf::in_own_threads(|| read(game_dir));
    crate::progress::clear();
    assets
}

/// The archive with the game's texts in American English, and the file of those shared by the whole game.
const LANGUAGE: &str = "/data/lang/american_rel.rpf";
const TEXTS: &str = "/data/lang/american_rel.rpf/global.yldb";

/// Adds the texts of a table to `texts`, by the hash of their label.
fn add_texts(file: &File, texts: &mut HashMap<u32, String>) {
    let entries = file.resource().and_then(|res| rage_formats::ldb::parse(&res).ok()).unwrap_or_default();
    texts.extend(entries.into_iter().filter(|e| !e.text.trim().is_empty()).map(|e| (e.hash, e.text)));
}

/// The files whose path ends in one of `ends`, in the order the game reads them; `inside`: how the paths of the
/// archives end that hold them.
fn files_ending(game_dir: &Path, inside: &[&str], ends: &[&str]) -> Vec<File> {
    let is_one = |path: &str, of: &[&str]| of.iter().any(|end| path.ends_with(end));
    files::find(game_dir, &|path| is_one(path, inside), &|path| is_one(path, ends))
}
