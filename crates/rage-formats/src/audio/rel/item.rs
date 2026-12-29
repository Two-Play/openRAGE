//! Entries taken apart by their [layout](super::layout), and put together again.
//!
//! A sound starts with its type byte and a u32 of flags. Unless the flags are
//! `0xAAAAAAAA` ("nothing set"), each set bit stands for one optional field
//! that follows, in bit order; [`HEADER`] lists them. The entries of the other
//! files start with their type byte and, in 24 bits, where the name table of the
//! game's tools has their name; all but the game data then have a u32 of flags.

use std::collections::HashMap;

use rage_core::bytes::Cursor;
use rage_core::hash::joaat;
use roxmltree::Node;

use super::layout::{self, Field, Layout, Number, What};
use super::{Entry, Kind, Rel, RelError, err};

/// "No optional field is set."
const NO_FLAGS: u32 = 0xAAAA_AAAA;

/// The optional fields of sounds by flag bit. The sizes were solved from the
/// game's files; bit 1 is not known by name, and bits 30 and 31 never occur.
const HEADER: [(&str, Number); 30] = [
    ("Flags", Number::Hex(4)),
    ("Unnamed1", Number::Unsigned(2)),
    ("Volume", Number::Signed(2)),
    ("VolumeVariance", Number::Unsigned(2)),
    ("Pitch", Number::Signed(2)),
    ("PitchVariance", Number::Unsigned(2)),
    ("Pan", Number::Unsigned(2)),
    ("PanVariance", Number::Unsigned(2)),
    ("Predelay", Number::Unsigned(2)),
    ("PredelayVariance", Number::Unsigned(2)),
    ("StartOffset", Number::Signed(4)),
    ("StartOffsetVariance", Number::Signed(4)),
    ("AttackTime", Number::Unsigned(2)),
    ("ReleaseTime", Number::Unsigned(2)),
    ("DopplerFactor", Number::Unsigned(2)),
    ("Category", Number::Hash),
    ("LowPassCutoff", Number::Unsigned(2)),
    ("LowPassCutoffVariance", Number::Unsigned(2)),
    ("HighPassCutoff", Number::Unsigned(2)),
    ("HighPassCutoffVariance", Number::Unsigned(2)),
    ("VolumeCurve", Number::Hash),
    ("VolumeCurveScale", Number::Signed(2)),
    ("VolumeCurvePlateau", Number::Unsigned(1)),
    ("SpeakerMask", Number::Unsigned(1)),
    ("EffectRoute", Number::Unsigned(1)),
    ("PredelayVariable", Number::Hash),
    ("StartOffsetVariable", Number::Hash),
    ("SmallReverbSend", Number::Unsigned(2)),
    ("MediumReverbSend", Number::Unsigned(2)),
    ("LargeReverbSend", Number::Unsigned(2)),
];

/// The flags of the files that have them in all their entries.
const FLAGS: (&str, Number) = ("Flags", Number::Hex(4));

/// A value of an entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Value {
    Number(String),
    /// A name or its hash; empty for none.
    Name(String),
    Text(String),
    Bytes(Vec<u8>),
    /// Items of one unnamed value each, or of named ones.
    Items(Vec<Values>),
}

pub(super) type Values = Vec<(&'static str, Value)>;

/// The bytes of an entry and where in them the file's tables list a reference.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Item {
    pub bytes: Vec<u8>,
    pub entries: Vec<usize>,
    pub packs: Vec<usize>,
}

/// An entry taken apart.
#[derive(Debug, Clone, Default)]
pub(super) struct Decoded {
    /// The optional fields of a sound; `None` if its flags say there are none.
    pub header: Option<Values>,
    pub fields: Values,
    /// The fields account for every byte.
    pub complete: bool,
}

