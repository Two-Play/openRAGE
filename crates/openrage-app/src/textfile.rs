//! Binary game files with a text form that turns back into the file: the text tables of all
//! games ([`crate::texttable`]) and the files of GTA IV, GTA V and Red Dead Redemption 2 that
//! [`crate::gta4::TextForm`] lists. Exported and imported the same way.

use std::path::Path;

use anyhow::{Context as _, Result};
use rage_core::bytes::LeRead as _;
use rage_core::game::Game;
use rage_formats::{ypt_model, ypt_script};
use rage_resource::Resource;

use crate::gta4::TextForm;
use crate::gta6::forms::Form as Form6;
use crate::texttable::{self, Kind};

/// How a file is turned into text and back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextFile {
    Table(Kind),
    Form(TextForm),
    /// A file of GTA VI.
    Gta6(Form6),
    /// The particle effects of Red Dead Redemption 2 or GTA V (`.ypt`, [`rage_formats::ypt_script`]).
    Particles,
}

impl TextFile {
    /// The kind of the file called `name`. Those of one game only ([`TextForm`]) count only if `forms`
    /// (other games use some of the same extensions for something else).
    pub fn of(name: &str, forms: bool) -> Option<Self> {
        let form = || TextForm::of(name).filter(|_| forms).map(Self::Form);
        // (Only GTA VI's extensions start with a #.)
        let gta6 = || Form6::of(name).filter(|_| name.contains(".#")).map(Self::Gta6);
        Kind::of(name).map(Self::Table).or_else(form).or_else(gta6)
    }

    /// The kind of the file called `name` in `game`: only of files that game has. Red Dead Redemption 2's files are
    /// read as they are outside an archive, GTA VI's as [`crate::gta6::install::read_file`] gives them.
    pub fn in_game(game: Game, name: &str) -> Option<Self> {
        let form = |has: fn(TextForm) -> bool| TextForm::of(name).filter(|f| has(*f)).map(Self::Form);
        let table = |has: fn(Kind) -> bool| Kind::of(name).filter(|k| has(*k)).map(Self::Table);
        match game {
            Game::Gta4 => table(|k| k == Kind::Gxt).or_else(|| form(|f| !f.is_xml())),
            Game::Gta5(_) if crate::textures::is_particles(name) => Some(Self::Particles),
            Game::Gta5(_) => table(|k| k != Kind::Gxt).or_else(|| form(TextForm::in_gta5)),
            Game::Rdr2 if texttable::is_rdr2_text_table(name) => Some(Self::Table(Kind::Yldb)),
            Game::Rdr2 if crate::textures::is_particles(name) => Some(Self::Particles),
            Game::Rdr2 => form(TextForm::is_rdr2),
            Game::Gta6 => Form6::of(name).map(Self::Gta6),
        }
    }

    /// What such a file is called, for messages and file dialogs.
    pub fn name(self) -> &'static str {
        match self {
            Self::Table(kind) => kind.name(),
            Self::Form(form) => form.name(),
            Self::Gta6(form) => form.name(),
            Self::Particles => "particle effects",
        }
    }

    /// Whether a changed text can be turned back into the file.
    pub fn can_import(self) -> bool {
        !matches!(self, Self::Gta6(form) if !form.can_import())
    }

    /// The extension of the text file.
    pub fn text_extension(self) -> &'static str {
        match self {
            Self::Table(kind) => kind.text_extension(),
            Self::Form(form) if form.is_xml() => "xml",
            Self::Form(TextForm::WebPage) => "html",
            Self::Form(_) | Self::Particles => "txt",
            Self::Gta6(form) => form.extension(),
        }
    }

    /// What the text of the file called `name` is saved as (`american.oxt`, `amb@smoking.wad.txt`):
    /// GTA IV has files of one name and several kinds, so those keep their extension.
    pub fn text_file_name(self, name: &str) -> String {
        let stem = match self {
            Self::Table(_) => name.rsplit_once('.').map_or(name, |(stem, _)| stem),
            Self::Form(_) | Self::Gta6(_) | Self::Particles => name,
        };
        format!("{stem}.{}", self.text_extension())
    }

    /// The file called `name` as text. `game` is for names of models. (A resource of GTA VI has to have its
    /// trailer, see [`crate::gta6::install::read_file`].)
    pub fn to_text(self, game: Option<&Path>, name: &str, data: &[u8]) -> Result<String> {
        Ok(match self {
            Self::Table(kind) => texttable::to_text(kind, data)?.0,
            Self::Form(form) => form.to_text(game, data)?.0,
            Self::Gta6(form) => form.to_text(name, data)?,
            Self::Particles => particles_to_text(data)?,
        })
    }

    /// The file an edited text stands for; `None` if the text changes nothing. What the text
    /// does not say is taken from `original`.
    pub fn from_text(self, text: &str, original: &[u8]) -> Result<Option<Vec<u8>>> {
        match self {
            Self::Table(kind) => {
                let data = texttable::from_text(kind, text)?;
                // The original may be laid out differently: what counts is what it says.
                Ok((!texttable::same_content(kind, original, &data)?).then_some(data))
            }
            Self::Form(form) => form.from_text(text, original),
            Self::Gta6(form) => form.from_text(text, original),
            Self::Particles => particles_from_text(text, original),
        }
    }
}

