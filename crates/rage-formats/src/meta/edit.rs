//! Changing single values of a metadata file through its XML, in place.
//!
//! The reader marks, while it writes the XML, where each value it shows is
//! stored and how ([`Spot`]). An edited XML is then compared with the one the
//! file gives: only values that differ are encoded and put where they came
//! from, so every byte that is not understood stays as it is. Adding or
//! removing entries, map keys, names, and strings kept outside their structure
//! would move data and are refused.
//!
//! The result is read again before it is handed out: it must show the edited
//! XML, and hold the same bytes as before at every value that was not changed
//! (a value that the file stores once but shows twice fails here).

use std::collections::HashMap;

use rage_core::bytes::f16_to_f32;
use roxmltree::{Document, Node};

use super::line;
use crate::names;
use crate::xml::Writer;

/// Which text of an element shows a spot's values.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Part {
    Attribute(String),
    /// All text of the element: one value.
    Text,
    /// The text without the white space around it: one value.
    Trimmed,
    /// The numbers in the element and its items, apart by spaces or commas.
    Numbers,
    /// The text of each child element.
    Items,
}

/// How a value is stored. Little-endian; sizes in bytes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Code {
    Bool,
    Int {
        size: usize,
        signed: bool,
    },
    Half,
    Float,
    Double,
    /// An 8-byte float that is shown as a 4-byte one.
    ShortenedDouble,
    /// A name hash, shown as the name if it is known.
    Hash,
    /// A 64-bit name hash, shown as `hash_…` or nothing.
    Hash64,
    /// A value of the enum `key`.
    Enum {
        key: u32,
        size: usize,
    },
    /// Bits named by the enum `key`; with `all`, bits without a name are shown too.
    Flags {
        key: u32,
        size: usize,
        all: bool,
    },
    /// One byte as two hex digits, or so many in a row.
    Hex(usize),
    /// Characters in a buffer of this size, ended by a zero if there is room.
    FixedText(usize),
    /// Up to 15 characters, then a byte of `0x80` plus their number.
    ShortText,
    /// Characters somewhere else in the file, whose place others may use too: they are only shown.
    Apart,
    /// RBF: a 16-bit length and the characters.
    CountedText,
    /// RBF: a 32-bit length and the characters, with or without a zero.
    Content,
    /// RBF: the type byte of a record says true or false.
    TypeBool,
}

/// Where the values of one element are stored.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Spot {
    /// Where the element starts in the XML.
    pub element: usize,
    pub part: Part,
    pub code: Code,
    /// The address of each value, in the order they are shown.
    pub places: Vec<u64>,
}

/// The names and values of a file's enums.
pub(super) type Enums = HashMap<u32, Vec<(u32, i64)>>;

/// A file's XML and where its values are.
pub(super) struct Shown {
    pub xml: String,
    pub spots: Vec<Spot>,
    pub enums: Enums,
}

impl Shown {
    /// From a writer that marked the values, unless the XML is cut off.
    pub(super) fn new(mut w: Writer, enums: Enums) -> Result<Self, String> {
        if w.full() {
            return Err("the XML of this file is too long to change it this way".into());
        }
        let spots = w.spots.take().unwrap_or_default();
        Ok(Shown { xml: w.finish().0, spots, enums })
    }
}

/// `data` with other bytes at the patches, whose addresses are offsets in it.
pub(super) fn splice(data: &[u8], patches: &[Patch]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut at = 0;
    for p in patches {
        out.extend(&data[at..p.at as usize]);
        out.extend(&p.bytes);
        at = p.at as usize + p.len;
    }
    out.extend(&data[at..]);
    out
}

/// New bytes for old ones.
pub(super) struct Patch {
    pub at: u64,
    pub len: usize,
    pub bytes: Vec<u8>,
}

/// A file whose values can be changed.
pub(super) trait Source: Sized {
    fn show(&self) -> Result<Shown, String>;
    fn bytes(&self, at: u64, len: usize) -> Option<&[u8]>;
    /// The file with these patches, which do not overlap and are sorted by address.
    fn patched(&self, patches: &[Patch]) -> Result<Self, String>;
}

