//! Writing RBF files from their edited XML.
//!
//! The XML does not say how a value is stored: an empty string looks like an empty element, text like a string.
//! The original file does, so it is the template: a value is stored as the one of that name in an element of the
//! same name, and names the original does not have there are refused. Before anything is written, the original's
//! own XML must give the original back byte for byte; so nothing the XML does not show can get lost.

use std::collections::BTreeMap;

use roxmltree::Node;

use super::super::line;
use super::*;

fn invalid(msg: impl Into<String>) -> RbfError {
    RbfError::Invalid(msg.into())
}

/// A file as its records, with every byte that is not an index into the names.
struct Raw {
    names: Names,
    root: Element,
}

/// When a record gets a name of its own instead of the index of an earlier one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Names {
    /// Each name once.
    ByName,
    /// Each name once per type of value.
    ByNameAndType,
}

/// The file `original` with the data of `xml`: its own XML ([`to_xml`]) with changes.
pub fn from_xml(original: &[u8], xml: &str) -> Result<Vec<u8>, RbfError> {
    let root = parse(original)?;
    if is_wide(original) {
        return Err(RbfError::NotWritable("GTA VI's files of this kind can only be read"));
    }
    let names = [Names::ByName, Names::ByNameAndType].into_iter().find(|&names| {
        let raw = Raw { names, root: root.clone() };
        write_file(&raw).is_ok_and(|file| file == original)
    });
    let names = names.ok_or(RbfError::NotWritable("it holds something OpenRAGE does not know"))?;
    let template = Raw { names, root };
    let (own, problems, _) = to_xml(original)?;
    if !problems.is_empty() || with_data(&template, &own).ok().as_deref() != Some(original) {
        return Err(RbfError::NotWritable("XML cannot show everything it holds (a name with a colon, say)"));
    }
    let written = with_data(&template, xml)?;
    // Read again: what was written must be readable, and come out the same once more.
    let (again, problems, _) = to_xml(&written)?;
    if !problems.is_empty() || with_data(&template, &again)? != written {
        return Err(invalid("the changed file does not read back as written"));
    }
    Ok(written)
}

fn with_data(template: &Raw, xml: &str) -> Result<Vec<u8>, RbfError> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| invalid(format!("XML: {e}")))?;
    let node = doc.root_element();
    let name = node.tag_name().name();
    if name != template.root.name {
        return Err(invalid(format!("the root element is <{name}>, not <{}>", template.root.name)));
    }
    let mut known = Known::default();
    known.learn(&template.root);
    let root = known.element(node, &template.root, 0)?;
    write_file(&Raw { names: template.names, root })
}

/// The type byte of a value; `None` for element content.
fn kind_of(v: &Value) -> Option<u8> {
    Some(match v {
        Value::Element(_) => TYPE_ELEMENT,
        Value::Uint(..) | Value::Uint64(..) => TYPE_UINT,
        Value::Bool(_, true) => TYPE_TRUE,
        Value::Bool(_, false) => TYPE_FALSE,
        Value::Float(..) | Value::Float64(..) => TYPE_FLOAT,
        Value::Float3(..) => TYPE_FLOAT3,
        Value::Str(..) => TYPE_STRING,
        Value::Bytes(_) => return None,
    })
}

fn name_of(v: &Value) -> &str {
    match v {
        Value::Element(e) => &e.name,
        Value::Uint(n, _) | Value::Uint64(n, _) | Value::Float64(n, _) | Value::Bool(n, _) => n,
        Value::Float(n, _) | Value::Float3(n, _) | Value::Str(n, _) => n,
        Value::Bytes(_) => "",
    }
}

/// The values the original has, by the names of their element and their own.
#[derive(Default)]
struct Known<'a> {
    attributes: BTreeMap<(&'a str, &'a str), Vec<&'a Value>>,
    children: BTreeMap<(&'a str, &'a str), Vec<&'a Value>>,
}