/// Whether `data` is a resource file of GTA V.
fn is_gta5(data: &[u8]) -> bool {
    data.starts_with(b"RSC7")
}

fn particles_to_text(data: &[u8]) -> Result<String> {
    Ok(if is_gta5(data) {
        ypt_script::export_values(&ypt_model::parse(&gta5_particles(data)?.0)?)
    } else {
        ypt_script::export(&ypt_model::parse(&particles(data)?)?)
    })
}

/// GTA V's particle file `data` and its page flags.
pub(crate) fn gta5_particles(data: &[u8]) -> Result<(Resource, (u32, u32))> {
    let res = Resource::from_rsc7(data)?;
    anyhow::ensure!(ypt_model::GTA5_VERSIONS.contains(&res.version), "not a particle file of GTA V");
    let flags = data.u32_at(8).zip(data.u32_at(12)).context("not a particle file of GTA V")?;
    Ok((res, flags))
}

/// The particle file `data`, as it is outside an archive.
pub(crate) fn particles(data: &[u8]) -> Result<Resource> {
    rage_rpf::rpf8::parse_resource_file(data).context("not a Red Dead Redemption 2 particle file")
}

/// The particle file with the changed and added lines of its text; `None` if there are none.
fn particles_from_text(text: &str, original: &[u8]) -> Result<Option<Vec<u8>>> {
    if is_gta5(original) {
        let (res, flags) = gta5_particles(original)?;
        let Some(new) = ypt_script::apply_values(&res, &ypt_model::parse(&res)?, text)? else { return Ok(None) };
        return Ok(Some(rage_resource::builder::repack(&new, flags.0, flags.1)?));
    }
    let res = particles(original)?;
    ypt_script::apply_text(&res, text)?.map(|new| rdr2_particle_file(original, &new)).transpose()
}

/// Red Dead Redemption 2's particle file `original` with the pages `new`.
pub(crate) fn rdr2_particle_file(original: &[u8], new: &Resource) -> Result<Vec<u8>> {
    let raw = rage_rpf::rpf8::resource_file_with_pages(original, new).context("cannot write the file")?;
    rage_rpf::rpf8::oodle_stored_resource_file(&raw).context("cannot pack the file")
}

/// The text of a file that GTA IV's image archives (`.img`) hold in whole sectors: without the zeros it is filled
/// up with, and of a cutscene (`.cut`) without the leftovers of memory behind its last section. `data` as it is
/// if it is no such text.
pub fn without_filling<'a>(name: &str, data: &'a [u8]) -> &'a [u8] {
    const SECTOR: usize = 2048;
    const LAST: &[u8] = b"[SECTION_END]";
    if data.is_empty() || !data.len().is_multiple_of(SECTOR) {
        return data;
    }
    let mut end = data.iter().rposition(|b| *b != 0).map_or(0, |last| last + 1);
    if crate::formats::extension(name) == "cut"
        && let Some(section) = data.windows(LAST.len()).rposition(|w| w == LAST)
    {
        let rest = &data[section + LAST.len()..end];
        end = section + LAST.len() + rest.iter().take_while(|b| b.is_ascii_whitespace()).count();
    }
    let text = std::str::from_utf8(&data[..end]).is_ok_and(|t| !t.is_empty() && !t.contains('\0'));
    if text { &data[..end] } else { data }
}

#[cfg(test)]
mod tests {
    use rage_formats::forms::Kind as FormKind;

    use super::*;

    #[test]
    fn what_fills_a_sector_is_no_part_of_the_text() {
        let sector = |text: &[u8]| {
            let mut data = text.to_vec();
            data.resize(2048, 0);
            data
        };
        assert_eq!(without_filling("a.ide", &sector(b"objs\r\nend\r\n")), b"objs\r\nend\r\n");
        let cut = sector(b"[SECTION_START]\r\n[SECTION_END]\r\n\xCD\xCD\xDE\x24\r\n");
        assert_eq!(without_filling("b_5.CUT", &cut), b"[SECTION_START]\r\n[SECTION_END]\r\n");
        // Not text, not whole sectors, or UTF-16, whose last byte may be zero: as it is.
        for data in [sector(b"a\0b"), sector(b"\xCD\xCD"), sector(b""), b"abc\0\0".to_vec()] {
            assert_eq!(without_filling("a.dat", &data), data);
        }
    }

