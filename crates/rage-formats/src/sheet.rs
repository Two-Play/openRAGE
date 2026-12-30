//! XML of files whose numbers can be changed while everything keeps its place: for formats that hold more than what
//! is known of them. A format [describes](Table::describe) what is in the file as elements, and says for every
//! number that may change where it is stored. All else in the XML is there to be read; an XML that says otherwise
//! than the file is refused. The bytes nobody described stay as they are.

use rage_core::bytes::LeRead;
use rage_resource::{Resource, ResourceError};
use roxmltree::Node;

use crate::world::path_xml::bad;
use crate::xml::{Writer, escape};

/// How a number is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Number {
    F32,
    U8,
    U16,
    I16,
    U32,
    /// 32 bits, shown in hexadecimal.
    Hash,
}

impl Number {
    fn size(self) -> usize {
        match self {
            Self::U8 => 1,
            Self::U16 | Self::I16 => 2,
            Self::F32 | Self::U32 | Self::Hash => 4,
        }
    }

    fn text(self, bytes: &[u8]) -> Option<String> {
        Some(match self {
            Self::F32 => bytes.f32_at(0)?.to_string(),
            Self::U8 => bytes.first()?.to_string(),
            Self::U16 => bytes.u16_at(0)?.to_string(),
            Self::I16 => bytes.u16_at(0)?.cast_signed().to_string(),
            Self::U32 => bytes.u32_at(0)?.to_string(),
            Self::Hash => format!("0x{:08X}", bytes.u32_at(0)?),
        })
    }

    fn list(self, bytes: &[u8]) -> String {
        let words: Vec<String> = bytes.chunks_exact(self.size()).filter_map(|b| self.text(b)).collect();
        words.join(" ")
    }

    /// The bytes of a number as text; `None` if it does not fit.
    fn bytes(self, text: &str) -> Option<Vec<u8>> {
        Some(match self {
            Self::F32 => text.parse::<f32>().ok().filter(|v| v.is_finite())?.to_le_bytes().to_vec(),
            Self::U8 => vec![text.parse().ok()?],
            Self::U16 => text.parse::<u16>().ok()?.to_le_bytes().to_vec(),
            Self::I16 => text.parse::<i16>().ok()?.to_le_bytes().to_vec(),
            Self::U32 => text.parse::<u32>().ok()?.to_le_bytes().to_vec(),
            Self::Hash => {
                let hex = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X"));
                hex.map_or_else(|| text.parse().ok(), |h| u32::from_str_radix(h, 16).ok())?.to_le_bytes().to_vec()
            }
        })
    }

