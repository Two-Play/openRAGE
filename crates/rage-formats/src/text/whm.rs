//! GTA IV web pages (`.whm`): the pages of the in-game internet, HTML the game's tools have already parsed. An RSC5
//! resource of type 1. Read as HTML, and changed HTML is put back into the file.
//!
//! * page: `0x00` root node, `0x04` body, `0x08` title, `0x0C` dictionary of the page's pictures (as in a `.wtd`),
//!   `0x20` table of style classes (not shown);
//! * node: `0x04` kind (0 element, 1 text, 2 table, 3 row or cell), `0x08` parent, `0x0C` children (pointer list with
//!   u16 count), then the finished style of the node (see [`style`]);
//! * from `0xD8` for a text its characters (Windows-1252, zero at the end), for all others the tag, and at `0xE0` the
//!   one attribute that is kept, for `a` the link and for `img` the picture (pointer, u16 length, u16 room).
//!
//! The style in the file is complete for every node. In the HTML only what differs from the usual, or for inherited
//! values from the parent, is written, so it means the same in a browser. Going back, the values of every node are
//! worked out like that again, and those that are not the ones in the file are written over them.

use std::fmt::Write;

use rage_resource::rsc5::{At, Rsc5Editor};
use rage_resource::{Resource, ResourceError};

mod read;
mod style;
#[cfg(test)]
mod tests;

pub use read::from_html;
use style::Style;

/// The RSC5 resource type (the same number stands for other files too).
pub const TYPE_PAGE: u32 = 1;

const SYSTEM_BASE: u64 = Resource::ROOT;
const KIND_TEXT: u32 = 1;
const TITLE: u64 = SYSTEM_BASE + 0x08;
/// Of a text its characters, of other nodes the tag.
const CONTENT: u64 = 0xD8;
const ATTRIBUTE: u64 = 0xE0;
const MAX_DEPTH: usize = 200;
const MAX_NODES: usize = 200_000;

/// Those the game's pages use, but for 40, whose name is not known.
const TAGS: [(u32, &str); 21] = [
    (0, "html"),
    (1, "title"),
    (2, "a"),
    (3, "body"),
    (5, "br"),
    (6, "center"),
    (11, "div"),
    (13, "em"),
    (14, "head"),
    (21, "img"),
    (24, "li"),
    (25, "link"),
    (27, "ol"),
    (28, "p"),
    (30, "span"),
    (31, "strong"),
    (32, "style"),
    (33, "table"),
    (34, "tr"),
    (35, "th"),
    (36, "td"),
];
/// Places the game fills in itself: with a text of its text tables, and with what a script gives.
const GAME_TEXT: u32 = 38;
const SCRIPT_TEXT: u32 = 39;

fn bad(msg: impl Into<String>) -> ResourceError {
    ResourceError::Format(msg.into())
}

fn tag_name(tag: u32) -> String {
    match tag {
        GAME_TEXT => "game-text".to_owned(),
        SCRIPT_TEXT => "script-text".to_owned(),
        _ => TAGS.iter().find(|(t, _)| *t == tag).map_or_else(|| format!("tag-{tag}"), |(_, n)| (*n).to_owned()),
    }
}

/// What the attribute of a tag is called.
fn attribute_name(tag: u32) -> &'static str {
    match tag {
        2 => "href",
        21 => "src",
        GAME_TEXT | SCRIPT_TEXT => "name",
        _ => "value",
    }
}

/// Characters of Windows-1252 from 0x80; the five that are not used stand for themselves.
const UPPER: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’',
    '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

fn decode(bytes: &[u8]) -> String {
    let one = |b: &u8| match b {
        0x80..=0x9F => UPPER[usize::from(b - 0x80)],
        _ => char::from(*b),
    };
    bytes.iter().map(one).collect()
}

fn encode(text: &str) -> Result<Vec<u8>, String> {
    let one = |c: char| match UPPER.iter().position(|u| *u == c) {
        Some(i) => Ok(0x80 + i as u8),
        None => match u8::try_from(u32::from(c)) {
            Ok(b) if b != 0 && !(0x80..=0x9F).contains(&b) => Ok(b),
            _ => Err(format!("the game's pages have no character {c:?}")),
        },
    };
    text.chars().map(one).collect()
}

/// A node of a page.
#[derive(Debug, Clone, PartialEq)]
struct Node {
    /// Where it is.
    at: u64,
    kind: u32,
    content: Content,
    style: Style,
    children: Vec<Node>,
}

#[derive(Debug, Clone, PartialEq)]
enum Content {
    Text(String),
    Element { tag: u32, attribute: Option<String> },
}

/// A page, as far as it is shown.
#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    title: Option<String>,
    root: Node,
}

fn string(res: &Resource, pointer: u64) -> Result<String, ResourceError> {
    let memory = &res.system;
    let start = pointer.checked_sub(SYSTEM_BASE).and_then(|a| memory.get(a as usize..));
    let start = start.ok_or_else(|| bad("a text lies outside of the file"))?;
    let end = start.iter().position(|b| *b == 0).ok_or_else(|| bad("a text has no end"))?;
    Ok(decode(&start[..end]))
}