    #[test]
    fn kinds_of_one_game_are_only_known_there() {
        assert_eq!(TextFile::of("a.WAD", true), Some(TextFile::Form(TextForm::Animations)));
        assert_eq!(TextFile::of("a.wad", false), None);
        assert_eq!(TextFile::of("a.gxt2", false), Some(TextFile::Table(Kind::Gxt2)));
        assert_eq!(TextFile::of("a.txt", true), None);
        assert_eq!(TextFile::of("a.#fd", false), Some(TextFile::Gta6(Form6::Filters)));
        // GTA VI has files of this extension too; without a game it is GTA V's.
        assert_eq!(TextFile::of("a.mrf", true), Some(TextFile::Form(TextForm::Resource(FormKind::MoveNetwork))));
        assert_eq!(TextFile::of("a.mrf", false), None);
        assert!(
            TextFile::of("a.#fd", false).unwrap().can_import() && !TextFile::of("a.#sm", false).unwrap().can_import()
        );
    }

    #[test]
    fn a_file_has_only_the_forms_of_its_game() {
        use rage_core::game::Gta5Edition;
        let gta5 = Game::Gta5(Gta5Edition::Enhanced);
        let games =
            |name: &str| [Game::Gta4, gta5, Game::Rdr2, Game::Gta6].map(|game| TextFile::in_game(game, name).is_some());
        assert_eq!(games("a.wad"), [true, false, false, false]);
        assert_eq!(games("a.srl"), [true, true, false, false]);
        assert_eq!(games("a.ybd"), [false, true, false, false]);
        assert_eq!(games("a.ynd"), [false, true, false, false]);
        assert_eq!(games("a.ywr"), [false, true, true, false]);
        assert_eq!(games("a.gxt"), [true, false, false, false]);
        assert_eq!(games("a.gxt2"), [false, true, false, false]);
        assert_eq!(games("a.yldb"), [false, false, true, false]);
        assert_eq!(games("a.ypmd"), [false, false, true, false]);
        assert_eq!(games("a.ypt"), [false, true, true, false]);
        assert_eq!(games("a.mrf"), [false, true, true, true]);
        assert_eq!(TextFile::in_game(Game::Gta6, "a.mrf"), Some(TextFile::Gta6(Form6::List)));
        assert_eq!(games("a.#fd"), [false, false, false, true]);
    }

    #[test]
    fn the_text_file_is_named_after_the_file() {
        let name = |n: &str| TextFile::of(n, true).unwrap().text_file_name(n);
        assert_eq!(name("american.gxt2"), "american.oxt");
        assert_eq!(name("walk.wad"), "walk.wad.txt");
        assert_eq!(name("core.wpfl"), "core.wpfl.txt");
        assert_eq!(name("nodes1.ynd"), "nodes1.ynd.xml");
        assert_eq!(name("Player.#fd"), "Player.#fd.txt");
    }

    #[test]
    fn a_text_that_changes_nothing_gives_no_file() {
        let table = TextFile::Table(Kind::NameTable);
        // Without the last zero byte: laid out differently, but the same names.
        assert_eq!(table.from_text("a\nb\n", b"a\0b").unwrap(), None);
        assert_eq!(table.from_text("a\nc\n", b"a\0b\0").unwrap().unwrap(), b"a\0c\0");
        // Labels in another order than the game's own files have them in.
        let table = TextFile::Table(Kind::Gxt2);
        let mut unsorted = table.from_text("0x01 = b\n0x02 = a\n", b"2TXG\0\0\0\0").unwrap().unwrap();
        let (first, second) = unsorted[8..24].split_at_mut(8);
        first.swap_with_slice(second);
        assert_eq!(unsorted[8], 2);
        let text = table.to_text(None, "a.gxt2", &unsorted).unwrap();
        assert!(text.contains("0x00000002 = a\n\t0x00000001 = b"), "{text}");
        assert_eq!(table.from_text(&text, &unsorted).unwrap(), None);
        let changed = table.from_text(&text.replace("= a", "= c"), &unsorted).unwrap().unwrap();
        assert!(changed[8] == 1 && changed.ends_with(b"b\0c\0"));
        assert!(TextFile::Form(TextForm::Animations).from_text("", b"no resource").is_err());
    }
}