    /// Another number, for checking.
    fn other(self, bytes: &mut [u8]) {
        match (self, bytes.f32_at(0)) {
            (Self::F32, Some(v)) if v.is_finite() => {
                let more = if v + 1.0 == v { v / 2.0 } else { v + 1.0 };
                bytes.copy_from_slice(&more.to_le_bytes());
            }
            // An infinite number, or none.
            (Self::F32, _) => {}
            _ => bytes[0] ^= 1,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Value {
    /// To be read only.
    Fixed(String),
    /// Numbers from `at` on, in the system part, and once more from `copy` on.
    Numbers { at: usize, copy: Option<usize>, count: usize, kind: Number },
}

/// An element: how deep it is, its name and its attributes.
#[derive(Debug, Clone, PartialEq)]
struct Item {
    level: usize,
    name: &'static str,
    values: Vec<(&'static str, Value)>,
}

/// What a file holds, as elements.
pub struct Sheet<'a> {
    data: &'a [u8],
    items: Vec<Item>,
    level: usize,
}

/// Adds the attributes of an element.
pub struct Attributes<'s, 'a> {
    data: &'a [u8],
    item: &'s mut Item,
}

impl Attributes<'_, '_> {
    /// Something to be read only.
    pub fn fixed(&mut self, name: &'static str, value: impl ToString) -> &mut Self {
        self.item.values.push((name, Value::Fixed(value.to_string())));
        self
    }

    /// `count` numbers from the address `at` on, that can be changed.
    pub fn numbers(
        &mut self,
        name: &'static str,
        kind: Number,
        at: u64,
        count: usize,
    ) -> Result<&mut Self, ResourceError> {
        let at = self.place(at, count, kind)?;
        self.item.values.push((name, Value::Numbers { at, copy: None, count, kind }));
        Ok(self)
    }

    /// Numbers from the address `at` on, to be read only.
    pub fn shown(
        &mut self,
        name: &'static str,
        kind: Number,
        at: u64,
        count: usize,
    ) -> Result<&mut Self, ResourceError> {
        let at = self.place(at, count, kind)?;
        self.item.values.push((name, Value::Fixed(kind.list(&self.data[at..at + count * kind.size()]))));
        Ok(self)
    }

    /// Numbers the file holds twice, which change together.
    pub fn twins(
        &mut self,
        name: &'static str,
        kind: Number,
        [at, copy]: [u64; 2],
        count: usize,
    ) -> Result<&mut Self, ResourceError> {
        let (at, copy) = (self.place(at, count, kind)?, self.place(copy, count, kind)?);
        let len = count * kind.size();
        if self.data[at..at + len] != self.data[copy..copy + len] {
            return Err(bad(format!("the two copies of {name} differ")));
        }
        self.item.values.push((name, Value::Numbers { at, copy: Some(copy), count, kind }));
        Ok(self)
    }

    /// Where in the data `count` numbers from an address on are.
    fn place(&self, at: u64, count: usize, kind: Number) -> Result<usize, ResourceError> {
        let start = usize::try_from(at.wrapping_sub(Resource::ROOT)).map_err(|_| ResourceError::BadPointer(at))?;
        let end = count.checked_mul(kind.size()).and_then(|len| start.checked_add(len));
        if end.is_none_or(|end| end > self.data.len()) { Err(ResourceError::BadPointer(at)) } else { Ok(start) }
    }

    pub fn number(&mut self, name: &'static str, kind: Number, at: u64) -> Result<&mut Self, ResourceError> {
        self.numbers(name, kind, at, 1)
    }

    pub fn float(&mut self, name: &'static str, at: u64) -> Result<&mut Self, ResourceError> {
        self.numbers(name, Number::F32, at, 1)
    }
}

impl<'a> Sheet<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, items: Vec::new(), level: 0 }
    }

    /// The bytes of the file, from its start.
    pub fn data(&self) -> &'a [u8] {
        self.data
    }

    /// An element in the one that is open.
    pub fn item(&mut self, name: &'static str) -> Attributes<'_, 'a> {
        let at = self.items.len();
        self.items.push(Item { level: self.level, name, values: Vec::new() });
        Attributes { data: self.data, item: &mut self.items[at] }
    }

    /// Puts all that `inside` adds into the element added last.
    pub fn inside<T>(&mut self, inside: impl FnOnce(&mut Self) -> T) -> T {
        self.enter();
        let out = inside(self);
        self.leave();
        out
    }

    /// Everything from here on is in the element added last, until [`Self::leave`].
    pub fn enter(&mut self) {
        self.level += 1;
    }

    pub fn leave(&mut self) {
        self.level -= 1;
    }

    fn text(&self, value: &Value) -> String {
        match value {
            Value::Fixed(text) => text.clone(),
            Value::Numbers { at, count, kind, .. } => kind.list(&self.data[*at..at + count * kind.size()]),
        }
    }

    fn to_xml(&self) -> String {
        let mut w = Writer::with_limit(usize::MAX);
        let mut open: Vec<&Item> = Vec::new();
        for (i, item) in self.items.iter().enumerate() {
            while open.last().is_some_and(|o| o.level >= item.level) {
                open.pop().inspect(|o| w.close(o.level, o.name));
            }
            let mut tag = item.name.to_owned();
            for (name, value) in &item.values {
                tag += &format!(" {name}=\"{}\"", escape(&self.text(value)));
            }
            if self.items.get(i + 1).is_some_and(|next| next.level > item.level) {
                w.open(item.level, &tag);
                open.push(item);
            } else {
                w.empty(item.level, &tag);
            }
        }
        open.iter().rev().for_each(|o| w.close(o.level, o.name));
        w.finish().0
    }

    /// The data with the numbers of `xml`.
    fn edited(&self, xml: &str) -> Result<Vec<u8>, ResourceError> {
        let doc = crate::forms::parse(xml)?;
        let mut out = self.data.to_vec();
        let mut nodes = Vec::new();
        elements(doc.root_element(), 0, &mut nodes);
        for (i, (level, node)) in nodes.iter().enumerate() {
            match self.items.get(i).filter(|item| item.level == *level && node.has_tag_name(item.name)) {
                Some(item) => self.edit_item(item, *node, &mut out)?,
                None => return Err(error(*node, "is not in the file: no element can be added, moved or removed")),
            }
        }
        match self.items.get(nodes.len()) {
            Some(item) => Err(bad(format!("<{}> is missing: no element can be removed", item.name))),
            None => Ok(out),
        }
    }