/// Whether two values are stored the same way (true and false are one kind).
fn same_kind(a: &Value, b: &Value) -> bool {
    std::mem::discriminant(a) == std::mem::discriminant(b)
}

impl<'a> Known<'a> {
    fn learn(&mut self, e: &'a Element) {
        for (map, values) in [(&mut self.attributes, &e.attributes), (&mut self.children, &e.children)] {
            for v in values {
                let seen = map.entry((e.name.as_str(), name_of(v))).or_default();
                if !seen.iter().any(|s| same_kind(s, v)) {
                    seen.push(v);
                }
            }
        }
        for child in &e.children {
            if let Value::Element(c) = child {
                self.learn(c);
            }
        }
    }

    /// The element `node` describes; `like` is one of that name in the original.
    fn element(&self, node: Node, like: &Element, depth: usize) -> Result<Element, RbfError> {
        if depth >= MAX_DEPTH {
            return Err(invalid(format!("elements nest more than {MAX_DEPTH} deep")));
        }
        let attributes = node.attributes().map(|a| self.attribute(&like.name, like, a.name(), a.value()));
        let mut out = Element {
            name: like.name.clone(),
            words: like.words,
            attributes: attributes.collect::<Result<_, _>>()?,
            ..Default::default()
        };
        let children: Vec<Node> = node.children().filter(Node::is_element).collect();
        if children.is_empty() {
            out.children.extend(content(node, &out, like)?);
            return Ok(out);
        }
        if node.children().any(|c| c.is_text() && !c.text().unwrap_or_default().trim().is_empty()) {
            return Err(invalid(format!("<{}> holds text next to elements", like.name)));
        }
        for (i, child) in children.iter().enumerate() {
            let name = child.tag_name().name();
            let same_name = |c: &&Node| c.tag_name().name() == name;
            let place = children[..i].iter().filter(same_name).count();
            let total = children.iter().filter(same_name).count();
            let value = self.child(*child, like, (place, total), depth).map_err(|e| match e {
                RbfError::Invalid(e) => invalid(line::at(*child, None, &e)),
                other => other,
            })?;
            out.children.push(value);
        }
        Ok(out)
    }

    /// The value `node` describes, inside an element like `parent`; it is number `place` of `total` children
    /// of its name.
    fn child(
        &self,
        node: Node,
        parent: &Element,
        (place, total): (usize, usize),
        depth: usize,
    ) -> Result<Value, RbfError> {
        let name = node.tag_name().name();
        let fits: Vec<&Value> = self
            .children
            .get(&(parent.name.as_str(), name))
            .ok_or_else(|| invalid(format!("the original file has no <{name}> in <{}>", parent.name)))?
            .iter()
            .copied()
            .filter(|v| fits(node, v))
            .collect();
        // With as many children of that name as before, each is stored as the one in its place was.
        let before: Vec<&Value> = parent.children.iter().filter(|v| name_of(v) == name).collect();
        let in_place = before.get(place).filter(|v| before.len() == total && self::fits(node, v)).copied();
        let like = match (in_place, fits.as_slice()) {
            (Some(v), _) => v,
            (None, [v]) => v,
            (None, []) => return Err(invalid(format!("<{name}> in <{}> is not written the way it was", parent.name))),
            (None, _) => {
                return Err(invalid(format!(
                    "the original stores <{name}> in <{}> in several ways, so it is not clear which one to use",
                    parent.name
                )));
            }
        };
        let value = |n: &str| node.attribute(n).unwrap_or_default();
        let owned = name.to_owned();
        Ok(match like {
            Value::Element(e) => Value::Element(self.element(node, e, depth + 1)?),
            Value::Uint(..) => Value::Uint(owned, uint(value("value"))?),
            Value::Bool(..) => Value::Bool(owned, boolean(value("value"))?),
            Value::Float(..) => Value::Float(owned, float(value("value"))?),
            Value::Float3(..) => Value::Float3(owned, [float(value("x"))?, float(value("y"))?, float(value("z"))?]),
            Value::Str(..) => Value::Str(owned, node.text().unwrap_or_default().to_owned()),
            Value::Uint64(..) | Value::Float64(..) | Value::Bytes(_) => {
                return Err(invalid(format!("<{name}> cannot be written")));
            }
        })
    }

