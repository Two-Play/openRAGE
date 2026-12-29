//! Whether a game can read a file that comes from somewhere else, by what the file starts (or ends) with.

use rage_core::game::{Game, Gta5Edition};
use rage_rpf::rpf9::loose;
use rage_rpf::{Rpf7, RpfError};

/// The game a resource or an archive belongs to, as far as its first bytes tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    Gta4,
    Gta5,
    Rdr2,
    Gta6,
}

impl Family {
    fn of(game: Game) -> Self {
        match game {
            Game::Gta4 => Self::Gta4,
            Game::Gta5(_) => Self::Gta5,
            Game::Rdr2 => Self::Rdr2,
            Game::Gta6 => Self::Gta6,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Gta4 => "GTA IV",
            Self::Gta5 => "GTA V",
            Self::Rdr2 => "Red Dead Redemption 2",
            Self::Gta6 => "GTA VI",
        }
    }
}

/// The resource versions of GTA V files that differ between its editions: extension, Legacy, Enhanced.
const EDITIONS: [(&str, u32, &[u32]); 5] = [
    (".ydr", 165, &[159, 154]),
    (".ydd", 165, &[159, 154]),
    (".yft", 162, &[171]),
    (".ytd", 13, &[5]),
    (".ypt", 68, &[71]),
];

/// Why `game` does not take the file `name` with this content, if it does not. Files that are no resource and
/// no archive are taken by every game.
pub(super) fn refusal(game: Game, name: &str, data: &[u8]) -> Option<String> {
    let family = Family::of(game);
    if let Some(from) = family_of(name, data).filter(|f| *f != family) {
        return Some(format!("{name} is a file of {}, which {} cannot read", from.name(), family.name()));
    }
    if !data.starts_with(b"RSC7") {
        return None;
    }
    edition_refusal(game, name, u32::from_le_bytes(data.get(4..8)?.try_into().ok()?))
}

/// Why `game` does not take the archive `rpf`: what is in it belongs to the other edition of GTA V. The version
/// of a script does not tell its edition; `scripts` says that they come from the other one.
pub(super) fn archive_refusal(game: Game, rpf: &Rpf7, scripts: bool) -> Result<Option<String>, RpfError> {
    for (id, entry) in rpf.entries().iter().enumerate() {
        let reason = if entry.is_archive() {
            archive_refusal(game, &rpf.open_child(id)?, scripts)?
        } else if scripts && entry.name.to_ascii_lowercase().ends_with(".ysc") {
            Some(format!("{}: scripts of one edition of GTA V do not run in the other", entry.name))
        } else {
            entry.resource_version().and_then(|v| edition_refusal(game, &entry.name, v))
        };
        if reason.is_some() {
            return Ok(reason);
        }
    }
    Ok(None)
}

fn edition_refusal(game: Game, name: &str, version: u32) -> Option<String> {
    let edition = edition_of(name, version)?;
    let wrong = matches!(game, Game::Gta5(own) if own != edition);
    let shown = |e| if e == Gta5Edition::Legacy { "Legacy" } else { "Enhanced" };
    let own = if edition == Gta5Edition::Legacy { Gta5Edition::Enhanced } else { Gta5Edition::Legacy };
    wrong.then(|| {
        format!("{name} is a file of GTA V {}, which GTA V {} cannot read as it is", shown(edition), shown(own))
    })
}

fn family_of(name: &str, data: &[u8]) -> Option<Family> {
    if loose::split(data).is_some() {
        return Some(Family::Gta6);
    }
    let magic: [u8; 4] = data.get(..4)?.try_into().ok()?;
    let is_archive = crate::install::is_archive_name(name);
    // Most image archives of GTA IV are encrypted from the first byte on; no other game here has any.
    if is_archive && name.to_ascii_lowercase().ends_with(".img") {
        return Some(Family::Gta4);
    }
    match &magic {
        b"RSC\x05" => Some(Family::Gta4),
        b"RSC7" => Some(Family::Gta5),
        b"RSC8" => Some(Family::Rdr2),
        b"RPF2" | b"RPF3" if is_archive => Some(Family::Gta4),
        b"7FPR" if is_archive => Some(Family::Gta5),
        b"8FPR" if is_archive => Some(Family::Rdr2),
        b"9FPR" if is_archive => Some(Family::Gta6),
        _ => None,
    }
}

