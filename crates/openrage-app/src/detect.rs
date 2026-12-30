//! Finds installed RAGE games in Steam libraries.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use rage_core::game::{Detection, Game, prefer};

use crate::paths::without_verbatim_prefix;

/// Steam install folder names of supported games.
/// GTA IV keeps its files in a `GTAIV` subfolder.
const GAME_FOLDERS: [&str; 3] = ["Grand Theft Auto V Enhanced", "Grand Theft Auto V", "Grand Theft Auto IV/GTAIV"];

/// Candidate Steam root directories for this platform.
fn steam_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(home) = dirs::home_dir() {
        roots.push(home.join(".local/share/Steam"));
        roots.push(home.join(".steam/steam"));
        roots.push(home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"));
    }
    if cfg!(windows) {
        roots.push(PathBuf::from(r"C:\Program Files (x86)\Steam"));
        roots.push(PathBuf::from(r"C:\Program Files\Steam"));
    }
    roots
}

/// Library paths listed in a Steam `libraryfolders.vdf`.
fn library_paths(vdf: &str) -> Vec<PathBuf> {
    vdf.lines()
        .filter_map(|line| {
            let mut parts = line.split('"').filter(|p| !p.trim().is_empty());
            if parts.next()? != "path" {
                return None;
            }
            Some(PathBuf::from(parts.next()?.replace("\\\\", "\\")))
        })
        .collect()
}

/// All GTA V and GTA IV installations found in Steam libraries, deduplicated.
pub fn find_installs() -> Vec<PathBuf> {
    let mut libraries: Vec<PathBuf> = Vec::new();
    for root in steam_roots() {
        let vdf = root.join("steamapps/libraryfolders.vdf");
        if let Ok(text) = fs::read_to_string(&vdf) {
            libraries.extend(library_paths(&text));
        }
        libraries.push(root);
    }
    let mut found: Vec<PathBuf> = Vec::new();
    for lib in libraries {
        for folder in GAME_FOLDERS {
            let dir = lib.join("steamapps/common").join(folder);
            if game_of(&dir, &["gta5", "gta4"]).is_some() {
                // Saved as the game folder: without the `\\?\` Windows adds.
                let canonical = dir.canonicalize().map(without_verbatim_prefix).unwrap_or(dir);
                if !found.contains(&canonical) {
                    found.push(canonical);
                }
            }
        }
    }
    found
}

/// The program that marks a Red Dead Redemption 2 installation.
pub const RDR2_EXE: &str = rage_core::game::RDR2_EXE;

/// The program in the GTA VI Scarlett build.
pub const GTA6_EXE: &str = rage_core::game::GTA6_EXE;

/// Whether a folder holds a game OpenRAGE can open.
pub fn is_game_dir(dir: &Path) -> bool {
    Game::detect(dir) != Detection::Unknown
}

/// The icon of the game in `dir`, from its own program: (width, height, RGBA).
pub fn game_icon(dir: &Path) -> Option<(u32, u32, Vec<u8>)> {
    let programs: &[&str] = match game_of(dir, &["rdr2", "gta4", "gta5", "gta6"]) {
        Some(game @ (Game::Rdr2 | Game::Gta4 | Game::Gta6)) => game.executables(),
        _ => &["GTA5_Enhanced.exe", "GTA5.exe", "PlayGTAV.exe"],
    };
    programs.iter().map(|p| dir.join(p)).filter(|p| p.is_file()).find_map(|p| crate::exe_icon::icon(&p))
}

/// Short name of the game installed in `dir`: "GTA V Enhanced", "GTA V",
/// "GTA IV", "RDR2", "GTA VI", or `None` when the folder holds no known game.
/// A folder with the programs of several games gives the first of RDR2, GTA V,
/// GTA IV, GTA VI.
pub fn game_name(dir: &Path) -> Option<&'static str> {
    game_of(dir, &["rdr2", "gta5", "gta4", "gta6"]).map(Game::name)
}