/// The hash of a name as text: `hash_XXXXXXXX`, or the name itself. Wave packs
/// are named with `\` and hashed with `/`.
pub(super) fn hash_of(text: &str) -> u32 {
    if text.is_empty() {
        return 0;
    }
    let hex = text.strip_prefix("hash_").filter(|h| h.len() == 8).and_then(|h| u32::from_str_radix(h, 16).ok());
    hex.unwrap_or_else(|| joaat(&text.replace('\\', "/")))
}

impl Rel {
    /// The name behind a hash if it stands for it wherever the text is read, else `hash_XXXXXXXX`; empty for 0.
    pub(super) fn text_of(&self, hash: u32) -> String {
        if hash == 0 {
            return String::new();
        }
        let name = self.name_of(hash);
        let plain = !name.chars().any(char::is_control) && name.trim() == name;
        if plain && hash_of(&name) == hash { name } else { format!("hash_{hash:08X}") }
    }

    fn number(&self, c: &mut Cursor, number: Number) -> Option<Value> {
        let raw = c.bytes(number.size())?;
        let bits = raw.iter().rev().fold(0u32, |v, b| v << 8 | u32::from(*b));
        Some(match number {
            Number::Unsigned(_) => Value::Number(bits.to_string()),
            Number::Signed(size) => {
                let unused = 32 - 8 * size as u32;
                Value::Number(((bits << unused) as i32 >> unused).to_string())
            }
            Number::Hex(size) => Value::Number(format!("0x{bits:0width$X}", width = size * 2)),
            Number::Float => {
                let v = f32::from_bits(bits);
                Value::Number(if v.is_finite() { v.to_string() } else { format!("0x{bits:08X}") })
            }
            Number::Hash | Number::Entry | Number::Pack => Value::Name(self.text_of(bits)),
        })
    }

    /// The entry taken apart as far as its layout fits it.
    pub(super) fn decode(&self, entry: &Entry) -> Decoded {
        let bytes = self.bytes(entry);
        let mut c = Cursor::new(bytes);
        let mut out = Decoded::default();
        match self.kind {
            Kind::Speech => {}
            Kind::Sounds => match self.header(&mut c) {
                Some(header) => out.header = header,
                None => return out,
            },
            _ => {
                if c.skip(4).is_none() {
                    return out;
                }
            }
        }
        let Some(layout) = self.layout(entry) else { return out };
        let flags = match has_flags(self.kind) {
            true => self.number(&mut c, FLAGS.1).map(|v| vec![(FLAGS.0, v)]),
            false => Some(Vec::new()),
        };
        let mut lengths = HashMap::new();
        let fields = flags.and_then(|mut values| {
            self.values(&layout.fields, &mut c, &mut lengths, &mut values)?;
            Some(values)
        });
        if let Some(fields) = fields.filter(|_| c.remaining() == 0) {
            out.fields = fields;
            out.complete = true;
        }
        out
    }

