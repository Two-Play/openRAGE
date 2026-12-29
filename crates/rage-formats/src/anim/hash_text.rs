//! Hashes of names in texts that are read back.

use crate::names;

/// What stands for the hash 0.
const NONE: &str = "-";

/// The name behind a hash, or `hash_XXXXXXXX`: a word [`read`] gives the same hash for.
pub(crate) fn show(hash: u32) -> String {
    let name = names::value(hash);
    let word = |n: &String| !n.contains(|c: char| c.is_whitespace() || c == '"') && !n.starts_with('#') && n != NONE;
    match hash {
        0 => NONE.to_owned(),
        _ if word(&name) && names::parse_value(&name) == hash => name,
        _ => format!("hash_{hash:08X}"),
    }
}

pub(crate) fn read(word: &str) -> u32 {
    if word == NONE { 0 } else { names::parse_value(word) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_read_back() {
        names::register(["hash text with spaces", "hash_text_word"]);
        for name in ["hash text with spaces", "hash_text_word"] {
            let hash = names::parse_value(name);
            assert_eq!(read(&show(hash)), hash);
        }
        assert_eq!(show(names::parse_value("hash_text_word")), "hash_text_word");
        assert_eq!((show(0).as_str(), read("-")), ("-", 0));
        assert_eq!((show(5).as_str(), read("hash_00000005")), ("hash_00000005", 5));
    }
}
