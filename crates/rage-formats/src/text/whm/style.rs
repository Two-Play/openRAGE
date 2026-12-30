//! The finished style of a page's node: which values there are, how HTML writes them and what is usual.

use std::fmt::Write;

use rage_resource::{Resource, ResourceError};

use super::bad;

/// How a value is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    /// Pixels; -1 is `auto`.
    Pixels,
    /// Pixels as a whole number.
    WholePixels,
    /// Alpha, red, green, blue from the highest byte.
    Colour,
    /// One of the words in [`WORDS`].
    Word,
    Number,
}

/// A value of a node's style.
pub(super) struct Property {
    name: &'static str,
    offset: u64,
    form: Form,
    /// Nodes take it from their parent if it is not given.
    inherited: bool,
    /// An attribute of its own, not part of `style`.
    attribute: bool,
}

const fn css(name: &'static str, offset: u64, form: Form) -> Property {
    Property { name, offset, form, inherited: false, attribute: false }
}

const fn inherited(name: &'static str, offset: u64, form: Form) -> Property {
    Property { name, offset, form, inherited: true, attribute: false }
}

const fn attribute(name: &'static str, offset: u64, form: Form) -> Property {
    Property { name, offset, form, inherited: false, attribute: true }
}

const COUNT: usize = 29;
/// Checked on all 726 pages: a text always has the inherited values of its parent. Of the sides, the dark and light
/// colours of a table's border and the margins of a paragraph tell which is which.
pub(super) const STYLES: [Property; COUNT] = [
    css("width", 0x18, Form::Pixels),
    css("height", 0x1C, Form::Pixels),
    css("text-align", 0x4C, Form::Word),
    css("vertical-align", 0x50, Form::Word),
    inherited("color", 0x48, Form::Colour),
    inherited("font-size", 0x5C, Form::WholePixels),
    inherited("text-decoration", 0x54, Form::Word),
    inherited("--link-color", 0xD0, Form::Colour),
    inherited("--link-decoration", 0xD4, Form::Word),
    css("border-bottom-color", 0x6C, Form::Colour),
    css("border-bottom-style", 0x70, Form::Word),
    css("border-bottom-width", 0x74, Form::Pixels),
    css("border-left-color", 0x78, Form::Colour),
    css("border-left-style", 0x7C, Form::Word),
    css("border-left-width", 0x80, Form::Pixels),
    css("border-right-color", 0x84, Form::Colour),
    css("border-right-style", 0x88, Form::Word),
    css("border-right-width", 0x8C, Form::Pixels),
    css("border-top-color", 0x90, Form::Colour),
    css("border-top-style", 0x94, Form::Word),
    css("border-top-width", 0x98, Form::Pixels),
    css("margin-bottom", 0x9C, Form::Pixels),
    css("margin-left", 0xA0, Form::Pixels),
    css("margin-right", 0xA4, Form::Pixels),
    css("margin-top", 0xA8, Form::Pixels),
    attribute("cellpadding", 0xBC, Form::Pixels),
    attribute("cellspacing", 0xC0, Form::Pixels),
    attribute("colspan", 0xC4, Form::Number),
    attribute("rowspan", 0xC8, Form::Number),
];
const FIRST_BORDER: usize = 9;

const NONE: u32 = 0x13;
const SOLID: u32 = 0x14;
const NOT_GIVEN: u32 = u32::MAX;
const WORDS: [(u32, &str); 12] = [
    (NOT_GIVEN, "initial"),
    (0, "left"),
    (1, "right"),
    (2, "center"),
    (3, "justify"),
    (4, "top"),
    (5, "bottom"),
    (6, "middle"),
    (NONE, "none"),
    (SOLID, "solid"),
    (0x15, "underline"),
    (0x17, "line-through"),
];

const BACKGROUND: u64 = 0x34;
const PICTURE: u64 = 0x38;
/// Whether there is a background, of whatever kind.
const HAS_BACKGROUND: u64 = 0xCC;
const NO_COLOUR: u32 = 0xFFFF_FFFF;
const AUTO: u32 = 0xBF80_0000; // -1.0
const ONE: u32 = 0x3F80_0000; // 1.0
const BLACK: u32 = 0xFF00_0000;