    fn edit_item(&self, item: &Item, node: Node, out: &mut [u8]) -> Result<(), ResourceError> {
        if let Some(other) = node.attributes().find(|a| !item.values.iter().any(|v| v.0 == a.name())) {
            return Err(error(node, &format!("has no {}", other.name())));
        }
        for (name, value) in &item.values {
            let new = node.attribute(*name).ok_or_else(|| error(node, &format!("needs its {name}")))?;
            let old = self.text(value);
            if new == old || new.split_whitespace().eq(old.split_whitespace()) {
                continue;
            }
            let Value::Numbers { at, copy, count, kind } = value else {
                return Err(error(node, &format!("has another {name} than the file, which cannot be changed")));
            };
            for at in [Some(at), copy.as_ref()].into_iter().flatten() {
                write_numbers(&mut out[*at..at + count * kind.size()], *kind, (&old, new))
                    .ok_or_else(|| error(node, &format!("needs {count} number(s) that fit as {name}")))?;
            }
        }
        Ok(())
    }
}

/// Writes the numbers that differ between two texts; what is no finite number can stay.
fn write_numbers(out: &mut [u8], kind: Number, (old, new): (&str, &str)) -> Option<()> {
    let (old, new): (Vec<&str>, Vec<&str>) = (old.split_whitespace().collect(), new.split_whitespace().collect());
    if old.len() != new.len() {
        return None;
    }
    for (slot, (old, new)) in out.chunks_exact_mut(kind.size()).zip(old.into_iter().zip(new)) {
        if old != new {
            slot.copy_from_slice(&kind.bytes(new)?);
        }
    }
    Some(())
}

fn error(node: Node, why: &str) -> ResourceError {
    let line = node.document().text_pos_at(node.range().start).row;
    bad(format!("line {line}: <{}> {why}", node.tag_name().name()))
}

/// The element and all in it, in the order of the text, with how deep they are.
fn elements<'a, 'i>(node: Node<'a, 'i>, level: usize, out: &mut Vec<(usize, Node<'a, 'i>)>) {
    out.push((level, node));
    node.children().filter(Node::is_element).for_each(|c| elements(c, level + 1, out));
}

/// A format shown this way.
pub trait Table {
    /// The root element of the XML.
    const ELEMENT: &'static str;

    /// Adds the root element with all that is in the file; gives how much that is. Numbers that can be changed must
    /// not say how to read the rest.
    fn describe<'a>(res: &'a Resource, sheet: &mut Sheet<'a>) -> Result<usize, ResourceError>;
}

fn sheet<T: Table>(res: &Resource) -> Result<(Sheet<'_>, usize), ResourceError> {
    let mut sheet = Sheet::new(&res.system);
    let count = T::describe(res, &mut sheet)?;
    Ok((sheet, count))
}

pub(crate) fn show<T: Table>(res: &Resource) -> Result<(String, usize), ResourceError> {
    let (sheet, count) = sheet::<T>(res)?;
    Ok((sheet.to_xml(), count))
}

/// The file with the numbers of `xml`; `None` if it is the same.
pub(crate) fn edit<T: Table>(res: &Resource, xml: &str) -> Result<Option<Resource>, ResourceError> {
    let system = sheet::<T>(res)?.0.edited(xml)?;
    Ok((system != res.system).then(|| Resource { system, version: res.version, graphics: res.graphics.clone() }))
}

/// The resource of a sheet with every number changed.
fn all_changed(sheet: &Sheet, res: &Resource) -> Resource {
    let mut other = res.clone();
    for (_, value) in sheet.items.iter().flat_map(|i| &i.values) {
        if let Value::Numbers { at, copy, count, kind } = value {
            for at in [Some(at), copy.as_ref()].into_iter().flatten() {
                other.system[*at..at + count * kind.size()].chunks_exact_mut(kind.size()).for_each(|b| kind.other(b));
            }
        }
    }
    other
}

