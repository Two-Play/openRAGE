//! Changed HTML put back into a page.

use roxmltree::{Document, NodeType};

use super::*;

/// The page `html` stands for as a file (`flags` are those of its RSC5 header); `None` if it changes nothing.
pub fn from_html(res: &Resource, flags: u32, html: &str) -> Result<Option<Vec<u8>>, ResourceError> {
    let old = parse(res)?;
    let doc = Document::parse(html).map_err(|e| bad(format!("the page is not well-formed: {e}")))?;
    let mut new = old.clone();
    if let Some(title) = doc.root_element().attribute("title") {
        new.title = Some(title.to_owned());
    } else if old.title.is_some() {
        return Err(bad("the page needs its title"));
    }
    apply(&mut new.root, doc.root_element(), &Style::page(), true).map_err(|(at, what)| {
        let line = doc.text_pos_at(at).row;
        bad(format!("line {line}: {what}"))
    })?;
    if new == old {
        return Ok(None);
    }
    let file = write(res, flags, &old, &new)?;
    if parse(&Resource::from_rsc5(&file)?)? != new {
        return Err(bad("the written page does not read back the same"));
    }
    Ok(Some(file))
}

/// Where in the HTML something does not fit, and what.
type Wrong = (usize, String);

enum Child<'a, 'i> {
    Element(roxmltree::Node<'a, 'i>),
    /// Where it starts, and the text.
    Text(usize, String),
}