/// One value that was changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// The element, e.g. `CMapData/entities/Item[3]/position@x`.
    pub path: String,
    /// Where the value is: a virtual address in a resource, else the offset in the file.
    pub at: u64,
    pub old: String,
    pub new: String,
}

/// What [`check`] found.
#[derive(Debug, Default, Clone)]
pub struct Checked {
    /// Values that would be written as they are stored.
    pub values: usize,
    /// Values that would not, which therefore cannot be changed.
    pub fixed: Vec<String>,
}

type R<T> = Result<T, String>;

/// Whether two names are the same: one of them may be written as its hash.
fn same_name(a: &str, b: &str) -> bool {
    a == b || ((a.starts_with("hash_") || b.starts_with("hash_")) && names::parse(a) == names::parse(b))
}

fn own_text(node: Node) -> String {
    node.children().filter(Node::is_text).filter_map(|t| t.text()).collect()
}

fn elements<'a, 'i>(node: Node<'a, 'i>) -> impl Iterator<Item = Node<'a, 'i>> {
    node.children().filter(Node::is_element)
}

/// The texts of the values in this part of an element.
fn texts(node: Node, part: &Part) -> R<Vec<String>> {
    Ok(match part {
        Part::Attribute(name) => {
            // RBF has names with a prefix (`xi:href`), which XML keeps apart.
            let local = name.rsplit(':').next().unwrap_or(name);
            let value = node.attributes().find(|a| a.name() == local).map(|a| a.value());
            vec![value.ok_or_else(|| format!("{}: {name} is missing", path(node)))?.to_owned()]
        }
        Part::Text => vec![own_text(node)],
        Part::Trimmed => vec![own_text(node).trim().to_owned()],
        Part::Numbers => node
            .descendants()
            .filter(Node::is_text)
            .filter_map(|t| t.text())
            .flat_map(|t| t.split(|c: char| c.is_whitespace() || c == ','))
            .filter(|t| !t.is_empty())
            .map(str::to_owned)
            .collect(),
        Part::Items => elements(node).map(own_text).collect(),
    })
}

/// The path of an element for messages.
pub(super) fn path(node: Node) -> String {
    let mut steps: Vec<String> = node
        .ancestors()
        .filter(Node::is_element)
        .map(|n| match n.tag_name().name() {
            // The siblings start with the element itself.
            "Item" => format!("Item[{}]", n.prev_siblings().filter(Node::is_element).count() - 1),
            name => name.to_owned(),
        })
        .collect();
    steps.reverse();
    steps.join("/")
}

/// The path of a value.
fn value_path(node: Node, part: &Part, i: usize) -> String {
    match part {
        Part::Attribute(name) if name == "value" => path(node),
        Part::Attribute(name) => format!("{}@{name}", path(node)),
        Part::Text | Part::Trimmed => path(node),
        Part::Numbers | Part::Items => format!("{}[{i}]", path(node)),
    }
}

/// The spots of a file's XML by the place of their element.
fn by_element(spots: &[Spot]) -> HashMap<usize, Vec<usize>> {
    let mut map: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, spot) in spots.iter().enumerate() {
        map.entry(spot.element).or_default().push(i);
    }
    map
}

/// Walks a file's XML and an edited one side by side. Everything but the
/// values at the file's spots must be the same; those are paired up.
struct Pairing<'s, 'a, 'i> {
    spots: &'s [Spot],
    at: HashMap<usize, Vec<usize>>,
    /// Per spot its element in both.
    found: Vec<Option<(Node<'a, 'i>, Node<'a, 'i>)>>,
}