/// Checks a file: its own XML must change nothing, and the XML of the file with every number changed must give just
/// that file, and back.
pub(crate) fn check<T: Table>(res: &Resource) -> Result<usize, ResourceError> {
    let (sheet, count) = sheet::<T>(res)?;
    let xml = sheet.to_xml();
    if sheet.edited(&xml)? != res.system {
        return Err(bad("the unchanged XML changes something"));
    }
    let other = all_changed(&sheet, res);
    let there = edit::<T>(res, &show::<T>(&other)?.0)?.unwrap_or_else(|| res.clone());
    let back = edit::<T>(&there, &xml)?.unwrap_or_else(|| there.clone());
    if there.system != other.system || back.system != res.system {
        return Err(bad("changed numbers do not read back as written"));
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A count, then that many floats and a hash.
    struct List;

    impl Table for List {
        const ELEMENT: &'static str = "List";

        fn describe<'a>(res: &'a Resource, sheet: &mut Sheet<'a>) -> Result<usize, ResourceError> {
            let count = res.u32(Resource::ROOT)?;
            sheet.item("List").fixed("count", count);
            sheet.inside(|sheet| {
                for i in 0..u64::from(count) {
                    let at = Resource::ROOT + 4 + i * 8;
                    sheet.item("Entry").float("value", at)?.number("hash", Number::Hash, at + 4)?;
                    sheet.inside(|sheet| {
                        sheet
                            .item("Raw")
                            .numbers("bytes", Number::U8, at + 4, 0)
                            .map(|a| a.fixed("name", "a<\"b\""))
                            .map(|_| ())
                    })?;
                }
                Ok(count as usize)
            })
        }
    }

    fn file(values: &[f32]) -> Resource {
        let mut system = (values.len() as u32).to_le_bytes().to_vec();
        for v in values {
            system.extend(v.to_le_bytes());
            system.extend(0xAB_u32.to_le_bytes());
        }
        // Something the description does not say.
        system.push(9);
        Resource { version: 1, system, graphics: vec![1] }
    }

    #[test]
    fn numbers_change_and_all_else_stays() {
        let res = file(&[1.5, f32::NAN, f32::MAX]);
        assert_eq!(check::<List>(&res).unwrap(), 3);
        let (xml, _) = show::<List>(&res).unwrap();
        assert!(edit::<List>(&res, &xml).unwrap().is_none());
        let new = edit::<List>(&res, &xml.replace("1.5", " -2 ").replacen("0x000000AB", "7", 1)).unwrap().unwrap();
        let mut want = res.system.clone();
        want[4..8].copy_from_slice(&(-2.0f32).to_le_bytes());
        want[8] = 7;
        assert_eq!((new.system, new.graphics), (want, vec![1]));
    }

    #[test]
    fn another_structure_is_refused() {
        let res = file(&[1.5, 2.5]);
        let (xml, _) = show::<List>(&res).unwrap();
        let entry =
            &xml[xml.find("  <Entry").unwrap_or_else(|| xml.find(" <Entry").unwrap())..xml.rfind(" <Entry").unwrap()];
        for (old, new) in [
            ("count=\"2\"", "count=\"3\""),
            ("1.5", "x"),
            ("1.5", "1 2"),
            ("1.5", "inf"),
            ("0x000000AB", "0x1000000AB"),
            ("value=", "valeu="),
            (" value=\"1.5\"", ""),
            ("<Entry", "<Entry more=\"1\""),
            (entry, ""),
            (entry, &entry.repeat(2)),
            ("</List>", "<Entry/></List>"),
        ] {
            assert!(xml.contains(old), "{old} in {xml}");
            assert!(edit::<List>(&res, &xml.replacen(old, new, 1)).is_err(), "{old} -> {new}");
        }
    }

    /// A number twice.
    struct Twins;

    impl Table for Twins {
        const ELEMENT: &'static str = "Twins";

        fn describe<'a>(_: &'a Resource, sheet: &mut Sheet<'a>) -> Result<usize, ResourceError> {
            sheet.item("Twins").twins("a", Number::I16, [Resource::ROOT, Resource::ROOT + 4], 1).map(|_| 1)
        }
    }

    #[test]
    fn copies_change_together() {
        let mut res = Resource { version: 1, system: vec![1, 0, 7, 7, 1, 0], graphics: Vec::new() };
        assert_eq!(check::<Twins>(&res).unwrap(), 1);
        let new = edit::<Twins>(&res, "<Twins a=\"-2\"/>").unwrap().unwrap();
        assert_eq!(new.system, [0xFE, 0xFF, 7, 7, 0xFE, 0xFF]);
        res.system[4] = 2;
        assert!(show::<Twins>(&res).is_err());
    }

    #[test]
    fn lists_past_the_end_are_refused() {
        let mut res = file(&[1.0]);
        res.system[0] = 200;
        assert!(show::<List>(&res).is_err());
    }
}
