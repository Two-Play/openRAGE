//! Names and paths searched for with the wildcards `*` (any characters) and `?` (one character).

/// Turns text into a pattern of SQL's `LIKE` with `\` as its escape character; `*` and `?` become its wildcards.
pub(crate) fn like(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    for c in text.chars() {
        match c {
            '*' => out.push('%'),
            '?' => out.push('_'),
            '\\' | '%' | '_' => out.extend(['\\', c]),
            _ => out.push(c),
        }
    }
    out
}

/// A name with wildcards: `*.ytd`, `prop_?_a*`. It has to fit the whole name; with a `/` in it the end of the
/// path from one of its folders on (`gta5/*.ymap`), or the whole path if it starts with the `/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pattern(String);

impl Pattern {
    /// The pattern in a query; `None` for one without wildcards, and for several words: those are text with a
    /// question mark or an asterisk in it.
    pub fn parse(query: &str) -> Option<Self> {
        let query = query.trim();
        let wild = query.contains(['*', '?']) && !query.contains(char::is_whitespace);
        wild.then(|| Self(query.replace('\\', "/")))
    }

    /// Whether it is about the path rather than the name alone.
    fn has_path(&self) -> bool {
        self.0.contains('/')
    }

    /// What of an entry is compared, as an expression of SQL on the table `entries`, and the `LIKE` pattern.
    pub(crate) fn sql(&self) -> (&'static str, String) {
        let like = like(&self.0);
        match (self.has_path(), self.0.starts_with('/')) {
            (false, _) => ("name", like),
            (true, true) => ("('/' || vpath)", like),
            (true, false) => ("('/' || vpath)", format!("%/{like}")),
        }
    }

    /// Whether the entry at this path fits, upper and lower case being the same.
    pub fn matches(&self, vpath: &str) -> bool {
        let path = vpath.trim_start_matches('/');
        let fits = |text: &str| fits(self.0.trim_start_matches('/'), text);
        if !self.has_path() {
            return fits(path.rsplit('/').next().unwrap_or(path));
        }
        fits(path) || !self.0.starts_with('/') && path.match_indices('/').any(|(i, _)| fits(&path[i + 1..]))
    }
}

/// Whether the whole text fits a pattern of `*` and `?`.
fn fits(pattern: &str, text: &str) -> bool {
    let (pattern, text): (Vec<char>, Vec<char>) = (pattern.chars().collect(), text.chars().collect());
    let (mut p, mut t) = (0, 0);
    // Where to go on after the last `*` once what follows it does not fit: one character further in the text.
    let mut again: Option<(usize, usize)> = None;
    while t < text.len() {
        match pattern.get(p) {
            Some('*') => {
                p += 1;
                again = Some((p, t));
            }
            Some(c) if *c == '?' || c.eq_ignore_ascii_case(&text[t]) => {
                p += 1;
                t += 1;
            }
            _ => {
                let Some((after, from)) = again else { return false };
                again = Some((after, from + 1));
                (p, t) = (after, from + 1);
            }
        }
    }
    pattern[p..].iter().all(|c| *c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_single_word_with_wildcards_is_a_pattern() {
        for query in ["*.ytd", " prop_? ", "gta5/*.ymap"] {
            assert!(Pattern::parse(query).is_some(), "{query}");
        }
        for query in ["adder", "", "Where are you?", "2 * 3"] {
            assert!(Pattern::parse(query).is_none(), "{query}");
        }
    }

    #[test]
    fn a_pattern_fits_the_whole_name_or_the_end_of_the_path() {
        let cases: [(&str, &str, bool); 14] = [
            ("*.ytd", "x64e.rpf/a/Adder.YTD", true),
            ("*.ytd", "x64e.rpf/a/adder.ytd.bak", false),
            ("adder*", "x64e.rpf/adder_hi.yft", true),
            ("adder*", "x64e.rpf/the_adder.yft", false),
            ("*a*b*c", "x/aXbXbc", true),
            ("ad?er.yft", "x/adder.yft", true),
            ("ad?er.yft", "x/ader.yft", false),
            ("*", "x/any", true),
            ("b/*.yft", "a/b/c.yft", true),
            ("b/*.yft", "a/bb/c.yft", false),
            ("a\\*.yft", "a/b/c.yft", true),
            ("/a/*.yft", "a/b/c.yft", true),
            ("/b/*.yft", "a/b/c.yft", false),
            ("**.yft", "c.yft", true),
        ];
        for (pattern, path, expected) in cases {
            assert_eq!(Pattern::parse(pattern).unwrap().matches(path), expected, "{pattern} on {path}");
        }
    }

    #[test]
    fn only_the_wildcards_are_special_in_sql() {
        assert_eq!(like("a_b%c\\*?"), "a\\_b\\%c\\\\%_");
        assert_eq!(Pattern::parse("x/*").unwrap().sql(), ("('/' || vpath)", "%/x/%".to_owned()));
    }
}
