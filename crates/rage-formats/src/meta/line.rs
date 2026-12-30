//! The line of the XML in the messages about it, in front of them: `line 12: position: "a" is not a number`.

use roxmltree::Node;

/// The message `e` about `node` (or something in it) with the line, behind the name of the `step` that leads to it
/// if there is one. A message that has a line keeps it: it is that of the innermost element.
pub(super) fn at(node: Node<'_, '_>, step: Option<&str>, e: &str) -> String {
    let (line, e) = split(e).unwrap_or_else(|| (node.document().text_pos_at(node.range().start).row, e));
    match step {
        Some(step) => format!("line {line}: {step}: {e}"),
        None => format!("line {line}: {e}"),
    }
}

/// The message without its line, for one about another XML than the one the user has.
pub(super) fn without(e: &str) -> &str {
    split(e).map_or(e, |(_, e)| e)
}

/// The line a message starts with, and the rest of it.
fn split(e: &str) -> Option<(u32, &str)> {
    let (line, rest) = e.strip_prefix("line ")?.split_once(": ")?;
    Some((line.parse().ok()?, rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_has_the_line_of_the_innermost_element_in_front() {
        let doc = roxmltree::Document::parse("<a>\n <b>\n  <c/></b></a>").unwrap();
        let find = |name| doc.descendants().find(|n| n.has_tag_name(name)).unwrap();
        let inner = at(find("c"), Some("c"), "is wrong");
        assert_eq!(inner, "line 3: c: is wrong");
        assert_eq!(at(find("b"), Some("b"), &inner), "line 3: b: c: is wrong");
        assert_eq!(at(find("b"), None, "is wrong"), "line 2: is wrong");
        assert_eq!(without(&inner), "c: is wrong");
        assert_eq!(without("line up: wrong"), "line up: wrong");
    }
}