fn attribute(res: &Resource, node: u64) -> Result<Option<String>, ResourceError> {
    let (pointer, len, room) = (res.u32(node + ATTRIBUTE)?, res.u16(node + ATTRIBUTE + 4)?, res.u16(node + 0xE6)?);
    if pointer == 0 {
        return Ok(None);
    }
    let bytes = res.bytes(u64::from(pointer), usize::from(len))?;
    if room <= len || bytes.contains(&0) {
        return Err(bad("an attribute is not a text"));
    }
    Ok(Some(decode(bytes)))
}

fn read_node(res: &Resource, at: u64, parent: u64, depth: usize, left: &mut usize) -> Result<Node, ResourceError> {
    *left = left.checked_sub(1).ok_or_else(|| bad("the page has too many nodes"))?;
    if depth > MAX_DEPTH || u64::from(res.u32(at + 0x08)?) != parent {
        return Err(bad("the nodes of the page are not a tree"));
    }
    let kind = res.u32(at + 0x04)?;
    let content = match kind {
        KIND_TEXT => Content::Text(string(res, res.u32(at + CONTENT)?.into())?),
        0 | 2 | 3 => Content::Element { tag: res.u32(at + CONTENT)?, attribute: attribute(res, at)? },
        _ => return Err(bad(format!("a node of the unknown kind {kind}"))),
    };
    let (list, count) = (u64::from(res.u32(at + 0x0C)?), u64::from(res.u16(at + 0x10)?));
    if kind == KIND_TEXT && count > 0 {
        return Err(bad("a text with nodes inside"));
    }
    let children = (0..count)
        .map(|i| read_node(res, res.u32(list + i * 4)?.into(), at, depth + 1, left))
        .collect::<Result<_, _>>()?;
    Ok(Node { at, kind, content, style: Style::read(res, at)?, children })
}

/// Reads a page.
pub fn parse(res: &Resource) -> Result<Page, ResourceError> {
    let root = u64::from(res.u32(SYSTEM_BASE)?);
    let title = match res.u32(TITLE)? {
        0 => None,
        p => Some(string(res, p.into())?),
    };
    Ok(Page { title, root: read_node(res, root, 0, 0, &mut { MAX_NODES })? })
}

const HEADER: &str = "\
<!-- A web page of GTA IV (.whm), which the game keeps in a form of its own.
     Texts, links, pictures' names, colours and sizes can be changed; tags cannot be added, removed or moved.
     Spaces at the start and end of a text are written as &#32;, others there do not count; an empty text is one &#32;.
     game-text and script-text are filled in by the game. -->
";

/// `text` with the characters that mean something in HTML written out.
fn escape(text: &str) -> String {
    let last = text.chars().count().saturating_sub(1);
    let mut out = String::with_capacity(text.len());
    for (i, c) in text.chars().enumerate() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // Space at the ends would be lost among that of the layout; other control characters are not XML.
            c if (c.is_whitespace() && (i == 0 || i == last)) || c.is_control() => {
                let _ = write!(out, "&#{};", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out
}

impl Page {
    /// Its nodes.
    pub fn len(&self) -> usize {
        fn count(n: &Node) -> usize {
            1 + n.children.iter().map(count).sum::<usize>()
        }
        count(&self.root)
    }

    pub fn is_empty(&self) -> bool {
        self.root.children.is_empty()
    }

    /// The page as HTML that is also XML ([`from_html`] reads it).
    pub fn to_html(&self) -> String {
        let mut out = String::from(HEADER);
        let title = self.title.as_ref().map(|t| ("title", t.as_str()));
        push_node(&mut out, &self.root, &Style::page(), title, 0);
        out
    }
}

fn push_node(out: &mut String, node: &Node, parent: &Style, title: Option<(&str, &str)>, depth: usize) {
    let indent = "  ".repeat(depth.min(20));
    // Writing to a string does not fail.
    let tag = match &node.content {
        Content::Text(text) => {
            let _ = writeln!(out, "{indent}{}", escape(text));
            return;
        }
        Content::Element { tag, .. } => *tag,
    };
    let name = tag_name(tag);
    let _ = write!(out, "{indent}<{name}");
    if let Content::Element { attribute: Some(value), .. } = &node.content {
        let _ = write!(out, " {}=\"{}\"", attribute_name(tag), escape(value));
    }
    if let Some((name, value)) = title {
        let _ = write!(out, " {name}=\"{}\"", escape(value));
    }
    node.style.push(out, &Style::usual(node.kind, tag, parent));
    if matches!(name.as_str(), "br" | "img" | "link") && node.children.is_empty() {
        out.push_str("/>\n");
        return;
    }
    out.push('>');
    if !node.children.is_empty() {
        out.push('\n');
        node.children.iter().for_each(|c| push_node(out, c, &node.style, None, depth + 1));
        out.push_str(&indent);
    }
    let _ = writeln!(out, "</{name}>");
}