    /// The layout an entry should have.
    pub(super) fn layout(&self, entry: &Entry) -> Option<&'static Layout> {
        let key = if self.kind == Kind::Speech {
            // Without a type byte only a listed reference tells such entries apart.
            if self.references(entry).len() != 1 {
                return None;
            }
            entry.len
        } else {
            self.entry_type(entry)?.into()
        };
        layout::of(self.kind, key)
    }

    /// The optional fields of a sound; leaves the cursor at the fields of its type.
    fn header(&self, c: &mut Cursor) -> Option<Option<Values>> {
        c.skip(1)?;
        let flags = c.u32()?;
        if flags == NO_FLAGS {
            return Some(None);
        }
        if flags >> HEADER.len() != 0 {
            return None;
        }
        let set = HEADER.iter().enumerate().filter(|(bit, _)| flags >> bit & 1 != 0);
        set.map(|(_, (name, number))| Some((*name, self.number(c, *number)?))).collect::<Option<_>>().map(Some)
    }

    fn values(
        &self,
        fields: &'static [Field],
        c: &mut Cursor,
        lengths: &mut HashMap<&'static str, usize>,
        out: &mut Values,
    ) -> Option<()> {
        for field in fields {
            let name = field.name.as_str();
            let value = match &field.what {
                What::Number(number) => self.number(c, *number)?,
                What::Text(room) => {
                    let len = room.map_or_else(|| c.u8().map(usize::from), Some)?;
                    let text = c.bytes(len)?;
                    let padding = if room.is_some() { text.iter().rev().take_while(|b| **b == 0).count() } else { 0 };
                    Value::Text(escaped(&text[..len - padding]))
                }
                What::List { count, aligned, of } => {
                    let count = c.bytes(*count)?.iter().rev().fold(0usize, |v, b| v << 8 | usize::from(*b));
                    if *aligned {
                        zeros(c, 4)?;
                    }
                    self.items(count, of, c, lengths)?
                }
                What::Array { len, of } => self.items(*len, of, c, lengths)?,
                What::Length => {
                    lengths.insert(name, c.u32()? as usize);
                    continue;
                }
                What::Blob => Value::Bytes(c.bytes(*lengths.get(name)?)?.to_vec()),
                What::Align(to) => {
                    zeros(c, *to)?;
                    continue;
                }
                What::End if c.remaining() == 0 => return Some(()),
                What::End => continue,
            };
            out.push((name, value));
        }
        Some(())
    }

    fn items(
        &self,
        count: usize,
        of: &'static [Field],
        c: &mut Cursor,
        lengths: &mut HashMap<&'static str, usize>,
    ) -> Option<Value> {
        // Every item takes a byte at least.
        if count > c.remaining() {
            return None;
        }
        let mut items = Vec::with_capacity(count);
        for _ in 0..count {
            let mut item = Values::new();
            self.values(of, c, lengths, &mut item)?;
            items.push(item);
        }
        Some(Value::Items(items))
    }
}

fn has_flags(kind: Kind) -> bool {
    !matches!(kind, Kind::Sounds | Kind::Speech | Kind::Game)
}

/// Skips zeros up to a multiple of `to`; `None` if something else is there.
fn zeros(c: &mut Cursor, to: usize) -> Option<()> {
    let padding = c.bytes(c.pos().next_multiple_of(to) - c.pos())?;
    padding.iter().all(|b| *b == 0).then_some(())
}

/// Text with every byte that is not plain ASCII as `\xNN`.
fn escaped(text: &[u8]) -> String {
    let mut out = String::with_capacity(text.len());
    for &b in text {
        match b {
            b'\\' => out.push_str("\\\\"),
            b' '..=b'~' => out.push(char::from(b)),
            _ => out.push_str(&format!("\\x{b:02X}")),
        }
    }
    out
}

fn unescaped(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if !c.is_ascii() {
            return None;
        }
        if c != '\\' {
            out.push(c as u8);
            rest = &rest[1..];
        } else if rest.starts_with("\\\\") {
            out.push(b'\\');
            rest = &rest[2..];
        } else {
            out.push(u8::from_str_radix(rest.strip_prefix("\\x")?.get(..2)?, 16).ok()?);
            rest = &rest[4..];
        }
    }
    Some(out)
}

/// The elements inside an element, taken out by name.
struct Elements<'a, 'i> {
    parent: Node<'a, 'i>,
    left: Vec<Node<'a, 'i>>,
}

impl<'a, 'i> Elements<'a, 'i> {
    fn of(parent: Node<'a, 'i>) -> Self {
        // Reversed: they are mostly taken from the front.
        let mut left: Vec<_> = parent.children().filter(Node::is_element).collect();
        left.reverse();
        Elements { parent, left }
    }

    fn take(&mut self, name: &str) -> Option<Node<'a, 'i>> {
        let at = self.left.iter().rposition(|n| n.has_tag_name(name))?;
        Some(self.left.remove(at))
    }

