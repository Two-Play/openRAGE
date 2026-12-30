//! Where a text that is to be XML is none, for an editor that points at the place: line, column and what is wrong
//! there. What a file's format refuses in well-formed XML says its writer, most of them with the line
//! ([`line_named`]).

use std::fmt;

use roxmltree::{Document, Error, ParsingOptions};

/// What is wrong with a text that is no XML.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// The element of this name is not closed before the text ends.
    Open(String),
    /// `</found>` where `</expected>`, opened on line `opened`, has to come first.
    WrongEnd { found: String, expected: String, opened: u32 },
    /// Anything else, as the parser says it.
    Other(String),
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Open(name) => write!(f, "<{name}> is not closed"),
            Self::WrongEnd { found, expected, opened } => {
                write!(f, "</{found}> closes nothing here; <{expected}> of line {opened} is still open")
            }
            Self::Other(what) => f.write_str(what),
        }
    }
}

/// A place in a text (both counted from 1, the column in characters) and what is wrong there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault {
    pub line: u32,
    pub column: u32,
    pub problem: Problem,
}

/// The first thing that keeps `text` from being XML, if anything does.
pub fn fault(text: &str) -> Option<Fault> {
    let options = ParsingOptions { allow_dtd: true, nodes_limit: u32::MAX, ..Default::default() };
    let error = Document::parse_with_options(text, options).err()?;
    let place = error.pos();
    let (line, column, problem) = match &error {
        Error::UnclosedRootNode => match open_elements(text).pop() {
            Some((name, at)) => {
                let (line, column) = place_of(text, at);
                (line, column, Problem::Open(name.to_owned()))
            }
            None => (place.row, place.col, Problem::Other(error.to_string())),
        },
        Error::UnexpectedCloseTag(expected, found, _) => {
            let before = &text[..offset(text, place.row, place.col)];
            let opened = open_elements(before).pop().map_or(place.row, |(_, at)| place_of(text, at).0);
            let (found, expected) = (found.clone(), expected.clone());
            (place.row, place.col, Problem::WrongEnd { found, expected, opened })
        }
        // The parser gives no place for it: something at the end began and does not end.
        Error::UnexpectedEndOfStream => {
            let (line, column) = place_of(text, text.rfind('<').unwrap_or(text.len()));
            (line, column, Problem::Other(error.to_string()))
        }
        // (The parser's text names the place too.)
        _ => (place.row, place.col, Problem::Other(error.to_string().replace(&format!(" at {place}"), ""))),
    };
    Some(Fault { line, column, problem })
}

/// The elements of `text` that are open at its end, outermost first: their names and where they start. The text is
/// XML as far as it goes, except that its end may be missing.
fn open_elements(text: &str) -> Vec<(&str, usize)> {
    let mut open = Vec::new();
    let mut at = 0;
    while let Some(start) = text[at..].find('<').map(|i| at + i) {
        let rest = &text[start..];
        let past = |end: &str| rest.find(end).map(|i| i + end.len());
        let len = if rest.starts_with("<!--") {
            past("-->")
        } else if rest.starts_with("<![CDATA[") {
            past("]]>")
        } else if rest.starts_with("<?") {
            past("?>")
        } else if rest.starts_with("<!") {
            // A document type, with its own declarations in brackets.
            let brackets = rest.find('[').filter(|i| rest.find('>').is_some_and(|end| *i < end));
            if brackets.is_some() { past("]>") } else { past(">") }
        } else {
            tag_len(rest)
        };
        let Some(len) = len else { break };
        let tag = &rest[..len];
        if tag.starts_with("</") {
            open.pop();
        } else if !tag.starts_with("<!") && !tag.starts_with("<?") && !tag.ends_with("/>") {
            let name = tag[1..].split(|c: char| c.is_whitespace() || c == '>').next().unwrap_or_default();
            open.push((name, start));
        }
        at = start + len;
    }
    open
}

/// How long the tag is that `text` starts with; a `>` in quotes does not end it.
fn tag_len(text: &str) -> Option<usize> {
    let mut quote = None;
    for (i, c) in text.char_indices() {
        match (quote, c) {
            (None, '>') => return Some(i + 1),
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), _) if q == c => quote = None,
            _ => {}
        }
    }
    None
}