impl<'a, 'i> Pairing<'_, 'a, 'i> {
    /// `covered`: a spot of an element above shows this one's text.
    fn walk(&mut self, a: Node<'a, 'i>, b: Node<'a, 'i>, covered: bool) -> R<()> {
        let (name, other) = (a.tag_name().name(), b.tag_name().name());
        if !same_name(name, other) {
            return Err(format!("{}: <{other}> is in the place of <{name}>", path(a)));
        }
        let here = self.at.remove(&a.range().start).unwrap_or_default();
        let spots = self.spots;
        let parts: Vec<&Part> = here.iter().map(|i| &spots[*i].part).collect();
        self.attributes(a, b, &parts)?;
        let shown = covered || parts.iter().any(|p| !matches!(p, Part::Attribute(_)));
        if !shown && own_text(a).trim() != own_text(b).trim() {
            return Err(format!("{}: \"{}\" cannot be changed", path(a), own_text(a).trim()));
        }
        let (count, now) = (elements(a).count(), elements(b).count());
        if count != now {
            return Err(format!("{}: has {now} entries, was {count}; the number cannot be changed", path(a)));
        }
        let inside = covered || parts.iter().any(|p| matches!(p, Part::Numbers | Part::Items));
        for (x, y) in elements(a).zip(elements(b)) {
            self.walk(x, y, inside).map_err(|e| line::at(y, None, &e))?;
        }
        for i in here {
            self.found[i] = Some((a, b));
        }
        Ok(())
    }

    /// The attributes that are no values must be the same.
    fn attributes(&self, a: Node<'a, 'i>, b: Node<'a, 'i>, parts: &[&Part]) -> R<()> {
        let is_value =
            |name: &str| parts.iter().any(|p| matches!(p, Part::Attribute(n) if n.rsplit(':').next() == Some(name)));
        if !a.namespaces().eq(b.namespaces()) {
            return Err(format!("{}: xmlns cannot be changed", path(a)));
        }
        let find = |node: Node<'a, 'i>, name: &str| node.attributes().find(|a| a.name() == name).map(|a| a.value());
        for attribute in a.attributes() {
            let name = attribute.name();
            let now = find(b, name).ok_or_else(|| format!("{}: {name} is missing", path(a)))?;
            if !is_value(name) && !same_name(attribute.value(), now) {
                return Err(format!("{}: {name} \"{}\" cannot be changed", path(a), attribute.value()));
            }
        }
        match b.attributes().find(|n| find(a, n.name()).is_none()) {
            Some(new) => Err(format!("{}: there is no {} here", path(a), new.name())),
            None => Ok(()),
        }
    }
}

fn pair<'a, 'i>(spots: &[Spot], a: &'a Document<'i>, b: &'a Document<'i>) -> R<Vec<(Node<'a, 'i>, Node<'a, 'i>)>> {
    let mut pairing = Pairing { spots, at: by_element(spots), found: vec![None; spots.len()] };
    pairing.walk(a.root_element(), b.root_element(), false)?;
    pairing.found.into_iter().collect::<Option<_>>().ok_or_else(|| "a value has no element in the XML".to_owned())
}

fn parse(xml: &str) -> R<Document<'_>> {
    Document::parse(xml).map_err(|e| format!("not valid XML: {e}"))
}

/// The bytes a value takes.
fn stored<S: Source>(src: &S, code: Code, at: u64) -> R<&[u8]> {
    let get = |len: usize| src.bytes(at, len).ok_or_else(|| format!("a value at {at:#x} lies outside the file"));
    get(match code {
        Code::Bool | Code::TypeBool => 1,
        Code::Int { size, .. } | Code::Enum { size, .. } | Code::Flags { size, .. } => size,
        Code::Half => 2,
        Code::Float | Code::Hash => 4,
        Code::Double | Code::ShortenedDouble | Code::Hash64 => 8,
        Code::Hex(n) | Code::FixedText(n) => n,
        Code::ShortText => 16,
        Code::Apart => 0,
        Code::CountedText => 2 + usize::from(u16::from_le_bytes(get(2)?.try_into().unwrap_or_default())),
        Code::Content => 4 + u32::from_le_bytes(get(4)?.try_into().unwrap_or_default()) as usize,
    })
}

/// Why a text of [`Code::Apart`] is not changed.
const APART: &str = "this text is stored outside its record, where only its present length fits; it cannot be changed";