    fn attribute(&self, element: &str, like: &Element, name: &str, text: &str) -> Result<Value, RbfError> {
        let own = like.attributes.iter().find(|v| name_of(v) == name);
        let known = self.attributes.get(&(element, name)).map(Vec::as_slice).unwrap_or_default();
        let old = match (own, known) {
            (Some(v), _) => v,
            (None, [v]) => v,
            (None, []) => return Err(invalid(format!("the original file has no attribute {name} in <{element}>"))),
            (None, _) => return Err(invalid(format!("the original stores {name} of <{element}> in several ways"))),
        };
        let owned = name.to_owned();
        Ok(match old {
            Value::Uint(..) => Value::Uint(owned, uint(text)?),
            Value::Bool(..) => Value::Bool(owned, boolean(text)?),
            Value::Float(..) => Value::Float(owned, float(text)?),
            Value::Str(..) => Value::Str(owned, text.to_owned()),
            _ => return Err(invalid(format!("attribute {name} of <{element}> cannot be written"))),
        })
    }
}

/// Whether `node` can be a value stored like `v`, from how the XML shows it.
fn fits(node: Node, v: &Value) -> bool {
    let attributes: Vec<&str> = node.attributes().map(|a| a.name()).collect();
    let elements = node.children().any(|c| c.is_element());
    let plain = !elements && node.text().is_none_or(|t| t.trim().is_empty());
    let value = node.attribute("value").filter(|_| plain && attributes.len() == 1);
    match v {
        Value::Element(_) => true,
        Value::Uint(..) => value.is_some_and(|t| uint(t).is_ok()),
        Value::Bool(..) => value.is_some_and(|t| boolean(t).is_ok()),
        Value::Float(..) => value.is_some_and(|t| float(t).is_ok()),
        Value::Float3(..) => plain && attributes == ["x", "y", "z"],
        Value::Str(..) => !elements && attributes.is_empty(),
        Value::Uint64(..) | Value::Float64(..) | Value::Bytes(_) => false,
    }
}

fn uint(text: &str) -> Result<u32, RbfError> {
    let t = text.trim();
    let parsed = match t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        Some(hex) => u32::from_str_radix(hex, 16),
        None => t.parse(),
    };
    parsed.map_err(|_| invalid(format!("{text:?} is no whole number from 0 to {}", u32::MAX)))
}

fn boolean(text: &str) -> Result<bool, RbfError> {
    match text.trim().to_ascii_lowercase().as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(invalid(format!("{text:?} is neither True nor False"))),
    }
}

fn float(text: &str) -> Result<f32, RbfError> {
    text.trim().parse().map_err(|_| invalid(format!("{text:?} is no number")))
}

/// The bytes of an element without child elements, as its `content` attribute says; text otherwise.
fn content(node: Node, new: &Element, like: &Element) -> Result<Option<Value>, RbfError> {
    let text = node.text().unwrap_or_default();
    let old = like.children.iter().find_map(|v| if let Value::Bytes(b) = v { Some(b) } else { None });
    let bytes = match new.attribute("content") {
        Some("char_array") => numbers(text, |t| t.parse::<u8>().ok().map(|v| [v]))?,
        Some("short_array") => numbers(text, |t| t.parse::<u16>().ok().map(u16::to_le_bytes))?,
        Some(
            "matrix34" | "matrix44" | "float_array" | "vector2_array" | "vec2v_array" | "vector3_array"
            | "vector4_array",
        ) => numbers(text, |t| t.parse::<f32>().ok().map(f32::to_le_bytes))?,
        Some(other) => return Err(invalid(format!("unexpected content type {other}"))),
        None => {
            // Next to attributes the text is on a line of its own.
            let text = if new.attributes.is_empty() { text } else { text.trim() };
            let ended = old.is_none_or(|b| b.last() == Some(&0));
            let mut bytes = text.as_bytes().to_vec();
            if !bytes.is_empty() && ended {
                bytes.push(0);
            }
            bytes
        }
    };
    if bytes.is_empty() {
        // An element may have content of no bytes, or no content.
        return Ok(old.filter(|b| b.is_empty()).map(|_| Value::Bytes(Vec::new())));
    }
    Ok(Some(Value::Bytes(bytes)))
}

