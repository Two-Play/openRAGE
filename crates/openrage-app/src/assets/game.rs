//! The games the asset explorer knows. Each has a module of its own that
//! implements [`Source`]; to add one, write that module and give the game a
//! variant of [`Game`], a place in [`Game::ALL`] and an arm in [`Game::source`].
//! Everything else (the pages, pictures, packs and caches) asks the game.

use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
use rage_crypto::GtaVKeys;

use super::{Asset, Category};
use crate::models::LoadedModel;

/// A game with asset catalogues.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Game {
    /// GTA V, Legacy and Enhanced.
    #[default]
    Gta5,
    /// GTA IV with its episodes.
    Gta4,
    /// GTA VI.
    Gta6,
}

/// What the asset explorer needs to know of a game.
pub trait Source: Sync {
    /// Short name in picture paths, picture packs and settings (`gta5`).
    /// It keeps the pictures of the games apart: never use one twice.
    fn key(&self) -> &'static str;

    /// Name shown to the user (`GTA V`).
    fn name(&self) -> &'static str;

    /// Whether `dir` is an installation of the game.
    fn is_dir(&self, dir: &Path) -> bool;

    /// Makes the game's archives readable without a window (`--thumbs`):
    /// registers its formats and returns the GTA V keys if it needs them.
    fn open(&self, game_dir: &Path) -> Result<Option<Arc<GtaVKeys>>>;

    /// The assets of `category`, in the order the page shows them.
    fn catalogue(&self, category: Category, game_dir: &Path, keys: Option<Arc<GtaVKeys>>) -> Vec<Asset>;

    /// The asset's model, with its textures.
    fn load(&self, game_dir: &Path, keys: Option<Arc<GtaVKeys>>, asset: &Asset) -> Result<LoadedModel>;

    /// The DLC pack or episode a file belongs to, `None` for the base game.
    fn dlc<'a>(&self, path: &'a str) -> Option<&'a str>;

    /// The name of the asset's picture. A game that can hold two assets of one
    /// name in a category must tell them apart here.
    fn picture_name(&self, asset: &Asset) -> String {
        asset.name.clone()
    }

    /// Whether picture packs are published for the game. Without, none is
    /// offered: the pictures are made on this computer.
    fn picture_pack(&self) -> bool {
        false
    }

    /// Whether the game loads a folder of mods, so that assets can be marked
    /// as changed by one.
    fn mods(&self) -> bool {
        true
    }
}

impl Game {
    /// Every game, in the order the page names them.
    pub const ALL: [Self; 3] = [Self::Gta5, Self::Gta4, Self::Gta6];

    /// The module that knows the game.
    pub fn source(self) -> &'static dyn Source {
        match self {
            Self::Gta5 => &super::gta5::Gta5,
            Self::Gta4 => &super::gta4::Gta4,
            Self::Gta6 => &super::gta6::Gta6,
        }
    }

    /// The game installed in `dir`, if it has catalogues.
    pub fn of(dir: &Path) -> Option<Self> {
        Self::ALL.into_iter().find(|g| g.source().is_dir(dir))
    }

    /// See [`Source::key`].
    pub fn key(self) -> &'static str {
        self.source().key()
    }
}

/// The names of the games with catalogues (`GTA V`), as the page names them.
pub fn supported_games() -> Vec<&'static str> {
    Game::ALL.into_iter().map(|g| g.source().name()).collect()
}

/// Whether the asset explorer has catalogues for the game in `game_dir`.
pub fn supports(game_dir: &Path) -> bool {
    Game::of(game_dir).is_some()
}

/// The `category` assets of the game in `game_dir`; none for a game without catalogues.
pub fn catalogue(category: Category, game_dir: &Path, keys: Option<Arc<GtaVKeys>>) -> Vec<Asset> {
    let Some(game) = Game::of(game_dir) else { return Vec::new() };
    let mut list = game.source().catalogue(category, game_dir, keys);
    for asset in &mut list {
        (asset.game, asset.category) = (game, category);
    }
    list
}

/// Loads the model of an asset with its textures.
pub fn load(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, asset: &Asset) -> Result<LoadedModel> {
    asset.game.source().load(game_dir, keys, asset)
}