/// The game in `dir`; for a folder with the programs of several games the
/// first in the order of `keys` (see [`rage_core::game::prefer`]).
///
/// GTA VI counts only as the sole game of the folder: a stray GTA VI program
/// next to another game's is not the game that is open (as `is_gta6_dir`
/// always said), whatever `keys` ask for.
pub fn game_of(dir: &Path, keys: &[&str]) -> Option<Game> {
    let found = Game::detect(dir);
    let mut held = found.candidates().to_vec();
    if held.len() > 1 {
        held.retain(|g| *g != Game::Gta6);
    }
    prefer(&held, keys)
}

/// Adds the archives (files with one of `extensions`) below `dir` to `out`,
/// sorted, skipping OpenRAGE's own folder (journal and kept originals are not
/// part of the game).
pub fn collect_archives(dir: &Path, extensions: &[&str], out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut items: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    items.sort();
    for p in items {
        if p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(rage_mods::overlay::OPENRAGE_FOLDER)) {
            continue;
        }
        if p.is_dir() {
            collect_archives(&p, extensions, out);
        } else if p.extension().is_some_and(|e| extensions.iter().any(|x| e.eq_ignore_ascii_case(x))) {
            out.push(p);
        }
    }
}

/// The path in the game of a file listed by its path in the game folder: without the mods folder of GTA V.
pub fn path_in_game(rel: &str) -> &str {
    let mods = rage_mods::overlay::MODS_FOLDER.len();
    match rel.get(..mods) {
        Some(first) if first.eq_ignore_ascii_case(rage_mods::overlay::MODS_FOLDER) => {
            rel[mods..].strip_prefix('/').unwrap_or(rel)
        }
        _ => rel,
    }
}

/// The path in the game of a file in the mods folder's copy of an archive the game has too, which is read in the place
/// of the game's. `None` for the game's own files and what only the mods folder has. `rel` is a path in the game folder.
pub fn path_of_copy(game_dir: &Path, rel: &str) -> Option<String> {
    let inner = path_in_game(rel);
    if inner.len() == rel.len() {
        return None;
    }
    let end = inner.to_ascii_lowercase().find(".rpf")? + 4;
    let own = rage_rpf::vfs::find_case_insensitive(game_dir, &inner[..end]).filter(|p| p.is_file())?;
    let own = own.strip_prefix(game_dir).ok()?.to_string_lossy().replace('\\', "/");
    Some(own + &inner[end..])
}

/// Which of several GTA V files of one name the game takes: the one of the highest rank. 0: the base game, 1: updates
/// and DLC packs, 2: updates and packs that only the mods folder has. `rel` is a path in the game folder; that of a
/// copy (see [`path_of_copy`]) has to be the one in the game.
pub fn reading_rank(game_dir: &Path, rel: &str) -> u8 {
    let inner = path_in_game(rel);
    if !inner.starts_with("update") {
        return 0;
    }
    if inner.len() == rel.len() {
        return 1;
    }
    let end = rel.to_ascii_lowercase().find(".rpf").map_or(rel.len(), |at| at + 4);
    if rage_rpf::vfs::find_case_insensitive(game_dir, &rel[..end]).is_some() { 2 } else { 0 }
}

/// The archives of a GTA V game by their path in the game folder, each with the file it is read from: the mods folder's
/// copy if there is one, as [`rage_mods::resolve`] opens them.
pub fn rpfs_as_read(game_dir: &Path) -> Vec<(String, PathBuf)> {
    let mut files = Vec::new();
    collect_rpfs(game_dir, &mut files);
    let rel = |p: &PathBuf| p.strip_prefix(game_dir).unwrap_or(p).to_string_lossy().replace('\\', "/");
    let mut copies = HashMap::new();
    let mut found = Vec::new();
    for path in files {
        let rel = rel(&path);
        match path_of_copy(game_dir, &rel) {
            Some(own) => drop(copies.insert(own, path)),
            None => found.push((rel, path)),
        }
    }
    for (rel, path) in &mut found {
        if let Some(copy) = copies.remove(rel) {
            *path = copy;
        }
    }
    found
}

