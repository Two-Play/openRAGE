//! The asset explorer's catalogues: the vehicles, weapons, peds and props a
//! game defines, read from its own metadata files, and the preview pictures
//! made from their models ahead of time.

use std::path::Path;
use std::sync::Arc;

use rage_crypto::GtaVKeys;

pub mod dress;
pub mod modded;
pub mod paint;
pub mod peds;
pub mod props;
mod scan;
pub mod thumbs;
pub mod tint;
pub mod vehicles;
pub mod weapons;

#[cfg(test)]
mod tests;

/// The DLC pack a file of the game belongs to: the folder name after `dlcpacks/`
/// (`mpchristmas2017`), or `None` for the base game and its updates.
pub fn dlc_pack(path: &str) -> Option<&str> {
    let lower = path.to_ascii_lowercase();
    let start = lower.find("dlcpacks/")? + "dlcpacks/".len();
    let len = path[start..].find('/').unwrap_or(path.len() - start);
    Some(&path[start..start + len]).filter(|name| !name.is_empty())
}

/// The games the asset explorer has catalogues for, as the page names them.
/// [`supports`] tells them apart; keep both in step.
pub const SUPPORTED_GAMES: [&str; 1] = ["GTA V"];

/// Whether the asset explorer has catalogues for the game in `game_dir`:
/// GTA V (Legacy and Enhanced) so far, not RDR2, GTA IV or GTA VI.
pub fn supports(game_dir: &Path) -> bool {
    crate::detect::is_gta5_dir(game_dir) && !crate::detect::is_rdr2_dir(game_dir) && !crate::gta4::is_gta4_dir(game_dir)
}

/// The kinds of asset the explorer lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Category {
    #[default]
    Vehicles,
    Weapons,
    Peds,
    Props,
}

impl Category {
    /// Folder and command-line name (`vehicles`).
    pub fn key(self) -> &'static str {
        match self {
            Self::Vehicles => "vehicles",
            Self::Weapons => "weapons",
            Self::Peds => "peds",
            Self::Props => "props",
        }
    }

    /// The category named `key`, as [`Self::key`] spells it.
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.key() == key)
    }

    /// Every category, in the order of the navigation bar.
    pub const ALL: [Self; 4] = [Self::Vehicles, Self::Weapons, Self::Peds, Self::Props];

    /// Its place in [`Self::ALL`].
    pub fn index(self) -> usize {
        self as usize
    }
}

/// A headline number of the detail column: key (labelled in the UI), value, unit.
pub type Stat = (&'static str, String, &'static str);

/// One entry of a catalogue as the asset explorer shows it, whatever its kind.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Asset {
    pub category: Category,
    /// The game's name of it (`adder`, `WEAPON_PISTOL`, `a_m_y_hipster_01`).
    pub name: String,
    /// Display name (from the game's text where there is one).
    pub title: String,
    /// What the filter chips sort by (`super`, `pistol`, `ambient`, `roadside`).
    pub class: String,
    /// A second short tag (`car`, `bullet`, `civmale`).
    pub info: String,
    /// Virtual path of its model, if found: the newest.
    pub model_path: Option<String>,
    /// Models of the same name read before it, the latest first.
    pub older_models: Vec<String>,
    /// Virtual path of the file that defines it.
    pub meta_path: String,
    /// Detail rows after the hashes (`handling`, `model`, `meta` …), keys
    /// labelled in the UI.
    pub ids: Vec<(String, String)>,
    /// Headline numbers.
    pub stats: Vec<Stat>,
    /// The simple fields of its definition, in file order.
    pub fields: Vec<(String, String)>,
    /// A second table (vehicles: handling; weapons: components).
    pub extra: Vec<(String, String)>,
    /// Vehicles: the paint of the preview picture.
    pub paint: Option<paint::Paint>,
}

impl Asset {
    /// The game's hash of its name (`joaat`, lower case).
    pub fn hash(&self) -> u32 {
        rage_core::hash::joaat(&self.name.to_ascii_lowercase())
    }

    /// The DLC pack it comes from (see [`dlc_pack`]): that of the file that
    /// defines it, else that of its model (props without an archetype).
    pub fn dlc(&self) -> Option<&str> {
        let path =
            if self.meta_path.is_empty() { self.model_path.as_deref().unwrap_or_default() } else { &self.meta_path };
        dlc_pack(path)
    }

    /// Its model files, the newest first.
    pub fn models(&self) -> impl Iterator<Item = &String> {
        self.model_path.iter().chain(&self.older_models)
    }
}

/// The detail rows for the model and the defining file (when known).
pub(crate) fn file_rows(model: Option<&String>, meta: &str) -> Vec<(String, String)> {
    let mut rows: Vec<(String, String)> = model.map(|p| ("model".to_owned(), p.clone())).into_iter().collect();
    if !meta.is_empty() {
        rows.push(("meta".to_owned(), meta.to_owned()));
    }
    rows
}

/// The `category` assets of the GTA V game in `game_dir`, sorted by name.
pub fn catalogue(category: Category, game_dir: &Path, keys: Option<Arc<GtaVKeys>>) -> Vec<Asset> {
    match category {
        Category::Vehicles => vehicles::catalogue(game_dir, keys).into_iter().map(vehicles::asset).collect(),
        Category::Weapons => weapons::catalogue(game_dir, keys),
        Category::Peds => peds::catalogue(game_dir, keys),
        Category::Props => props::catalogue(game_dir, keys),
    }
}

/// `VC_OFF_ROAD` → `off road`, `VEHICLE_TYPE_CAR` → `car`: an enum value
/// without its prefix, in lower case.
pub fn enum_label(value: &str, prefix: &str) -> String {
    value.strip_prefix(prefix).unwrap_or(value).to_ascii_lowercase().replace('_', " ")
}