/// Line and column of byte `at`.
fn place_of(text: &str, at: usize) -> (u32, u32) {
    let before = &text[..at];
    let start = before.rfind('\n').map_or(0, |i| i + 1);
    let count = |n: usize| u32::try_from(n + 1).unwrap_or(u32::MAX);
    (count(before.matches('\n').count()), count(before[start..].chars().count()))
}

/// The byte where a line and column of `text` are; its end if it has no such line, the line's end if that is shorter.
pub fn offset(text: &str, line: u32, column: u32) -> usize {
    let mut start = 0;
    for _ in 1..line {
        match text[start..].find('\n') {
            Some(i) => start += i + 1,
            None => return text.len(),
        }
    }
    let line = text[start..].split('\n').next().unwrap_or_default();
    let at = line.char_indices().nth(column.saturating_sub(1) as usize).map_or(line.len(), |(i, _)| i);
    start + at
}

/// The line that the message of a writer names (`line 12: <Item> …`, also behind what the writer is called), and
/// the message without it.
pub fn line_named(message: &str) -> Option<(u32, String)> {
    let mut from = 0;
    while let Some(i) = message[from..].find("line ").map(|i| from + i) {
        let before = &message[..i];
        from = i + 5;
        if !before.is_empty() && !before.ends_with(": ") {
            continue;
        }
        if let Some((number, rest)) = message[from..].split_once(": ")
            && let Ok(line) = number.parse()
        {
            return Some((line, format!("{before}{rest}")));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> (u32, u32, String) {
        let f = fault(text).expect("a fault");
        (f.line, f.column, f.problem.to_string())
    }

    #[test]
    fn xml_has_no_fault() {
        assert_eq!(fault("<?xml version=\"1.0\"?>\n<!DOCTYPE a>\n<a b=\">\"><!-- <c> --><d/></a>\n"), None);
        assert_eq!(fault("\u{feff}<a/>"), None);
    }

    #[test]
    fn an_element_that_is_not_closed_is_pointed_at() {
        assert_eq!(at("<a>\n  <b/>\n  <c x=\"/>\">\n"), (3, 3, "<c> is not closed".into()));
        assert_eq!(at("<a>\n<!-- <b> --><![CDATA[<c>]]>"), (1, 1, "<a> is not closed".into()));
    }

    #[test]
    fn a_wrong_end_names_the_element_that_is_open() {
        let (line, _, what) = at("<a>\n <b>\n </c>\n</a>");
        assert_eq!((line, what.as_str()), (3, "</c> closes nothing here; <b> of line 2 is still open"));
    }

    #[test]
    fn other_faults_have_the_place_of_the_parser_once() {
        let (line, column, what) = at("<a>\n<b x=1/></a>");
        assert_eq!(line, 2);
        assert!(column > 1, "{column}");
        assert!(!what.contains("2:"), "{what}");
        // Begun and not ended: not at the start of the text.
        assert_eq!(at("<a>\n<!-- ab").0, 2);
        assert_eq!(at("").0, 1);
    }

    #[test]
    fn a_place_is_found_again_in_a_text_with_letters_of_several_bytes() {
        let text = "äö\nü→x\n";
        assert_eq!(offset(text, 1, 1), 0);
        assert_eq!(offset(text, 2, 3), text.find('x').unwrap());
        assert_eq!(offset(text, 2, 99), text.len() - 1);
        assert_eq!(offset(text, 9, 1), text.len());
        assert_eq!(place_of(text, text.find('x').unwrap()), (2, 3));
    }

    #[test]
    fn the_line_in_a_message_of_a_writer_is_found() {
        assert_eq!(line_named("line 12: <a> is wrong"), Some((12, "<a> is wrong".into())));
        assert_eq!(line_named("invalid PSO file: line 3: a: b"), Some((3, "invalid PSO file: a: b".into())));
        assert_eq!(line_named("the outline 4: x"), None);
        assert_eq!(line_named("line of nothing: x"), None);
    }
}