/// Changes the values of `src` to those of an edited XML.
pub(super) fn edit<S: Source>(src: &S, xml: &str) -> R<(S, Vec<Change>)> {
    let shown = src.show()?;
    let (before, after) = (parse(&shown.xml)?, parse(xml)?);
    let nodes = pair(&shown.spots, &before, &after)?;
    let mut changes = Vec::new();
    let mut patches: Vec<Patch> = Vec::new();
    // What each changed value must be when read again, by its spot and number.
    let mut wanted: HashMap<(usize, usize), Vec<u8>> = HashMap::new();
    for (s, (spot, (a, b))) in shown.spots.iter().zip(&nodes).enumerate() {
        let here = |e: String| line::at(*b, None, &e);
        let (old, new) = (texts(*a, &spot.part)?, texts(*b, &spot.part)?);
        if old == new {
            continue;
        }
        if old.len() != spot.places.len() {
            return Err(here(format!("{}: these values are not understood well enough to change them", path(*a))));
        }
        if old.len() != new.len() {
            let (now, was) = (new.len(), old.len());
            return Err(here(format!("{}: has {now} values, was {was}; the number cannot be changed", path(*a))));
        }
        for (i, (old, new)) in old.iter().zip(&new).enumerate().filter(|(_, (old, new))| old != new) {
            let at = spot.places[i];
            let name = || value_path(*a, &spot.part, i);
            if spot.code == Code::Apart {
                return Err(here(format!("{}: {APART}", name())));
            }
            let bytes = stored(src, spot.code, at)?;
            if encode(spot.code, bytes, old, &shown.enums).as_deref() != Ok(bytes) {
                return Err(here(format!("{}: this value is not understood well enough to change it", name())));
            }
            let now = encode(spot.code, bytes, new, &shown.enums).map_err(|e| here(format!("{}: {e}", name())))?;
            if now == bytes {
                continue;
            }
            changes.push(Change { path: name(), at, old: old.clone(), new: new.clone() });
            patches.push(Patch { at, len: bytes.len(), bytes: now.clone() });
            wanted.insert((s, i), now);
        }
    }
    let result = src.patched(&separate(patches)?)?;
    confirm(src, &shown, &result, &wanted, xml)?;
    Ok((result, changes))
}

/// Sorts patches; the same one twice is one, other overlaps are an error.
fn separate(mut patches: Vec<Patch>) -> R<Vec<Patch>> {
    patches.sort_by_key(|p| p.at);
    patches.dedup_by(|b, a| a.at == b.at && a.len == b.len && a.bytes == b.bytes);
    if let Some(w) = patches.windows(2).find(|w| w[0].at + w[0].len as u64 > w[1].at) {
        return Err(format!("two different values for the same place ({:#x})", w[1].at));
    }
    Ok(patches)
}

/// Reads the result again: it must show the edited XML, with the new bytes at
/// the changed values and the old ones at all others.
fn confirm<S: Source>(
    src: &S,
    shown: &Shown,
    result: &S,
    wanted: &HashMap<(usize, usize), Vec<u8>>,
    xml: &str,
) -> R<()> {
    let again = result.show()?;
    let (read, edited) = (parse(&again.xml)?, parse(xml)?);
    pair(&again.spots, &read, &edited).map_err(|e| format!("the changed file reads differently: {e}"))?;
    let layout = |spots: &[Spot]| spots.iter().map(|s| (s.code, s.places.len())).collect::<Vec<_>>();
    if layout(&again.spots) != layout(&shown.spots) {
        return Err("the changed file has other values than before".into());
    }
    for (s, (old, new)) in shown.spots.iter().zip(&again.spots).enumerate() {
        for (i, (from, to)) in old.places.iter().zip(&new.places).enumerate() {
            let expected = match wanted.get(&(s, i)) {
                Some(bytes) => bytes.as_slice(),
                None => stored(src, old.code, *from)?,
            };
            if stored(result, new.code, *to)? != expected {
                return Err(format!(
                    "the value at {from:#x} is shown in more than one place of the XML; change all of them alike"
                ));
            }
        }
    }
    Ok(())
}

