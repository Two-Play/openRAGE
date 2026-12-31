//! Why a format that files of the same kind have in another game, or in another place, is not offered for a file.

use super::{Category, Edit, Format, Preview, Row, TABLE};

/// A format that is not offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Missing {
    pub format: Format,
    /// Exported to, but not imported from.
    pub import_only: bool,
    /// The reason, in one sentence.
    pub why: &'static str,
}

const OPEN_FORMATS: &str = "This format describes files of GTA IV and GTA V only.";
const OPEN_SOUNDS: &str = "This format describes sounds of GTA V only.";
const MODEL_XML: &str = "Models have an XML form for Red Dead Redemption 2 only.";
const COLLISION_XML: &str = "Collisions have an XML form in every game but GTA IV.";
const PLAIN_TEXT: &str = "The file is text already: edit it, or extract it as it is.";
const AS_TEXT: &str = "Files of this kind are written as text in this game.";
const AS_XML: &str = "Files of this kind are written as XML in this game.";
const PICTURES: &str = "The pictures in files of this kind are not read for this game yet.";
const SHAPE: &str = "The 3D shape of files of this kind is not exported for this game yet.";
const NOT_WRITTEN: &str = "The contents of files of this kind are not written as text or XML for this game yet.";
const ORDER: &str = "An import for GTA VI needs the vertices in the order of the file, which only OBJ keeps.";
const NO_SHAPES: &str = "New shapes cannot be written into the collision dictionaries of this game.";
const COLLISION_BACK: &str = "Collisions of this game are changed as XML, which keeps their bounds, materials and flags; the other formats have only the triangles.";
const IN_OPENED: &str = "Open the file and replace the picture there.";
const BY_REPLACING: &str = "Replace… takes files of this format.";
const LOOSE: &str = "This is only written into a file of an archive that is open in the list.";

/// Every reason [`Row::missing`] can give.
pub const REASONS: [&str; 16] = [
    OPEN_FORMATS,
    OPEN_SOUNDS,
    MODEL_XML,
    COLLISION_XML,
    PLAIN_TEXT,
    AS_TEXT,
    AS_XML,
    PICTURES,
    SHAPE,
    NOT_WRITTEN,
    ORDER,
    NO_SHAPES,
    COLLISION_BACK,
    IN_OPENED,
    BY_REPLACING,
    LOOSE,
];

impl Row {
    /// The formats that files of this kind are exported to or imported from in any game and this one is not,
    /// where `imports` is what is offered for it. Empty if the row's `limit` already says it all: of a file that
    /// is not read nothing is written.
    pub fn missing(&self, imports: &[Format]) -> Vec<Missing> {
        if self.is_unread() {
            return Vec::new();
        }
        let same_kind = || TABLE.iter().filter(|r| r.kind.name == self.kind.name);
        let gap = |format: Format| {
            if !self.exports.contains(&format) {
                let elsewhere = same_kind().any(|r| r.exports.contains(&format) || r.imports.contains(&format));
                return elsewhere.then(|| Missing { format, import_only: false, why: self.why_no_export(format) });
            }
            // (That nothing at all can be written is what the limit says.)
            let elsewhere = self.can_change() && same_kind().any(|r| r.imports.contains(&format));
            (elsewhere && !imports.contains(&format)).then(|| Missing {
                format,
                import_only: true,
                why: self.why_no_import(format),
            })
        };
        Format::ALL.into_iter().filter_map(gap).collect()
    }

    /// Whether nothing is taken from the file or written into it.
    fn is_unread(&self) -> bool {
        self.exports.is_empty() && (!self.can_change() || self.preview == Preview::Bytes)
    }

    fn why_no_export(&self, format: Format) -> &'static str {
        let plain = self.edit == Edit::Text && self.exports.is_empty();
        let shape = matches!(self.kind.category, Category::Model | Category::Fragment);
        match format {
            Format::OpenFormats if self.kind.category == Category::Audio => OPEN_SOUNDS,
            Format::OpenFormats => OPEN_FORMATS,
            Format::Text | Format::Xml if plain => PLAIN_TEXT,
            Format::Text if self.exports.contains(&Format::Xml) => AS_XML,
            Format::Xml if self.exports.contains(&Format::Text) => AS_TEXT,
            Format::Xml if self.kind.category == Category::Collision => COLLISION_XML,
            Format::Xml if shape => MODEL_XML,
            Format::Png | Format::Dds => PICTURES,
            Format::Gltf => SHAPE,
            Format::Text | Format::Xml => NOT_WRITTEN,
            Format::Wav | Format::Swf | Format::Obj => "",
        }
    }

    fn why_no_import(&self, format: Format) -> &'static str {
        match format {
            Format::Png | Format::Dds if self.edit == Edit::Parts => IN_OPENED,
            Format::Png | Format::Dds => BY_REPLACING,
            _ if self.imports.contains(&format) => LOOSE,
            // (That of the other collisions is not edited in the window.)
            Format::Gltf | Format::Obj if self.kind.category == Category::Collision && self.edit == Edit::Xml => {
                NO_SHAPES
            }
            Format::Gltf | Format::Obj if self.kind.category == Category::Collision => COLLISION_BACK,
            Format::Gltf => ORDER,
            _ => "",
        }
    }
}
