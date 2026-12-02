//! GTA VI: a list of paths the user gives for naming archive entries, and how
//! many entries have a name.
//!
//! OpenRAGE names the entries of GTA VI archives with paths it finds in the
//! game's executable and files. A list can add more candidates: a text file
//! with one path per line (`mount:/path`, a path or a plain name; empty lines
//! and lines starting with `#` are skipped). A path only names an entry when
//! it has the hashes stored for that entry, so a wrong or foreign line does
//! no harm. OpenRAGE ships no such list.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use rage_rpf::Rpf9;
use rage_rpf::rpf9;

use crate::config::Config;

/// Environment variable with the path of a name list; it takes the place of
/// the setting (empty: no list).
pub const LIST_ENV: &str = "OPENRAGE_GTA6_NAMES";

/// A list offered for download: made by the contributor of the RPF9 reader
/// that preceded OpenRAGE's own (pull request #145) and kept in their
/// repository, at a fixed commit and checked by its SHA-256.
pub const DOWNLOAD_URL: &str = "https://raw.githubusercontent.com/bosseurdinternet/openrage/\
     7d4641fd86ddda6a166fd27e377d34c293a253eb/dictionaries/rpf9-names.txt";
/// Where that list is shown on GitHub.
pub const DOWNLOAD_PAGE: &str = "https://github.com/bosseurdinternet/openrage/blob/\
     7d4641fd86ddda6a166fd27e377d34c293a253eb/dictionaries/rpf9-names.txt";
const DOWNLOAD_SHA256: &str = "aed24c0468c0a76fa93bd8955540d8b73ca27934fa1401a4c8606cade06081ce";

/// What the download is, for the user to read before it starts.
pub const DOWNLOAD_NOTICE: &str = "This downloads a list of GTA VI file paths (about 1.7 MB) from a contributor's \
     GitHub repository (bosseurdinternet/openrage). It is not part of OpenRAGE. Only paths that match the hashes \
     in your game's archives are used.";

/// Downloads the list offered above, saves it in OpenRAGE's settings folder
/// and returns where. It still has to be chosen as the list to use.
/// `progress` gets the bytes received and the size, when known.
pub fn download_list(progress: crate::setup::DownloadProgress) -> Result<PathBuf> {
    let path = crate::paths::downloaded_gta6_names().context("no per-user config directory available")?;
    let data = crate::setup::download_checked(DOWNLOAD_URL, DOWNLOAD_SHA256, LIST_MAX, "GTA VI name list", progress)?;
    crate::setup::save_download(&path, &data)?;
    Ok(path)
}

/// Largest list that is read.
const LIST_MAX: u64 = 256 << 20;

/// The list to use: the environment variable, else the setting.
pub fn list_path(cfg: &Config) -> Option<PathBuf> {
    choose_list(std::env::var_os(LIST_ENV), cfg)
}

fn choose_list(env: Option<std::ffi::OsString>, cfg: &Config) -> Option<PathBuf> {
    match env {
        Some(path) => (!path.is_empty()).then(|| PathBuf::from(path)),
        None => cfg.gta6_names.clone(),
    }
}

/// The paths of a list file.
pub fn read_list(path: &Path) -> Result<Vec<String>> {
    let size = std::fs::metadata(path).with_context(|| format!("cannot read {}", path.display()))?.len();
    if size > LIST_MAX {
        bail!("{} is larger than {} MiB", path.display(), LIST_MAX >> 20);
    }
    let bytes = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    Ok(parse_list(&String::from_utf8_lossy(&bytes)))
}

fn parse_list(text: &str) -> Vec<String> {
    text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(str::to_owned).collect()
}

/// Uses the list at `path` for archives opened from now on, or none. Returns
/// how many names it adds (with and without extension, each part after a slash).
pub fn use_list(path: Option<&Path>) -> Result<usize> {
    let paths = match path {
        Some(path) => read_list(path)?,
        None => Vec::new(),
    };
    Ok(rpf9::set_name_list(paths))
}

/// Uses the list of the settings or the environment; a list that cannot be
/// read is reported and left out.
pub fn use_configured_list(cfg: &Config) {
    if let Some(path) = list_path(cfg)
        && let Err(e) = use_list(Some(&path))
    {
        eprintln!("warning: GTA VI name list: {e:#}");
    }
}

/// How many entries of an archive and the archives in it have a name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Named {
    /// The archive, relative to the game folder.
    pub archive: String,
    pub named: usize,
    pub total: usize,
    /// Archives in it whose table could not be read (they are not counted).
    pub unread: usize,
}

impl Named {
    fn add(&mut self, rpf: &Rpf9) {
        match rpf.name_counts() {
            Some((named, total)) => {
                self.named += named;
                self.total += total;
            }
            None => self.unread += 1,
        }
    }
}

/// Counts the named entries of the game's archives, one line per archive
/// file (with the archives inside it). `only`: archives whose path relative
/// to the game folder starts with it.
pub fn count_named(game_dir: &Path, only: Option<&str>) -> Vec<Named> {
    let mut archives = Vec::new();
    crate::detect::collect_archives(game_dir, &["rpf"], &mut archives);
    let relative = |p: &Path| p.strip_prefix(game_dir).unwrap_or(p).to_string_lossy().replace('\\', "/");
    archives.retain(|p| only.is_none_or(|o| relative(p).starts_with(o)) && Rpf9::file_is_rpf9(p));
    archives
        .iter()
        .filter_map(|path| {
            let rpf = Rpf9::open(path).ok()?;
            let mut named = Named { archive: relative(path), ..Named::default() };
            count_tree(&rpf, &mut named, 0);
            Some(named)
        })
        .collect()
}

/// Archives nest at most this deep.
const MAX_DEPTH: usize = 8;

fn count_tree(rpf: &Rpf9, named: &mut Named, depth: usize) {
    named.add(rpf);
    if depth >= MAX_DEPTH || !rpf.is_native() {
        return;
    }
    let Ok(entries) = rpf.entries() else { return };
    for entry in entries.iter().filter(|e| rpf.is_archive(e)) {
        match rpf.open_child(entry) {
            Ok(child) => count_tree(&child, named, depth + 1),
            Err(_) => named.unread += 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_skips_empty_lines_and_comments() {
        let text = "# from somewhere\n\nplatform:/data/a.xml\r\n  b.ymt  \n#c\n";
        assert_eq!(parse_list(text), ["platform:/data/a.xml", "b.ymt"]);
    }

    #[test]
    fn the_environment_takes_the_place_of_the_setting() {
        let cfg = Config { gta6_names: Some(PathBuf::from("/set/list.txt")), ..Config::default() };
        assert_eq!(choose_list(None, &cfg), Some(PathBuf::from("/set/list.txt")));
        assert_eq!(choose_list(Some("/env/list.txt".into()), &cfg), Some(PathBuf::from("/env/list.txt")));
        assert_eq!(choose_list(Some("".into()), &cfg), None);
    }

    #[test]
    fn a_missing_list_is_an_error_and_no_list_is_none() {
        assert!(read_list(Path::new("/no/such/openrage-list.txt")).is_err());
        assert_eq!(use_list(None).unwrap(), 0);
    }

    #[test]
    fn a_folder_without_archives_has_nothing_to_count() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/gta6");
        assert!(count_named(&dir, None).is_empty());
    }
}
