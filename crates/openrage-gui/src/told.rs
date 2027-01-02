//! What the window says about its work, in its language.
//!
//! The journal keeps its descriptions in English, whatever language the window has: another window, the command line
//! and older versions read them too. Other messages come from threads and from the library, which know no language.
//! So a message is translated when it is shown: it is recognised by its sentence, whose `{}` stand for names. The
//! sentences are in `FileTexts` with their translation; one that is not known, such as the detail of an error, stays
//! as it is.

use crate::file_types::text;
use messages::MESSAGES;
use sentences::{AROUND, CHANGES};

mod messages;
mod sentences;

/// `message` in the window's language.
pub(crate) fn told(message: impl AsRef<str>) -> String {
    let message = message.as_ref();
    // (First: "Replaced a.txt failed: …" is not about a file with a long name.)
    if let Some((sentence, values)) = AROUND.iter().find_map(|&s| Some((s, values(s, message)?))) {
        let told: Vec<String> = values.into_iter().map(told).collect();
        return filled(sentence, &told.iter().map(String::as_str).collect::<Vec<_>>());
    }
    for between in BETWEEN {
        if let Some((one, others)) = message.split_once(between) {
            return format!("{}{between}{}", told(one), told(others));
        }
    }
    fitting(message).map_or_else(|| message.to_owned(), |(sentence, values)| filled(sentence, &values))
}

/// What stands between the parts of a message that has several.
const BETWEEN: [&str; 2] = ["\n", " · "];

/// The sentence `message` is, with its values. The one with the most words of its own if several fit: "Imported {}
/// into {}" rather than "Imported {}".
fn fitting(message: &str) -> Option<(&'static str, Vec<&str>)> {
    let fits = CHANGES.iter().chain(MESSAGES).filter_map(|&s| Some((s, values(s, message)?)));
    fits.min_by_key(|(sentence, values)| std::cmp::Reverse(sentence.len() - 2 * values.len()))
}

fn filled(sentence: &str, values: &[&str]) -> String {
    let text = text(sentence);
    let mut parts = text.split("{}");
    let mut said = parts.next().unwrap_or_default().to_owned();
    for (part, value) in parts.zip(values) {
        said.push_str(value);
        said.push_str(part);
    }
    said
}

/// What stands for the `{}` of `sentence` in `message`, if it is that sentence.
fn values<'a>(sentence: &str, message: &'a str) -> Option<Vec<&'a str>> {
    let mut parts = sentence.split("{}");
    let mut rest = message.strip_prefix(parts.next()?)?;
    let mut values = Vec::new();
    let mut parts = parts.peekable();
    while let Some(part) = parts.next() {
        let at = if parts.peek().is_none() { rest.strip_suffix(part)?.len() } else { rest.find(part)? };
        // "Deleted 3 items" counts them; "Deleted old items" is a file.
        if is_counted(part) && !is_number(&rest[..at]) {
            return None;
        }
        values.push(&rest[..at]);
        rest = &rest[at + part.len()..];
    }
    rest.is_empty().then_some(values)
}

/// A number as messages have them (`12`, `3.5`).
fn is_number(value: &str) -> bool {
    value.starts_with(|c: char| c.is_ascii_digit()) && value.bytes().all(|b| b.is_ascii_digit() || b == b'.')
}

/// Whether the word after a `{}` says that a number stands there.
fn is_counted(part: &str) -> bool {
    COUNTED.iter().any(|w| part.starts_with(w))
}

/// Words after a number.
const COUNTED: &[&str] = &[
    " %",
    " .oac files",
    " KB",
    " WAV file(s)",
    " actors",
    " archives",
    " bones animated",
    " change(s)",
    " changed file(s)",
    " changes from ",
    " changes undone",
    " characters",
    " clip dictionaries",
    " clips",
    " converted",
    " could not be read",
    " effects",
    " entries",
    " existing files",
    " extracted as they are",
    " failures",
    " file(s)",
    " files",
    " fitting models",
    " folder(s)",
    " folders",
    " hits",
    " in the game files",
    " item(s)",
    " items",
    " lines of XML",
    " map objects",
    " missing favourites",
    " models",
    " more",
    " min ago",
    " h ago",
    " days ago",
    " empty folders",
    " of ",
    " moved",
    " names to try",
    " native names",
    " objects",
    " parts",
    " people",
    " problem(s)",
    " props",
    " recorded changes",
    " renamed (",
    " rows",
    " seconds",
    " sound(s)",
    " sounds of ",
    " structures",
    " texture(s)",
    " textures in ",
    " textures of ",
    " tracks, ",
    " unchanged cop",
    " unreadable parts",
    " vehicles",
    " warning(s)",
    " without ",
];

/// All sentences, which `FileTexts` must have.
#[cfg(test)]
pub(crate) fn sentences() -> impl Iterator<Item = &'static str> {
    AROUND.iter().chain(CHANGES).chain(MESSAGES).copied()
}

#[cfg(test)]
mod tests;