/// Encodes every value of a file from its text and compares with what is stored.
pub(super) fn check<S: Source>(src: &S) -> R<Checked> {
    let shown = src.show()?;
    let doc = parse(&shown.xml)?;
    let nodes = pair(&shown.spots, &doc, &doc)?;
    let mut out = Checked::default();
    for (spot, (node, _)) in shown.spots.iter().zip(&nodes).filter(|(s, _)| s.code != Code::Apart) {
        let texts = texts(*node, &spot.part)?;
        if texts.len() != spot.places.len() {
            out.fixed.push(format!("{} ({} values shown, {} stored)", path(*node), texts.len(), spot.places.len()));
            continue;
        }
        for (i, (text, at)) in texts.iter().zip(&spot.places).enumerate() {
            let bytes = stored(src, spot.code, *at)?;
            if encode(spot.code, bytes, text, &shown.enums).as_deref() == Ok(bytes) {
                out.values += 1;
            } else {
                out.fixed.push(value_path(*node, &spot.part, i));
            }
        }
    }
    Ok(out)
}

/// The bytes for a value's text. `old` are the ones it replaces: what the
/// text does not say (unused characters, bits without a name) stays.
fn encode(code: Code, old: &[u8], text: &str, enums: &Enums) -> R<Vec<u8>> {
    match code {
        Code::Bool => {
            let on = boolean(text)?;
            Ok(if on == (old[0] != 0) { old.to_vec() } else { vec![u8::from(on)] })
        }
        Code::Apart => Ok(Vec::new()),
        Code::TypeBool => Ok(vec![if boolean(text)? { super::rbf::TYPE_TRUE } else { super::rbf::TYPE_FALSE }]),
        Code::Int { size, signed } => integer(text, size, signed, !signed),
        Code::Half | Code::Float | Code::Double | Code::ShortenedDouble => float(code, old, text),
        Code::Hash => {
            let hash = u32::from_le_bytes(old.try_into().unwrap_or_default());
            let same = names::value(hash) == text;
            Ok(if same { hash } else { names::parse_value(text.trim()) }.to_le_bytes().to_vec())
        }
        Code::Hash64 => {
            let digits = text.trim().strip_prefix("hash_").unwrap_or_else(|| text.trim());
            if digits.is_empty() {
                return Ok(vec![0; 8]);
            }
            let hash =
                u64::from_str_radix(digits, 16).map_err(|_| format!("\"{text}\" is not hash_ and hex digits"))?;
            Ok(hash.to_le_bytes().to_vec())
        }
        Code::Enum { key, size } => enum_value(enums.get(&key), size, old, text),
        Code::Flags { key, size, all } => flags(enums.get(&key), (size, all), old, text),
        Code::Hex(n) => hex(n, text),
        Code::FixedText(_) | Code::ShortText => inline_text(code, old, text),
        Code::CountedText | Code::Content => counted_text(code, old, text),
    }
}

fn boolean(text: &str) -> R<bool> {
    match text.trim().to_ascii_lowercase().as_str() {
        "true" | "1" => Ok(true),
        "false" | "0" => Ok(false),
        _ => Err(format!("\"{text}\" is neither true nor false")),
    }
}

fn hex(n: usize, text: &str) -> R<Vec<u8>> {
    let digits = text.trim().as_bytes();
    if digits.len() != 2 * n {
        return Err(format!("{} hex digits, not {}", digits.len(), 2 * n));
    }
    let digit = |b: u8| (b as char).to_digit(16).ok_or_else(|| format!("\"{text}\" is not hex"));
    digits.as_chunks::<2>().0.iter().map(|[a, b]| Ok((digit(*a)? << 4 | digit(*b)?) as u8)).collect()
}

