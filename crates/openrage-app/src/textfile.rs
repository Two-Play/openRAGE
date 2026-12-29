//! Binary game files with a text form that turns back into the file: the text tables of all
//! games ([`crate::texttable`]) and the files of GTA IV and GTA V that [`crate::gta4::TextForm`] lists.
//! Exported and imported the same way.

use std::path::Path;

use anyhow::Result;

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

    /// What such a file is called, for messages and file dialogs.
    pub fn name(self) -> &'static str {
        match self {
            Self::Table(kind) => kind.name(),
            Self::Form(form) => form.name(),
            Self::Gta6(form) => form.name(),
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
            Self::Form(form) if form.is_gta5() => "xml",
            Self::Form(TextForm::WebPage) => "html",
            Self::Form(_) => "txt",
            Self::Gta6(form) => form.extension(),
        }
    }

    /// What the text of the file called `name` is saved as (`american.oxt`, `amb@smoking.wad.txt`):
    /// GTA IV has files of one name and several kinds, so those keep their extension.
    pub fn text_file_name(self, name: &str) -> String {
        let stem = match self {
            Self::Table(_) => name.rsplit_once('.').map_or(name, |(stem, _)| stem),
            Self::Form(_) | Self::Gta6(_) => name,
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
        })
    }

    /// The file an edited text stands for; `None` if the text changes nothing. What the text
    /// does not say is taken from `original`.
    pub fn from_text(self, text: &str, original: &[u8]) -> Result<Option<Vec<u8>>> {
        match self {
            Self::Table(kind) => {
                let data = texttable::from_text(kind, text)?;
                // The original may be laid out differently: what counts is what it says.
                let same = texttable::to_text(kind, original)?.0 == texttable::to_text(kind, &data)?.0;
                Ok((!same).then_some(data))
            }
            Self::Form(form) => form.from_text(text, original),
            Self::Gta6(form) => form.from_text(text, original),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_of_one_game_are_only_known_there() {
        assert_eq!(TextFile::of("a.WAD", true), Some(TextFile::Form(TextForm::Animations)));
        assert_eq!(TextFile::of("a.wad", false), None);
        assert_eq!(TextFile::of("a.gxt2", false), Some(TextFile::Table(Kind::Gxt2)));
        assert_eq!(TextFile::of("a.txt", true), None);
        assert_eq!(TextFile::of("a.#fd", false), Some(TextFile::Gta6(Form6::Filters)));
        // The other games have files of this extension too.
        assert_eq!(TextFile::of("a.mrf", true), None);
        assert!(
            TextFile::of("a.#fd", false).unwrap().can_import() && !TextFile::of("a.#sm", false).unwrap().can_import()
        );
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
        assert!(TextFile::Form(TextForm::Animations).from_text("", b"no resource").is_err());
    }
}
