//! What a change is called and how it went, in the window's language.
//!
//! The journal keeps its descriptions in English, whatever language the window has: another window, the command line
//! and older versions read them too. So they are translated when they are shown, together with the other messages
//! about a change: a message is recognised by its sentence, whose `{}` stand for names. The sentences are in
//! `FileTexts` with their translation; one that is not known stays as it is.

use crate::file_types::text;

/// Sentences about a change. The first that fits counts, so one with more words comes before one with fewer.
const CHANGES: &[&str] = &[
    "Imported {} files",
    "Imported {} into {}",
    "Imported {}",
    "Edited {}",
    "Replaced a sound of {} with {}",
    "Replaced {} sounds of {}",
    "Replaced the meshes of {} with {}",
    "Replaced the meshes of {}",
    "Replaced texture {}",
    "Replaced {}",
    "Deleted sound {} of {}",
    "Deleted {} sounds of {}",
    "Deleted {} items",
    "Deleted {}",
    "Renamed texture {} of {} to {}",
    "Renamed {} to {}",
    "Created folder {}",
    "Created archive {}",
    "Created DLC pack {}",
    "Created {}",
    "Packed {} into {}",
    "Copied {} items to {}",
    "Copied {} files to {}",
    "Copied {} to {}",
    "Copied {} into the {} folder",
    "Moved {} items to {}",
    "Moved {} to {}",
    "Put texture {} into {}",
    "Removed texture {} from {}",
    "Removed the changed texture {}",
    "Changed {} textures in {}",
    "Changed {} textures of {}",
    "Changed the materials of {}",
    "Changed materials of {}",
    "Changed the metadata of {}",
    "{} replaced, {} added, {} removed — written to {} in {}s",
    "Texture replaced in place — written to {} in {}s",
    "Dictionary rebuilt — written to {} in {}s",
    "Defragmented {}",
    "Added {} to dlclist.xml",
    "Saved into {}",
    "Saved {}",
    "Undoing…",
    "Nothing to undo.",
    "Nothing to discard.",
    "Writing into the game folder…",
    "Writing into the {} folder…",
    "Writing the changed dictionary…",
    "Converting the picture…",
    "Converting the pictures…",
    "Converting audio for {}…",
    "Saving {}…",
    "Replacing {}…",
    "Copying {} to {}…",
    "Copying {}…",
    "Moving {}…",
    "Wait until the running task has finished, then try again.",
    "Unlock editing first.",
    "No mod loader for GTA VI is known: OpenRAGE shows the changed files, but the game does not load them yet.",
    "FusionFix is not installed: the game only loads the update folder with it (github.com/ThirteenAG/GTAIV.EFLC.FusionFix).",
    "Too long for the text editor: export it as XML, change that file and use Import XML…",
    "its text is too long for the text editor: export it as text, change that file and use Import text…",
];

/// Sentences around something that may be one of these sentences itself.
const AROUND: &[&str] = &[
    "Undone: {}",
    "Discarded: {}. Nothing in the game was changed.",
    "Undo failed: {}",
    "Copying failed: {}",
    "Saving failed: {}",
    "Could not discard the entry: {}",
    "Could not change the dictionary: {}",
    "Cannot save: {}",
    "Cannot import into {}: {}",
    "Cannot import {} into {}: {}",
    "Cannot replace sounds of {}: {}",
    "Cannot delete sounds of {}: {}",
    "Cannot open {}: {}",
    "Cannot read {}: {}",
    "Cannot convert {}: {}",
    "{} says the same as {}; nothing changed",
    "{} failed: {}",
];

/// `message` in the window's language.
pub(crate) fn told(message: &str) -> String {
    let find = |list: &[&'static str]| list.iter().find_map(|&s| Some((s, values(s, message)?)));
    // (First: "Replaced a.txt failed: …" is not about a file with a long name.)
    if let Some((sentence, values)) = find(AROUND) {
        let told: Vec<String> = values.into_iter().map(told).collect();
        return filled(sentence, &told.iter().map(String::as_str).collect::<Vec<_>>());
    }
    find(CHANGES).map_or_else(|| message.to_owned(), |(sentence, values)| filled(sentence, &values))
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
        if is_counted(part) && !rest[..at].bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        values.push(&rest[..at]);
        rest = &rest[at + part.len()..];
    }
    rest.is_empty().then_some(values)
}

/// Whether the word after a `{}` says that a number stands there.
fn is_counted(part: &str) -> bool {
    [" files", " items", " sounds of ", " textures in ", " textures of "].iter().any(|w| part.starts_with(w))
}

/// All sentences, which `FileTexts` must have.
#[cfg(test)]
pub(crate) fn sentences() -> impl Iterator<Item = &'static str> {
    AROUND.iter().chain(CHANGES).copied()
}

#[cfg(test)]
mod tests;