    fn need(&mut self, name: &str) -> Result<Node<'a, 'i>, RelError> {
        self.take(name).ok_or_else(|| at(self.parent, format!("<{name}> is missing")))
    }

    fn finish(&self) -> Result<(), RelError> {
        let left = self.left.last();
        left.map_or(Ok(()), |n| {
            Err(at(*n, format!("<{}> is not a field here, or is there twice", n.tag_name().name())))
        })
    }
}

/// An error with the line of the XML it is in.
pub(super) fn at(node: Node, message: impl std::fmt::Display) -> RelError {
    err(format!("line {}: {message}", node.document().text_pos_at(node.range().start).row))
}

fn text<'a>(node: Node<'a, '_>) -> &'a str {
    node.text().unwrap_or("")
}

pub(super) fn bytes_of(node: Node) -> Result<Vec<u8>, RelError> {
    let digits: String = node.children().filter_map(|n| n.text()).flat_map(str::split_whitespace).collect();
    let pair = |i: usize| digits.get(i..i + 2).and_then(|p| u8::from_str_radix(p, 16).ok());
    let bytes: Option<Vec<u8>> = (0..digits.len()).step_by(2).map(pair).collect();
    bytes.ok_or_else(|| at(node, "the bytes are not pairs of hexadecimal digits"))
}

/// The bits of a number, if it fits.
fn bits(text: &str, number: Number) -> Option<u32> {
    let text = text.trim();
    let hex = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X"));
    let size = number.size();
    let mask = u32::MAX >> (32 - 8 * size as u32);
    if let Some(hex) = hex {
        return u32::from_str_radix(hex, 16).ok().filter(|v| v & !mask == 0);
    }
    if number == Number::Float {
        return text.parse::<f32>().ok().map(f32::to_bits);
    }
    let v: i64 = text.parse().ok()?;
    let range = match number {
        Number::Signed(_) => -(i64::from(mask) / 2 + 1)..=i64::from(mask) / 2,
        _ => 0..=i64::from(mask),
    };
    range.contains(&v).then_some(v as u32 & mask)
}

impl Item {
    fn number(&mut self, node: Node, number: Number) -> Result<(), RelError> {
        let bits = match number {
            Number::Hash | Number::Entry | Number::Pack => {
                match number {
                    Number::Entry => self.entries.push(self.bytes.len()),
                    Number::Pack => self.packs.push(self.bytes.len()),
                    _ => {}
                }
                hash_of(text(node).trim())
            }
            _ => {
                let value = node.attribute("value").unwrap_or_else(|| text(node));
                bits(value, number).ok_or_else(|| {
                    at(node, format!("{value:?} is no number that <{}> can hold", node.tag_name().name()))
                })?
            }
        };
        self.bytes.extend_from_slice(&bits.to_le_bytes()[..number.size()]);
        Ok(())
    }

    fn text(&mut self, node: Node, room: Option<usize>) -> Result<(), RelError> {
        let text = unescaped(text(node)).ok_or_else(|| at(node, "the text has characters the game's files cannot"))?;
        if text.len() > room.unwrap_or(255) {
            return Err(at(node, format!("the text is longer than {} characters", room.unwrap_or(255))));
        }
        if room.is_none() {
            self.bytes.push(text.len() as u8);
        }
        self.bytes.extend_from_slice(&text);
        self.bytes.resize(self.bytes.len() + room.map_or(0, |room| room - text.len()), 0);
        Ok(())
    }

    fn fields(
        &mut self,
        fields: &[Field],
        from: &mut Elements,
        lengths: &mut HashMap<String, usize>,
    ) -> Result<(), RelError> {
        for field in fields {
            match &field.what {
                What::Length => {
                    lengths.insert(field.name.clone(), self.bytes.len());
                    self.bytes.extend([0; 4]);
                }
                What::Align(to) => self.bytes.resize(self.bytes.len().next_multiple_of(*to), 0),
                What::End if from.left.is_empty() => return Ok(()),
                What::End => {}
                what => self.value(what, from.need(&field.name)?, lengths)?,
            }
        }
        Ok(())
    }

