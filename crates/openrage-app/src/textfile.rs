//! Binary game files with a text form that turns back into the file: the text tables of all
//! games ([`crate::texttable`]) and GTA IV's placements, animations, effects, path nodes and
//! navigation meshes ([`crate::gta4::TextForm`]). Exported and imported the same way.

use std::path::Path;

use anyhow::Result;

use crate::gta4::TextForm;
use crate::texttable::{self, Kind};

/// How a file is turned into text and back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextFile {
    Table(Kind),
    Gta4(TextForm),
}

impl TextFile {
    /// The kind of the file called `name`; those only GTA IV has count only if `gta4` (other
    /// games use some of the same extensions for something else).
    pub fn of(name: &str, gta4: bool) -> Option<Self> {
        let form = || TextForm::of(name).filter(|_| gta4).map(Self::Gta4);
        Kind::of(name).map(Self::Table).or_else(form)
    }

    /// What such a file is called, for messages and file dialogs.
    pub fn name(self) -> &'static str {
        match self {
            Self::Table(kind) => kind.name(),
            Self::Gta4(form) => form.name(),
        }
    }

    /// The extension of the text file.
    pub fn text_extension(self) -> &'static str {
        match self {
            Self::Table(kind) => kind.text_extension(),
            Self::Gta4(_) => "txt",
        }
    }

    /// What the text of the file called `name` is saved as (`american.oxt`, `amb@smoking.wad.txt`):
    /// GTA IV has files of one name and several kinds, so those keep their extension.
    pub fn text_file_name(self, name: &str) -> String {
        let stem = match self {
            Self::Table(_) => name.rsplit_once('.').map_or(name, |(stem, _)| stem),
            Self::Gta4(_) => name,
        };
        format!("{stem}.{}", self.text_extension())
    }

    /// The file as text. `game` is for names of models.
    pub fn to_text(self, game: Option<&Path>, data: &[u8]) -> Result<String> {
        Ok(match self {
            Self::Table(kind) => texttable::to_text(kind, data)?.0,
            Self::Gta4(form) => form.to_text(game, data)?.0,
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
            Self::Gta4(form) => form.from_text(text, original),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gta4_kinds_are_only_known_there() {
        assert_eq!(TextFile::of("a.WAD", true), Some(TextFile::Gta4(TextForm::Animations)));
        assert_eq!(TextFile::of("a.wad", false), None);
        assert_eq!(TextFile::of("a.gxt2", false), Some(TextFile::Table(Kind::Gxt2)));
        assert_eq!(TextFile::of("a.txt", true), None);
    }

    #[test]
    fn the_text_file_is_named_after_the_file() {
        let name = |n: &str| TextFile::of(n, true).unwrap().text_file_name(n);
        assert_eq!(name("american.gxt2"), "american.oxt");
        assert_eq!(name("walk.wad"), "walk.wad.txt");
        assert_eq!(name("core.wpfl"), "core.wpfl.txt");
    }

    #[test]
    fn a_text_that_changes_nothing_gives_no_file() {
        let table = TextFile::Table(Kind::NameTable);
        // Without the last zero byte: laid out differently, but the same names.
        assert_eq!(table.from_text("a\nb\n", b"a\0b").unwrap(), None);
        assert_eq!(table.from_text("a\nc\n", b"a\0b\0").unwrap().unwrap(), b"a\0c\0");
        assert!(TextFile::Gta4(TextForm::Animations).from_text("", b"no resource").is_err());
    }
}