/// The numbers of `text`, separated by commas or white space.
fn numbers<const N: usize>(text: &str, parse: impl Fn(&str) -> Option<[u8; N]>) -> Result<Vec<u8>, RbfError> {
    let mut out = Vec::new();
    for word in text.split(|c: char| c == ',' || c.is_whitespace()).filter(|w| !w.is_empty()) {
        out.extend(parse(word).ok_or_else(|| invalid(format!("{word:?} is no number of this list")))?);
    }
    Ok(out)
}

fn write_file(raw: &Raw) -> Result<Vec<u8>, RbfError> {
    let mut w = Records { out: MAGIC.to_vec(), rule: raw.names, names: Vec::new() };
    w.element(&raw.root)?;
    Ok(w.out)
}

struct Records {
    out: Vec<u8>,
    rule: Names,
    names: Vec<(String, u8)>,
}

impl Records {
    fn head(&mut self, name: &str, kind: u8) -> Result<(), RbfError> {
        let same = |(n, k): &(String, u8)| n == name && (self.rule == Names::ByName || *k == kind);
        let known = self.names.iter().position(same);
        let index = known.unwrap_or(self.names.len());
        if index >= usize::from(INDEX_CONTENT) {
            return Err(invalid("too many different names for one file"));
        }
        self.out.extend([index as u8, kind]);
        if known.is_none() {
            self.names.push((name.to_owned(), kind));
            self.string(name)?;
        }
        Ok(())
    }

    fn string(&mut self, text: &str) -> Result<(), RbfError> {
        let len = u16::try_from(text.len()).map_err(|_| invalid("a text is longer than 65535 bytes"))?;
        self.out.extend(len.to_le_bytes());
        self.out.extend(text.as_bytes());
        Ok(())
    }

    fn element(&mut self, e: &Element) -> Result<(), RbfError> {
        self.head(&e.name, TYPE_ELEMENT)?;
        let count = u16::try_from(e.attributes.len()).map_err(|_| invalid("too many attributes"))?;
        for word in [e.words[0], e.words[1], count] {
            self.out.extend(word.to_le_bytes());
        }
        for v in e.attributes.iter().chain(&e.children) {
            self.value(v)?;
        }
        self.out.extend([INDEX_CLOSE, MARKER_TAIL]);
        Ok(())
    }

    fn value(&mut self, v: &Value) -> Result<(), RbfError> {
        if let Value::Element(e) = v {
            return self.element(e);
        }
        if let Some(kind) = kind_of(v) {
            self.head(name_of(v), kind)?;
        }
        match v {
            Value::Uint(_, v) => self.out.extend(v.to_le_bytes()),
            Value::Float(_, v) => self.out.extend(v.to_le_bytes()),
            Value::Float3(_, v) => v.iter().for_each(|f| self.out.extend(f.to_le_bytes())),
            Value::Str(_, v) => self.string(v)?,
            Value::Bytes(b) => {
                let len = u32::try_from(b.len()).map_err(|_| invalid("too much content"))?;
                self.out.extend([INDEX_CONTENT, MARKER_TAIL]);
                self.out.extend(len.to_le_bytes());
                self.out.extend(b);
            }
            Value::Bool(..) | Value::Element(_) => {}
            Value::Uint64(..) | Value::Float64(..) => return Err(invalid("numbers of GTA VI cannot be written")),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
