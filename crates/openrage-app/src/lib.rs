//! Application logic shared by the OpenRAGE CLI and GUI:
//! settings, key setup and game detection.
#![forbid(unsafe_code)]

pub mod anim;
pub mod assets;
pub mod audio;
pub mod audiodata;
pub mod batch;
pub mod config;
pub mod cutscene;
pub mod detect;
pub mod exe_icon;
pub mod expr;
pub mod extract;
pub mod favourites;
pub mod formats;
pub mod forms;
pub mod gta4;
pub mod gta6;
pub mod licenses;
pub mod materials;
pub mod media;
pub mod metadata;
pub mod model_anims;
pub mod models;
pub mod mods;
pub mod natives;
pub mod net;
pub mod obj;
pub mod openformats;
pub mod palette;
pub mod particles;
pub mod paths;
pub mod pictures;
pub mod plugins;
pub mod progress;
pub mod rdr2;
pub mod reimport;
pub mod render;
pub mod setup;
pub mod suggest;
pub mod textfile;
pub mod texttable;
pub mod textures;
pub mod trash;
pub mod update;
pub mod vehicle_mods;
pub mod world;
pub mod xml_check;
pub mod xmltree;

// The modules were all at the top before they were grouped by game and by
// task; these keep `openrage_app::install`, `openrage_app::gta6_models` and
// the like working.
pub use gta4::{cutscene as gta4_cutscene, effects as gta4_effects};
pub use gta6::{models as gta6_models, rpf9, textures as gta6_textures, world as gta6_world};
pub use mods::{
    asi, defragment, disk, dlc_pack, install, journal, mod_loader, new_archive, new_map, oiv, repack, transfer,
};
pub use rdr2::{install as rdr2_install, metaped, tint};

use std::sync::Arc;

use rage_crypto::GtaVKeys;

/// Loads the cached key set, if setup has been completed.
pub fn load_keys() -> Result<Option<Arc<GtaVKeys>>, rage_crypto::KeyCacheError> {
    let Some(path) = paths::gtav_keys() else { return Ok(None) };
    if !path.exists() {
        return Ok(None);
    }
    let mut keys = GtaVKeys::load(&path)?;
    // Key caches from before audio support lack the AWC key: take it from the
    // remembered key blob once.
    if keys.awc_key.is_none()
        && let Some(magic) = config::Config::load().magic_path
        && let Ok(blob) = std::fs::read(&magic)
        && let Ok(contents) = rage_crypto::decode_codewalker_magic(&blob, &keys.aes_key)
    {
        keys.awc_key = Some(contents.awc_key);
        let _ = keys.save(&path);
    }
    Ok(Some(Arc::new(keys)))
}

/// Location of the search index for a game installation
/// (`<cache dir>/openrage/index-<hash of the game path>.sqlite`).
pub fn index_path(game_dir: &std::path::Path) -> Option<std::path::PathBuf> {
    paths::game_cache(game_dir, "index", "sqlite")
}

/// GTA V text language matching the user's locale (`LC_ALL`, `LC_MESSAGES`, `LANG`), if any.
pub fn game_language_from_locale() -> Option<&'static str> {
    let locale =
        ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty()))?;
    let locale = locale.to_ascii_lowercase();
    let (lang, region) = locale.split(['.', '@']).next()?.split_once('_').unwrap_or((&locale, ""));
    game_language(lang, region)
}

/// GTA V text languages by locale language and region (no regions: any region).
/// The first that fits counts, so regional variants come before their language.
const GAME_LANGUAGES: &[(&str, &[&str], &str)] = &[
    ("en", &[], "american"),
    ("de", &[], "german"),
    ("fr", &[], "french"),
    ("it", &[], "italian"),
    ("es", &["mx"], "mexican"),
    ("es", &[], "spanish"),
    ("pt", &[], "portuguese"),
    ("pl", &[], "polish"),
    ("ru", &[], "russian"),
    ("ja", &[], "japanese"),
    ("ko", &[], "korean"),
    ("zh", &["tw", "hk"], "chinese"),
    ("zh", &[], "chinesesimp"),
];

/// The GTA V text language of a locale's language (`de`) and region (`at`, lower case).
fn game_language(lang: &str, region: &str) -> Option<&'static str> {
    GAME_LANGUAGES
        .iter()
        .find(|(l, regions, _)| *l == lang && (regions.is_empty() || regions.contains(&region)))
        .map(|(_, _, name)| *name)
}

#[cfg(test)]
mod tests {
    use super::game_language;

    #[test]
    fn locales_pick_the_game_language_regional_variants_first() {
        assert_eq!(game_language("de", "at"), Some("german"));
        assert_eq!(game_language("en", ""), Some("american"));
        assert_eq!(game_language("es", "mx"), Some("mexican"));
        assert_eq!(game_language("es", "es"), Some("spanish"));
        assert_eq!(game_language("zh", "hk"), Some("chinese"));
        assert_eq!(game_language("zh", "tw"), Some("chinese"));
        assert_eq!(game_language("zh", "cn"), Some("chinesesimp"));
        assert_eq!(game_language("nl", "nl"), None);
    }
}