/// An integer, decimal or `0x` hex, that fits the range of `signed` or `unsigned` numbers.
fn integer(text: &str, size: usize, signed: bool, unsigned: bool) -> R<Vec<u8>> {
    let t = text.trim();
    let parsed = match t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        Some(hex) => i128::from_str_radix(hex, 16),
        None => t.parse::<i128>(),
    };
    let v = parsed.map_err(|_| format!("\"{text}\" is not a whole number"))?;
    let bits = 8 * size as u32;
    let low = if signed { -(1i128 << (bits - 1)) } else { 0 };
    let high = if unsigned { (1i128 << bits) - 1 } else { (1i128 << (bits - 1)) - 1 };
    if !(low..=high).contains(&v) {
        return Err(format!("{text} is outside {low} to {high}"));
    }
    Ok(v.to_le_bytes()[..size].to_vec())
}

fn float(code: Code, old: &[u8], text: &str) -> R<Vec<u8>> {
    let t = text.trim();
    let v: f64 = t.parse().map_err(|_| format!("\"{text}\" is not a number"))?;
    let short: f32 = t.parse().map_err(|_| format!("\"{text}\" is not a number"))?;
    let now = match old.len() {
        2 => f64::from(f16_to_f32(u16::from_le_bytes(old.try_into().unwrap_or_default()))),
        4 => f64::from(f32::from_le_bytes(old.try_into().unwrap_or_default())),
        _ => f64::from_le_bytes(old.try_into().unwrap_or_default()),
    };
    // There are many NaN values; and the text of a shortened one does not tell it all.
    // A double that is a 4-byte float exactly is shown as one.
    let shortened = code == Code::ShortenedDouble || (code == Code::Double && f64::from(now as f32) == now);
    let shown_alike = shortened && (now as f32).to_bits() == short.to_bits();
    if (v.is_nan() && now.is_nan()) || shown_alike {
        return Ok(old.to_vec());
    }
    let (bytes, finite) = match code {
        Code::Half => {
            let bits = half_bits(short);
            (bits.to_le_bytes().to_vec(), f16_to_f32(bits).is_finite())
        }
        Code::Float => (short.to_le_bytes().to_vec(), short.is_finite()),
        _ => (v.to_le_bytes().to_vec(), v.is_finite()),
    };
    if !finite && t.bytes().any(|b| b.is_ascii_digit()) {
        return Err(format!("{text} is too large"));
    }
    Ok(bytes)
}

/// The 16-bit float nearest to a value.
fn half_bits(v: f32) -> u16 {
    let sign = (v.to_bits() >> 16 & 0x8000) as u16;
    let a = v.abs();
    if a.is_nan() {
        return sign | 0x7E00;
    }
    if a >= 65520.0 {
        return sign | 0x7C00;
    }
    let exponent = ((a.to_bits() >> 23) as i32 - 127).max(-14);
    // Below 2^-14 there is no leading one; rounding up to 1024 carries into the exponent.
    let steps = (a * 2f32.powi(10 - exponent)).round_ties_even() as u16;
    let base = if steps < 1024 { 0 } else { ((exponent + 14) as u16) << 10 };
    sign | (base + steps)
}

fn enum_value(values: Option<&Vec<(u32, i64)>>, size: usize, old: &[u8], text: &str) -> R<Vec<u8>> {
    let t = text.trim();
    let mut named = values.into_iter().flatten().filter(|(name, _)| names::field(*name) == t || same_hash(*name, t));
    let first = named.clone().next();
    // Two values can have the same name.
    let bytes = |v: i64| v.to_le_bytes()[..size].to_vec();
    if named.any(|(_, v)| bytes(*v) == old) {
        return Ok(old.to_vec());
    }
    match first {
        Some((_, v)) => Ok(bytes(*v)),
        None => integer(t, size, true, true).map_err(|_| format!("\"{text}\" is no value of this field")),
    }
}

/// Whether the text stands for this hash: `hash_…`, or the name in another case than the list has.
fn same_hash(hash: u32, text: &str) -> bool {
    names::parse(text) == hash
}