/// The edition of GTA V a resource was made for, where that is known.
fn edition_of(name: &str, version: u32) -> Option<Gta5Edition> {
    let lower = name.to_ascii_lowercase();
    let (_, legacy, enhanced) = EDITIONS.iter().find(|(ext, ..)| lower.ends_with(ext))?;
    if version == *legacy {
        return Some(Gta5Edition::Legacy);
    }
    enhanced.contains(&version).then_some(Gta5Edition::Enhanced)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEGACY: Game = Game::Gta5(Gta5Edition::Legacy);
    const ENHANCED: Game = Game::Gta5(Gta5Edition::Enhanced);

    fn rsc7(version: u32) -> Vec<u8> {
        [&b"RSC7"[..], &version.to_le_bytes(), &[0; 8]].concat()
    }

    #[test]
    fn plain_files_go_everywhere_and_resources_only_into_their_game() {
        for game in [Game::Gta4, LEGACY, ENHANCED, Game::Rdr2, Game::Gta6] {
            assert_eq!(refusal(game, "a.txt", b"text"), None);
            assert_eq!(refusal(game, "a.txt", b""), None);
        }
        let of_rdr2 = refusal(LEGACY, "a.ytd", b"RSC8............").unwrap();
        assert_eq!(of_rdr2, "a.ytd is a file of Red Dead Redemption 2, which GTA V cannot read");
        assert!(refusal(Game::Rdr2, "a.ytd", &rsc7(13)).unwrap().contains("a file of GTA V"));
        assert!(refusal(Game::Gta4, "a.ytd", &rsc7(13)).is_some());
        assert!(refusal(LEGACY, "a.wtd", b"RSC\x05....").unwrap().contains("a file of GTA IV"));
        assert_eq!(refusal(Game::Gta4, "a.wtd", b"RSC\x05...."), None);
        assert_eq!(refusal(Game::Rdr2, "a.ytd", b"RSC8............"), None);
    }

    #[test]
    fn archives_go_only_into_games_of_their_format() {
        assert_eq!(refusal(LEGACY, "a.rpf", b"7FPR"), None);
        assert!(refusal(Game::Rdr2, "a.rpf", b"7FPR").is_some());
        assert!(refusal(LEGACY, "a.rpf", b"8FPR").is_some());
        assert!(refusal(LEGACY, "a.img", &0xA94E_2A52u32.to_le_bytes()).is_some());
        assert!(refusal(LEGACY, "encrypted.img", &[0x7A; 16]).is_some());
        assert_eq!(refusal(Game::Gta4, "encrypted.img", &[0x7A; 16]), None);
        assert_eq!(refusal(Game::Rdr2, "a.dat", b"7FPR"), None, "only by the name of an archive");
    }

    #[test]
    fn the_editions_of_gta5_do_not_share_models_and_textures() {
        assert_eq!(refusal(LEGACY, "a.ytd", &rsc7(13)), None);
        assert_eq!(refusal(ENHANCED, "a.ytd", &rsc7(5)), None);
        assert_eq!(
            refusal(ENHANCED, "a.ytd", &rsc7(13)).unwrap(),
            "a.ytd is a file of GTA V Legacy, which GTA V Enhanced cannot read as it is"
        );
        assert!(refusal(LEGACY, "a.yft", &rsc7(171)).is_some());
        assert!(refusal(ENHANCED, "a.ypt", &rsc7(68)).is_some() && refusal(LEGACY, "a.ypt", &rsc7(71)).is_some());
        assert_eq!(refusal(ENHANCED, "a.ybn", &rsc7(43)), None, "the same in both");
        assert_eq!(refusal(ENHANCED, "a.ytd", &rsc7(99)), None, "not known");
    }
}