    fn value(&mut self, what: &What, node: Node, lengths: &mut HashMap<String, usize>) -> Result<(), RelError> {
        match what {
            What::Number(number) => self.number(node, *number),
            What::Text(room) => self.text(node, *room),
            What::Blob => {
                let bytes = bytes_of(node)?;
                if let Some(at) = lengths.get(node.tag_name().name()) {
                    self.bytes[*at..at + 4].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
                }
                self.bytes.extend(bytes);
                Ok(())
            }
            What::List { count, aligned, of } => {
                let items = items_of(node)?;
                if items.len() as u64 >= 1 << (8 * count) {
                    return Err(at(node, format!("{} items are more than fit", items.len())));
                }
                self.bytes.extend_from_slice(&items.len().to_le_bytes()[..*count]);
                if *aligned {
                    self.bytes.resize(self.bytes.len().next_multiple_of(4), 0);
                }
                self.items(&items, of, lengths)
            }
            What::Array { len, of } => {
                let items = items_of(node)?;
                if items.len() != *len {
                    return Err(at(node, format!("there must be {len} items, not {}", items.len())));
                }
                self.items(&items, of, lengths)
            }
            What::Length | What::Align(_) | What::End => Ok(()),
        }
    }

    fn items(&mut self, items: &[Node], of: &[Field], lengths: &mut HashMap<String, usize>) -> Result<(), RelError> {
        for item in items {
            if let [Field { name, what }] = of
                && name.is_empty()
            {
                self.value(what, *item, lengths)?;
                continue;
            }
            let mut elements = Elements::of(*item);
            self.fields(of, &mut elements, lengths)?;
            elements.finish()?;
        }
        Ok(())
    }

    /// Puts the entry together that `node` describes. `name_place`: the three bytes after
    /// the type byte, which only the game's tools use.
    pub(super) fn from_xml(kind: Kind, layout: &Layout, name_place: [u8; 3], node: Node) -> Result<Item, RelError> {
        let mut item = Item::default();
        let mut elements = Elements::of(node);
        if kind != Kind::Speech {
            item.bytes.push(layout.key as u8);
        }
        match kind {
            Kind::Speech => {}
            Kind::Sounds => item.header(elements.take("Header"))?,
            _ => item.bytes.extend(name_place),
        }
        if has_flags(kind) {
            item.number(elements.need(FLAGS.0)?, FLAGS.1)?;
        }
        item.fields(&layout.fields, &mut elements, &mut HashMap::new())?;
        elements.finish()?;
        Ok(item)
    }

    fn header(&mut self, node: Option<Node>) -> Result<(), RelError> {
        let Some(node) = node else {
            self.bytes.extend(NO_FLAGS.to_le_bytes());
            return Ok(());
        };
        let place = self.bytes.len();
        self.bytes.extend([0; 4]);
        let (mut elements, mut flags) = (Elements::of(node), 0u32);
        for (bit, (name, number)) in HEADER.iter().enumerate() {
            if let Some(field) = elements.take(name) {
                flags |= 1 << bit;
                self.number(field, *number)?;
            }
        }
        elements.finish()?;
        self.bytes[place..place + 4].copy_from_slice(&flags.to_le_bytes());
        Ok(())
    }
}

/// The `<Item>`s of a list.
pub(super) fn items_of<'a, 'i>(node: Node<'a, 'i>) -> Result<Vec<Node<'a, 'i>>, RelError> {
    let items: Vec<_> = node.children().filter(Node::is_element).collect();
    match items.iter().find(|n| !n.has_tag_name("Item")) {
        Some(other) => Err(at(*other, format!("<{}> among the items", other.tag_name().name()))),
        None => Ok(items),
    }
}
