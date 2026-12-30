//! What every file type of every game is, and what can be done with it: the one place the window, the command
//! line and `docs/formats.md` take names, previews, exports and imports from.
//!
//! The answers go by the file's name. Whether this very file can be written is only known when it is read; what is
//! known to be left out is in [`Row::limit`]. The tests hold the table against the converters.
//!
//! Every file, whatever its type, can also be extracted and replaced as a whole. That is not repeated in the rows.

use rage_core::game::{Game, Gta5Edition};

mod missing;
mod page;
mod table;

pub use missing::{Missing, REASONS};
pub use page::{markdown, names};
pub use table::TABLE;

/// The games with their short names, in the order they are shown in. GTA V's two editions are games of their own
/// here: they do not have the same file types.
pub const GAMES: [(&str, Game); 5] = [
    ("gta4", Game::Gta4),
    ("gta5", Game::Gta5(Gta5Edition::Legacy)),
    ("gta5e", Game::Gta5(Gta5Edition::Enhanced)),
    ("rdr2", Game::Rdr2),
    ("gta6", Game::Gta6),
];

/// The game with the short name `id`.
pub fn game(id: &str) -> Option<Game> {
    GAMES.iter().find(|(known, _)| known.eq_ignore_ascii_case(id)).map(|(_, game)| *game)
}

/// A set of games, one bit for each of [`GAMES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Games(u8);

impl Games {
    pub const GTA4: Self = Self(1);
    /// Both editions.
    pub const GTA5: Self = Self(2 | 4);
    pub const RDR2: Self = Self(8);
    pub const GTA6: Self = Self(16);
    pub const ALL: Self = Self(31);

    pub const fn and(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub fn has(self, game: Game) -> bool {
        GAMES.iter().position(|(_, g)| *g == game).is_some_and(|i| self.0 & (1 << i) != 0)
    }
}

/// What a file is about; the window has an icon for each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Archive,
    Texture,
    Image,
    Model,
    Fragment,
    Particles,
    Collision,
    Path,
    Map,
    Terrain,
    Xml,
    Table,
    Data,
    Animation,
    Video,
    Settings,
    Text,
    Audio,
    Script,
    Language,
    Package,
    Other,
}

impl Category {
    /// The icon's name in the window.
    pub const fn icon(self) -> &'static str {
        match self {
            Self::Archive => "archive",
            Self::Texture => "texture",
            Self::Image => "image",
            Self::Model => "model",
            Self::Fragment => "fragment",
            Self::Particles => "particles",
            Self::Collision => "collision",
            Self::Path => "path",
            Self::Map => "map",
            Self::Terrain => "terrain",
            Self::Xml => "xml",
            Self::Table => "table",
            Self::Data => "data",
            Self::Animation => "anim",
            Self::Video => "video",
            Self::Settings => "settings",
            Self::Text => "text",
            Self::Audio => "audio",
            Self::Script => "script",
            Self::Language => "lang",
            Self::Package => "package",
            Self::Other => "file",
        }
    }
}

/// A kind of file. The same kind has the same name in every game, whatever its extension is there.
#[derive(Debug, PartialEq, Eq)]
pub struct Kind {
    pub name: &'static str,
    /// What such files are, in one sentence.
    pub meaning: &'static str,
    pub category: Category,
}

/// How a file is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preview {
    /// Opens like a folder.
    Archive,
    /// Its textures as pictures.
    Textures,
    Picture,
    /// In 3D.
    Model,
    /// Its animations, played on a model.
    Animations,
    /// Its sounds, played.
    Sounds,
    Video,
    Xml,
    Text,
    /// The instructions of a compiled script.
    Script,
    /// A list of what it holds.
    Contents,
    /// Only its bytes.
    Bytes,
}

impl Preview {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Archive => "opens like a folder",
            Self::Textures => "textures",
            Self::Picture => "picture",
            Self::Model => "3D",
            Self::Animations => "animations",
            Self::Sounds => "sounds",
            Self::Video => "video",
            Self::Xml => "XML",
            Self::Text => "text",
            Self::Script => "disassembly",
            Self::Contents => "list of contents",
            Self::Bytes => "bytes",
        }
    }
}