/// The bits set in a field of flags: the name of each, or `bit` and its number.
pub(super) fn bit_names(bytes: &[u8], name: impl Fn(usize) -> Option<String>) -> String {
    let set = (0..bytes.len() * 8).filter(|bit| bytes[bit / 8] >> (bit % 8) & 1 != 0);
    set.map(|bit| name(bit).unwrap_or_else(|| format!("bit{bit}"))).collect::<Vec<_>>().join(" ")
}

fn flags(values: Option<&Vec<(u32, i64)>>, (size, all): (usize, bool), old: &[u8], text: &str) -> R<Vec<u8>> {
    if values.is_none() && !all {
        return integer(text, size, true, true);
    }
    let bits = 8 * size as i64;
    let listed = || values.into_iter().flatten().filter(|(_, bit)| (0..bits).contains(bit));
    if size > 8 {
        let mut out = vec![0; size];
        for name in text.split_whitespace() {
            let numbered =
                name.strip_prefix("bit").and_then(|n| n.parse::<i64>().ok()).filter(|b| (0..bits).contains(b));
            let named = listed().find(|(n, _)| names::field(*n) == name || same_hash(*n, name)).map(|(_, b)| *b);
            let bit = named.or(numbered).ok_or_else(|| format!("\"{name}\" is not a flag of this field"))?;
            out[bit as usize / 8] |= 1 << (bit % 8);
        }
        return Ok(out);
    }
    let mut raw = [0; 8];
    raw[..size].copy_from_slice(old);
    let before = u64::from_le_bytes(raw);
    let shown = if all { u64::MAX } else { listed().fold(0, |mask, (_, bit)| mask | 1 << bit) };
    let mut set = 0u64;
    for name in text.split(|c: char| c.is_whitespace() || c == ',').filter(|t| !t.is_empty()) {
        let numbered = name.strip_prefix("bit").and_then(|n| n.parse::<i64>().ok()).filter(|b| all && *b < bits);
        let mut named = listed().filter(|(n, _)| names::field(*n) == name || same_hash(*n, name)).map(|(_, b)| *b);
        // Of bits with the same name, the ones that are set.
        let first = named.clone().next();
        let kept: u64 = named.by_ref().filter(|b| before >> b & 1 != 0).fold(0, |m, b| m | 1 << b);
        match (kept, first.or(numbered)) {
            (0, Some(bit)) => set |= 1 << bit,
            (0, None) => return Err(format!("\"{name}\" is not a flag of this field")),
            _ => set |= kept,
        }
    }
    Ok((before & !shown | set).to_le_bytes()[..size].to_vec())
}

/// Characters in a buffer of fixed size.
fn inline_text(code: Code, old: &[u8], text: &str) -> R<Vec<u8>> {
    let short = code == Code::ShortText;
    let room = if short { 15 } else { old.len() };
    let was =
        if short { usize::from(old[15] & 0x7F).min(room) } else { old.iter().position(|b| *b == 0).unwrap_or(room) };
    // A full buffer has no zero at its end; only one that was full may be.
    let most = if short || was == room { room } else { room - 1 };
    if text.len() > most {
        return Err(format!("\"{text}\" takes {} bytes, there is room for {most}", text.len()));
    }
    let mut out = old.to_vec();
    out[..text.len()].copy_from_slice(text.as_bytes());
    if was > text.len() {
        out[text.len()..was].fill(0);
    } else if was < text.len() && text.len() < room {
        out[text.len()] = 0;
    }
    if short {
        out[15] = 0x80 | text.len() as u8;
    }
    Ok(out)
}

/// Characters with their number in front.
fn counted_text(code: Code, old: &[u8], text: &str) -> R<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() + 5);
    if code == Code::CountedText {
        let len = u16::try_from(text.len()).map_err(|_| "a text of more than 65535 bytes".to_owned())?;
        out.extend(len.to_le_bytes());
        out.extend(text.as_bytes());
    } else {
        let zero = old.len() > 4 && old.ends_with(&[0]);
        let len = u32::try_from(text.len() + usize::from(zero)).map_err(|_| "a text that is too long".to_owned())?;
        out.extend(len.to_le_bytes());
        out.extend(text.as_bytes());
        out.extend(zero.then_some(0));
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