impl Form {
    fn show(self, value: u32) -> String {
        match self {
            Self::Pixels if value == AUTO => "auto".to_owned(),
            Self::Pixels => format!("{}px", f32::from_bits(value)),
            Self::WholePixels => format!("{value}px"),
            Self::Colour => match (value & 0xFF_FFFF, value >> 24) {
                (rgb, 0xFF) => format!("#{rgb:06x}"),
                (rgb, alpha) => format!("#{rgb:06x}{alpha:02x}"),
            },
            Self::Word => {
                WORDS.iter().find(|(v, _)| *v == value).map_or_else(|| value.to_string(), |(_, w)| (*w).to_owned())
            }
            Self::Number => value.to_string(),
        }
    }

    fn read(self, text: &str) -> Option<u32> {
        let pixels = text.strip_suffix("px").unwrap_or(text).trim();
        match self {
            Self::Pixels if text == "auto" => Some(AUTO),
            Self::Pixels => pixels.parse::<f32>().ok().filter(|v| v.is_finite()).map(f32::to_bits),
            Self::WholePixels => pixels.parse().ok(),
            Self::Colour => {
                let digits = text.strip_prefix('#').filter(|d| d.bytes().all(|b| b.is_ascii_hexdigit()))?;
                let value = u32::from_str_radix(digits, 16).ok()?;
                match digits.len() {
                    6 => Some(0xFF00_0000 | value),
                    8 => Some(value.rotate_right(8)),
                    _ => None,
                }
            }
            Self::Word => WORDS.iter().find(|(_, w)| *w == text).map(|(v, _)| *v).or_else(|| text.parse().ok()),
            Self::Number => text.parse().ok(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Style {
    /// In the order of [`STYLES`].
    values: [u32; COUNT],
    background: Option<u32>,
    /// The name of the background picture.
    picture: Option<String>,
}

impl Style {
    pub(super) fn read(res: &Resource, node: u64) -> Result<Self, ResourceError> {
        let mut values = [0; COUNT];
        for (value, p) in values.iter_mut().zip(&STYLES) {
            *value = res.u32(node + p.offset)?;
        }
        let picture = match u64::from(res.u32(node + PICTURE)?) {
            0 => None,
            texture => Some(super::string(res, res.u32(texture + 0x14)?.into())?),
        };
        let (colour, has) = (res.u32(node + BACKGROUND)?, res.u8(node + HAS_BACKGROUND)? != 0);
        if !has && (colour != NO_COLOUR || picture.is_some()) {
            return Err(bad("a node has a background that is not used"));
        }
        let background = (has && (colour != NO_COLOUR || picture.is_none())).then_some(colour);
        Ok(Self { values, background, picture })
    }

    /// What a page starts with.
    pub(super) fn page() -> Self {
        let mut values = [0; COUNT];
        for (value, p) in values.iter_mut().zip(&STYLES) {
            *value = match p.name {
                "color" => BLACK,
                "font-size" => 14,
                "--link-color" => 0xFF00_00FF,
                _ => NONE,
            };
        }
        Self { values, background: None, picture: None }
    }

    /// The style of a node that is given none.
    pub(super) fn usual(kind: u32, tag: u32, parent: &Style) -> Self {
        let is_cell = matches!(tag, 35 | 36);
        let mut values = [0; COUNT];
        for (i, p) in STYLES.iter().enumerate() {
            // The sides come in the order bottom, left, right, top.
            let lit = matches!((i.saturating_sub(FIRST_BORDER)) / 3, 1 | 3);
            values[i] = match p.name {
                _ if p.inherited => parent.values[i],
                "width" | "height" => AUTO,
                "vertical-align" if is_cell => 6,
                "text-align" | "vertical-align" => NOT_GIVEN,
                "cellpadding" | "cellspacing" if kind < 2 => ONE,
                "colspan" | "rowspan" => 1,
                name if name.starts_with("border") && p.form == Form::Word => [NONE, SOLID][usize::from(is_cell)],
                name if name.starts_with("border") && p.form == Form::Colour => match (tag, lit) {
                    (33, false) | (35 | 36, true) => 0xFF66_6666,
                    (33, true) | (35 | 36, false) => 0xFFCC_CCCC,
                    _ => BLACK,
                },
                _ => 0,
            };
        }
        Self { values, background: None, picture: None }
    }

    /// Appends what differs from `usual` to the start of a tag.
    pub(super) fn push(&self, out: &mut String, usual: &Style) {
        let mut style = String::new();
        // Writing to a string does not fail.
        if let Some(colour) = self.background {
            let _ = write!(style, "background-color: {}; ", Form::Colour.show(colour));
        }
        for (i, p) in STYLES.iter().enumerate().filter(|(i, _)| self.values[*i] != usual.values[*i]) {
            let shown = p.form.show(self.values[i]);
            let _ = if p.attribute {
                write!(out, " {}=\"{}\"", p.name, shown.trim_end_matches("px"))
            } else {
                write!(style, "{}: {shown}; ", p.name)
            };
        }
        if let Some(picture) = &self.picture {
            let _ = write!(out, " background=\"{}\"", super::escape(picture));
        }
        if !style.is_empty() {
            let _ = write!(out, " style=\"{}\"", style.trim_end_matches("; "));
        }
    }

    /// Takes an attribute of a tag; `false` if it is not one of a style.
    pub(super) fn set_attribute(&mut self, name: &str, text: &str) -> Result<bool, String> {
        if name == "background" {
            self.picture = Some(text.to_owned());
            return Ok(true);
        }
        let Some(i) = STYLES.iter().position(|p| p.attribute && p.name == name) else { return Ok(false) };
        self.values[i] = STYLES[i].form.read(text).ok_or_else(|| format!("{name} cannot be {text:?}"))?;
        Ok(true)
    }

    /// Takes the `style` of a tag.
    pub(super) fn set_css(&mut self, css: &str) -> Result<(), String> {
        for part in css.split(';').map(str::trim).filter(|p| !p.is_empty()) {
            let (name, text) = part.split_once(':').ok_or_else(|| format!("{part:?} is not a style"))?;
            let (name, text) = (name.trim(), text.trim());
            let wrong = || format!("{name} cannot be {text:?}");
            if name == "background-color" {
                self.background = Some(Form::Colour.read(text).ok_or_else(wrong)?);
                continue;
            }
            let i = STYLES.iter().position(|p| !p.attribute && p.name == name);
            let i = i.ok_or_else(|| format!("{name} is not known in the game's pages"))?;
            self.values[i] = STYLES[i].form.read(text).ok_or_else(wrong)?;
        }
        Ok(())
    }

    /// Without a white background behind a picture, which the file does not tell from none.
    pub(super) fn normal(mut self) -> Self {
        self.background = self.background.filter(|c| *c != NO_COLOUR || self.picture.is_none());
        self
    }

    /// Whether the background picture is the same.
    pub(super) fn same_picture(&self, other: &Style) -> bool {
        self.picture == other.picture
    }

    /// Writes what differs from `old` over the values of the node.
    pub(super) fn write(&self, res: &mut Resource, node: u64, kind: u32, old: &Style) -> Result<(), ResourceError> {
        for (i, p) in STYLES.iter().enumerate().filter(|(i, _)| self.values[*i] != old.values[*i]) {
            let value = self.values[i].to_le_bytes();
            res.bytes_mut(node + p.offset, 4)?.copy_from_slice(&value);
            // Elements have their size twice.
            if kind == 0 && matches!(p.name, "width" | "height") {
                res.bytes_mut(node + p.offset + 8, 4)?.copy_from_slice(&value);
            }
        }
        if self.background != old.background {
            let colour = self.background.unwrap_or(NO_COLOUR);
            res.bytes_mut(node + BACKGROUND, 4)?.copy_from_slice(&colour.to_le_bytes());
            let has = self.background.is_some() || self.picture.is_some();
            res.bytes_mut(node + HAS_BACKGROUND, 1)?[0] = u8::from(has);
        }
        Ok(())
    }
}