/// [`rpfs_as_read`] in the order of [`reading_rank`], then by path.
pub fn rpfs_in_reading_order(game_dir: &Path) -> Vec<(String, PathBuf)> {
    let mut found = rpfs_as_read(game_dir);
    found.sort_by_cached_key(|(rel, _)| (reading_rank(game_dir, rel), PathBuf::from(rel)));
    found
}

/// The archives in the mods folder with their sizes and times: what was read from them is out of date once this differs.
pub fn mods_state(game_dir: &Path) -> Vec<(PathBuf, u64, Option<SystemTime>)> {
    let mut files = Vec::new();
    if let Some(mods) = rage_mods::mods_dir(game_dir) {
        collect_rpfs(&mods, &mut files);
    }
    let state = |path: PathBuf| {
        let meta = fs::metadata(&path).ok();
        (path, meta.as_ref().map_or(0, |m| m.len()), meta.and_then(|m| m.modified().ok()))
    };
    files.into_iter().map(state).collect()
}

/// [`collect_archives`] for `.rpf` files.
pub fn collect_rpfs(dir: &Path, out: &mut Vec<PathBuf>) {
    collect_archives(dir, &["rpf"], out);
}

#[cfg(test)]
mod tests {
    fn is_gta6(dir: &Path) -> bool {
        game_of(dir, &["gta6"]) == Some(Game::Gta6)
    }

    use super::*;

    #[test]
    fn detects_gta6_from_scarlett_executable_or_rpf9_archives() {
        let dir = std::env::temp_dir().join(format!("openrage-detect-gta6-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        assert!(!is_game_dir(&dir));

        // The executable identifies the game even before archives are copied.
        fs::write(dir.join(GTA6_EXE), b"MZ").unwrap();
        assert!(is_gta6(&dir));
        assert!(is_game_dir(&dir));
        assert_eq!(game_name(&dir), Some("GTA VI"));
        fs::remove_file(dir.join(GTA6_EXE)).unwrap();

        // Archive-only copies remain supported. A non-RPF9 common.rpf must
        // not hide another archive with the RPF9 signature.
        fs::write(dir.join("common.rpf"), b"unrelated data").unwrap();
        assert!(!is_gta6(&dir));
        fs::write(dir.join("data.RPF"), b"9FPR").unwrap();
        assert!(is_gta6(&dir));
        assert_eq!(game_name(&dir), Some("GTA VI"));

        // An RPF9 file copied into another game's folder does not switch it.
        fs::write(dir.join("GTA5.exe"), b"MZ").unwrap();
        assert!(!is_gta6(&dir));
        assert_eq!(game_name(&dir), Some("GTA V"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn parses_library_folders() {
        let vdf = r#"
"libraryfolders"
{
	"0"
	{
		"path"		"/home/user/.local/share/Steam"
		"label"		""
	}
	"1"
	{
		"path"		"D:\\SteamLibrary"
	}
}"#;
        assert_eq!(
            library_paths(vdf),
            [PathBuf::from("/home/user/.local/share/Steam"), PathBuf::from("D:\\SteamLibrary")]
        );
    }

    #[test]
    fn library_lines_without_a_path_are_skipped() {
        let vdf = "\"path\"\n\"label\"\t\"path\"\n\t\"path\"\t\"/a b/c\"\n\"contentid\"\t\"1\"\n  \"path\"  \"E:\\\\Games\\\\Steam\"\n";
        assert_eq!(library_paths(vdf), [PathBuf::from("/a b/c"), PathBuf::from("E:\\Games\\Steam")]);
        assert!(library_paths("").is_empty());
        assert!(library_paths("\"libraryfolders\"\n{\n}").is_empty());
    }
}