/// A format files are exported to and imported from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Pictures; imports also take JPEG, TGA, BMP and WebP.
    Png,
    Dds,
    /// glTF (`.glb`).
    Gltf,
    /// Wavefront OBJ.
    Obj,
    /// OpenIV's openFormats.
    OpenFormats,
    Wav,
    Xml,
    Text,
    /// A Flash movie.
    Swf,
}

impl Format {
    pub const ALL: [Self; 9] =
        [Self::Png, Self::Dds, Self::Gltf, Self::Obj, Self::OpenFormats, Self::Wav, Self::Xml, Self::Text, Self::Swf];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Dds => "DDS",
            Self::Gltf => "glTF",
            Self::Obj => "OBJ",
            Self::OpenFormats => "openFormats",
            Self::Wav => "WAV",
            Self::Xml => "XML",
            Self::Text => "text",
            Self::Swf => "SWF",
        }
    }

    /// What `openrage extract --as` calls it.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Dds => "dds",
            Self::Gltf => "glb",
            Self::Obj => "obj",
            Self::OpenFormats => "openformats",
            Self::Wav => "wav",
            Self::Xml => "xml",
            Self::Text => "text",
            Self::Swf => "swf",
        }
    }
}

/// How the contents of a file are changed in OpenRAGE itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edit {
    No,
    /// As text of a form of its own, or a file that is text.
    Text,
    /// As the XML the file is turned into, in every game alike.
    Xml,
    /// What it holds, one by one: files, textures, sounds, or the materials of a model.
    Parts,
}

impl Edit {
    pub const fn name(self) -> &'static str {
        match self {
            Self::No => "no",
            Self::Text => "as text",
            Self::Xml => "as XML",
            Self::Parts => "its parts",
        }
    }
}

/// What can be done with files of some extensions in some games.
#[derive(Debug, Clone, Copy)]
pub struct Row {
    pub games: Games,
    /// In small letters, without the dot; "" stands for names without one.
    pub extensions: &'static [&'static str],
    pub kind: &'static Kind,
    pub preview: Preview,
    pub exports: &'static [Format],
    pub edit: Edit,
    pub imports: &'static [Format],
    /// What is not possible and why, in one sentence; "" if nothing is missing.
    pub limit: &'static str,
}

impl Row {
    /// Whether its contents can be changed at all, besides replacing the whole file.
    pub fn can_change(&self) -> bool {
        self.edit != Edit::No || !self.imports.is_empty()
    }

    /// How far the support goes.
    pub fn support(&self) -> Support {
        match (self.can_change(), self.preview) {
            (true, _) if self.limit.is_empty() => Support::Full,
            (true, _) => Support::Partial,
            (false, Preview::Bytes) if self.exports.is_empty() => Support::Bytes,
            (false, _) => Support::View,
        }
    }
}

/// How far the support of a file type goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Support {
    /// Shown, and everything in it can be changed.
    Full,
    /// Shown and changed, with the limits its row names.
    Partial,
    /// Shown or exported, not changed.
    View,
    /// Only its bytes are shown.
    Bytes,
}

impl Support {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Partial => "partial",
            Self::View => "view only",
            Self::Bytes => "bytes only",
        }
    }
}

/// The extension of the file called `name` (or at such a path), in small letters; "" without one.
pub fn extension(name: &str) -> String {
    let name = name.rsplit('/').next().unwrap_or(name);
    name.rsplit_once('.').map_or(String::new(), |(_, e)| e.to_ascii_lowercase())
}

/// What is known about the file called `name` in `game`.
pub fn of(game: Game, name: &str) -> Option<&'static Row> {
    let extension = extension(name);
    TABLE.iter().find(|r| r.games.has(game) && r.extensions.contains(&extension.as_str()))
}

/// What is known about files called `name` in any game, the oldest first.
pub fn in_any_game(name: &str) -> impl Iterator<Item = &'static Row> {
    GAMES.iter().filter_map(move |(_, game)| of(*game, name))
}

/// The formats the file called `name` can be exported to in `game`.
pub fn exports(game: Game, name: &str) -> &'static [Format] {
    of(game, name).map_or(&[], |r| r.exports)
}

/// The formats the contents of the file called `name` can be imported from in `game`.
pub fn imports(game: Game, name: &str) -> &'static [Format] {
    of(game, name).map_or(&[], |r| r.imports)
}

#[cfg(test)]
mod tests;
