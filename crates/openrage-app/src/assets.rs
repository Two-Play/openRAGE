//! The asset explorer's catalogues: the vehicles, weapons, peds and props a
//! game defines, read from its own metadata files, and the preview pictures
//! made from their models ahead of time.

pub mod dress;
pub mod paint;
pub mod thumbs;
pub mod vehicles;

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

/// The kinds of asset the explorer lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Category {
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
        [Self::Vehicles, Self::Weapons, Self::Peds, Self::Props].into_iter().find(|c| c.key() == key)
    }
}

/// `VC_OFF_ROAD` → `off road`, `VEHICLE_TYPE_CAR` → `car`: an enum value
/// without its prefix, in lower case.
pub fn enum_label(value: &str, prefix: &str) -> String {
    value.strip_prefix(prefix).unwrap_or(value).to_ascii_lowercase().replace('_', " ")
}