/// The elements and texts in `node`, without the space of the layout.
fn children<'a, 'i>(node: roxmltree::Node<'a, 'i>) -> Result<Vec<Child<'a, 'i>>, Wrong> {
    let mut out = Vec::new();
    for child in node.children() {
        match child.node_type() {
            NodeType::Element => out.push(Child::Element(child)),
            NodeType::Text => {
                // The source: what is written as `&#32;` is part of the text, other space at the ends is not.
                let source = child.document().input_text()[child.range()].trim_ascii_start();
                let at = child.range().end - source.len();
                let source = source.trim_ascii_end();
                if !source.is_empty() {
                    out.push(Child::Text(at, unescape(source).map_err(|what| (at, what))?));
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

/// The text `source` stands for; a line break in it is a space.
fn unescape(source: &str) -> Result<String, String> {
    let lines: Vec<&str> = source.lines().map(str::trim_ascii).filter(|l| !l.is_empty()).collect();
    let joined = lines.join(" ");
    let mut parts = joined.split('&');
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let (name, rest) = part.split_once(';').ok_or("an & that is not written as &amp;")?;
        let code = |digits: &str, radix| u32::from_str_radix(digits, radix).ok().and_then(char::from_u32);
        let c = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => name.strip_prefix('#').and_then(|n| match n.strip_prefix('x') {
                Some(hex) => code(hex, 16),
                None => code(n, 10),
            }),
        };
        out.push(c.ok_or_else(|| format!("&{name}; is not known"))?);
        out.push_str(rest);
    }
    Ok(out)
}

/// Takes texts and values of `element` into `node`.
fn apply(node: &mut Node, element: roxmltree::Node, parent: &Style, is_root: bool) -> Result<(), Wrong> {
    let at = element.range().start;
    let wrong = |what: String| (at, what);
    let Content::Element { tag, attribute } = &mut node.content else {
        return Err(wrong("there has to be a text".into()));
    };
    let name = tag_name(*tag);
    if element.tag_name().name() != name {
        let found = element.tag_name().name();
        return Err(wrong(format!("there has to be <{name}>, not <{found}>: tags cannot be added, removed or moved")));
    }
    let mut style = Style::usual(node.kind, *tag, parent);
    let mut value = None;
    for a in element.attributes() {
        match a.name() {
            "style" => style.set_css(a.value()).map_err(wrong)?,
            "title" if is_root => {}
            n if n == attribute_name(*tag) => value = Some(a.value().to_owned()),
            n if style.set_attribute(n, a.value()).map_err(wrong)? => {}
            n => return Err(wrong(format!("<{name}> has no {n} in the game's pages"))),
        }
    }
    if value.is_some() != attribute.is_some() {
        let what = if value.is_some() { "cannot get" } else { "needs" };
        return Err(wrong(format!("this <{name}> {what} a {}", attribute_name(*tag))));
    }
    *attribute = value;
    if !style.same_picture(&node.style) {
        return Err(wrong("the background picture cannot be changed here".into()));
    }
    node.style = style.normal();
    let found = children(element)?;
    if found.len() != node.children.len() {
        let (is, was) = (found.len(), node.children.len());
        return Err(wrong(format!("<{name}> has {is} texts and tags in it, not {was}: none can be added or removed")));
    }
    for (child, found) in node.children.iter_mut().zip(found) {
        match (&mut child.content, found) {
            (Content::Text(text), Child::Text(at, new)) => {
                encode(&new).map_err(|what| (at, what))?;
                *text = new;
                child.style = Style::usual(child.kind, 0, &node.style);
            }
            (Content::Text(_), Child::Element(e)) => return Err((e.range().start, "there has to be a text".into())),
            (Content::Element { tag, .. }, Child::Text(at, _)) => {
                return Err((at, format!("there has to be <{}>, not a text", tag_name(*tag))));
            }
            (_, Child::Element(e)) => apply(child, e, &node.style, false)?,
        }
    }
    Ok(())
}

fn write(res: &Resource, flags: u32, old: &Page, new: &Page) -> Result<Vec<u8>, ResourceError> {
    let mut e = Rsc5Editor::new(res, flags)?;
    if let Some(title) = new.title.as_ref().filter(|t| Some(*t) != old.title.as_ref()) {
        write_text(&mut e, TITLE, old.title.as_deref(), title)?;
    }
    write_node(&mut e, &old.root, &new.root)?;
    e.build()
}

fn write_node(e: &mut Rsc5Editor, old: &Node, new: &Node) -> Result<(), ResourceError> {
    match (&old.content, &new.content) {
        (Content::Text(before), Content::Text(after)) if before != after => {
            write_text(e, old.at + CONTENT, Some(before), after)?;
        }
        (Content::Element { attribute: before, .. }, Content::Element { attribute: Some(after), .. })
            if before.as_ref() != Some(after) =>
        {
            let len = write_text(e, old.at + ATTRIBUTE, before.as_deref(), after)?;
            let grown = before.as_ref().is_none_or(|b| b.chars().count() < len);
            e.resource.bytes_mut(old.at + ATTRIBUTE + 4, 2)?.copy_from_slice(&word(len)?);
            if grown {
                e.resource.bytes_mut(old.at + ATTRIBUTE + 6, 2)?.copy_from_slice(&word(len + 1)?);
            }
        }
        _ => {}
    }
    new.style.write(&mut e.resource, old.at, old.kind, &old.style)?;
    old.children.iter().zip(&new.children).try_for_each(|(o, n)| write_node(e, o, n))
}

fn word(value: usize) -> Result<[u8; 2], ResourceError> {
    u16::try_from(value).map(u16::to_le_bytes).map_err(|_| bad("a text is too long"))
}

/// Writes a text with a zero at its end where the pointer at `at` leads, or to a new place if it is longer than the
/// one there; gives its length.
fn write_text(e: &mut Rsc5Editor, at: u64, old: Option<&str>, new: &str) -> Result<usize, ResourceError> {
    let mut bytes = encode(new).map_err(bad)?;
    let len = bytes.len();
    bytes.push(0);
    if old.is_some_and(|o| o.chars().count() >= len) {
        let place = u64::from(e.resource.u32(at)?);
        e.resource.bytes_mut(place, bytes.len())?.copy_from_slice(&bytes);
    } else {
        let block = e.add_system(bytes);
        e.point(At::Kept(at), block);
    }
    Ok(len)
}
