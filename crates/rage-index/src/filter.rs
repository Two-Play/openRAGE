//! Advanced search: operators in the query that narrow down the hits.
//!
//! | Operator              | Meaning                                                     |
//! |-----------------------|-------------------------------------------------------------|
//! | `ext:ydr,ytd`         | the name ends in one of these extensions                    |
//! | `in:x64e.rpf`         | the path has a part starting with this (`in:levels/gta5`)   |
//! | `in:/x64e.rpf/levels` | below this folder or archive, counted from the game folder  |
//! | `kind:file,resource`  | `file`, `resource`, `archive` or `folder`                   |
//! | `only:name`           | only `name`, `hash` or `text` (content) hits                |
//! | `size:>1mb`           | `>`, `>=`, `<`, `<=`, a range `10kb..2mb` or an exact size  |
//!
//! `ext:`, `in:` and `kind:` can be negated with a leading `-` (`-ext:xml`). In `ext:` and `in:`,
//! `*` stands for any characters and `?` for one. A path with spaces or commas goes in quotes:
//! `in:"my mods/a, b"`. An `in:` with a leading `/` has to hold beside those without. Everything
//! else is the text searched for; it may be empty when there are filters.

use crate::EntryTag;
use crate::pattern::like;

/// Which kind of match a search looks for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MatchScope {
    /// Names, hashes and text.
    #[default]
    All,
    /// The name contains the text (or has its hash).
    Names,
    /// The hash of the name is the hash searched for.
    Hashes,
    /// The text inside the file.
    Text,
}

/// The filters of a query, all of which a hit must pass.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchFilter {
    /// Extensions without the dot, lower case; a hit has one of them.
    pub exts: Vec<String>,
    pub not_exts: Vec<String>,
    /// Starts of path parts (`x64e.rpf`, `levels/gta5`); a hit lies in one of them. Those with a leading `/`
    /// are folders from the game folder on; a hit lies below one of them as well.
    pub within: Vec<String>,
    pub not_within: Vec<String>,
    pub kinds: Vec<EntryTag>,
    pub not_kinds: Vec<EntryTag>,
    pub scope: MatchScope,
    /// Size once extracted, in bytes, both ends included.
    pub min_size: Option<u64>,
    pub max_size: Option<u64>,
}

/// A query split into the text searched for and its filters.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    pub text: String,
    pub filter: SearchFilter,
}

impl Query {
    /// Splits the operators off a query; words that are no operator stay in the text.
    pub fn parse(query: &str) -> Self {
        let mut q = Query::default();
        let mut words = Vec::new();
        for word in split_words(query) {
            if !q.filter.apply(word) {
                words.push(word);
            }
        }
        q.text = words.join(" ");
        q
    }
}

impl SearchFilter {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Takes in an operator; false when `word` is none, so it belongs to the text.
    fn apply(&mut self, word: &str) -> bool {
        let (negated, op) = word.strip_prefix('-').map_or((false, word), |rest| (true, rest));
        let Some((key, value)) = op.split_once(':') else { return false };
        match (key.to_ascii_lowercase().as_str(), negated) {
            ("ext", _) => self.add_exts(value, negated),
            ("in", _) => self.add_within(value, negated),
            ("kind", _) => self.add_kinds(value, negated),
            ("only", false) => self.set_scope(value),
            ("size", false) => self.set_size(value),
            _ => false,
        }
    }

    fn add_exts(&mut self, value: &str, negated: bool) -> bool {
        let exts = values(value).map(|v| v.trim_start_matches('.').to_ascii_lowercase());
        if negated { &mut self.not_exts } else { &mut self.exts }.extend(exts);
        true
    }

    fn add_within(&mut self, value: &str, negated: bool) -> bool {
        let paths = values(value).filter_map(|v| folder(&v));
        if negated { &mut self.not_within } else { &mut self.within }.extend(paths);
        true
    }

    fn add_kinds(&mut self, value: &str, negated: bool) -> bool {
        let Some(kinds) = values(value).map(|v| parse_kind(&v)).collect::<Option<Vec<_>>>() else { return false };
        if negated { &mut self.not_kinds } else { &mut self.kinds }.extend(kinds);
        true
    }

    fn set_scope(&mut self, value: &str) -> bool {
        parse_scope(value).map(|scope| self.scope = scope).is_some()
    }

    fn set_size(&mut self, value: &str) -> bool {
        let Some((min, max)) = parse_size_range(value) else { return false };
        self.min_size = min.or(self.min_size);
        self.max_size = max.or(self.max_size);
        true
    }

    /// The filters as SQL conditions on the table `entries` named `e`, each led by `AND`.
    pub(crate) fn sql(&self) -> String {
        let mut sql = String::new();
        let mut and = |cond: String| {
            sql.push_str(" AND ");
            sql.push_str(&cond);
        };
        let any = |items: &[String], cond: &dyn Fn(&str) -> String| {
            format!("({})", items.iter().map(|i| cond(i)).collect::<Vec<_>>().join(" OR "))
        };
        let ext = |e: &str| format!("e.name LIKE {} ESCAPE '\\'", sql_str(&format!("%.{}", like(e))));
        let within = |p: &str| {
            let path = match p.starts_with('/') {
                true => format!("{}/%", like(p)),
                false => format!("%/{}%", like(p)),
            };
            format!("('/' || e.vpath) LIKE {} ESCAPE '\\'", sql_str(&path))
        };
        if !self.exts.is_empty() {
            and(any(&self.exts, &ext));
        }
        if !self.not_exts.is_empty() {
            and(format!("NOT {}", any(&self.not_exts, &ext)));
        }
        let (below, parts): (Vec<String>, Vec<String>) = self.within.iter().cloned().partition(|p| p.starts_with('/'));
        for places in [below, parts].iter().filter(|p| !p.is_empty()) {
            and(any(places, &within));
        }
        if !self.not_within.is_empty() {
            and(format!("NOT {}", any(&self.not_within, &within)));
        }
        let kinds = |k: &[EntryTag]| k.iter().map(|k| (*k as i64).to_string()).collect::<Vec<_>>().join(", ");
        if !self.kinds.is_empty() {
            and(format!("e.kind IN ({})", kinds(&self.kinds)));
        }
        if !self.not_kinds.is_empty() {
            and(format!("e.kind NOT IN ({})", kinds(&self.not_kinds)));
        }
        if let Some(min) = self.min_size {
            and(format!("e.size >= {}", min.min(i64::MAX as u64)));
        }
        if let Some(max) = self.max_size {
            and(format!("e.size <= {}", max.min(i64::MAX as u64)));
        }
        sql
    }

    /// The filters written as operators, as `Query::parse` reads them.
    pub fn describe(&self) -> String {
        let mut parts = Vec::new();
        let mut list = |key: &str, items: &[String]| {
            if !items.is_empty() {
                parts.push(format!("{key}:{}", items.iter().map(|i| quoted(i)).collect::<Vec<_>>().join(",")));
            }
        };
        list("ext", &self.exts);
        list("-ext", &self.not_exts);
        list("in", &self.within);
        list("-in", &self.not_within);
        let names = |k: &[EntryTag]| k.iter().map(|k| kind_name(*k).to_owned()).collect::<Vec<_>>();
        list("kind", &names(&self.kinds));
        list("-kind", &names(&self.not_kinds));
        match self.scope {
            MatchScope::All => {}
            MatchScope::Names => parts.push("only:name".into()),
            MatchScope::Hashes => parts.push("only:hash".into()),
            MatchScope::Text => parts.push("only:text".into()),
        }
        match (self.min_size, self.max_size) {
            (Some(a), Some(b)) if a == b => parts.push(format!("size:{}", size_text(a))),
            (Some(a), Some(b)) => parts.push(format!("size:{}..{}", size_text(a), size_text(b))),
            (Some(a), None) => parts.push(format!("size:>={}", size_text(a))),
            (None, Some(b)) => parts.push(format!("size:<={}", size_text(b))),
            (None, None) => {}
        }
        parts.join(" ")
    }
}

fn parse_kind(v: &str) -> Option<EntryTag> {
    Some(match v.to_ascii_lowercase().as_str() {
        "file" | "files" => EntryTag::File,
        "resource" | "resources" | "res" => EntryTag::Resource,
        "archive" | "archives" | "rpf" => EntryTag::Archive,
        "folder" | "folders" | "dir" | "dirs" => EntryTag::Dir,
        _ => return None,
    })
}

fn kind_name(k: EntryTag) -> &'static str {
    match k {
        EntryTag::File => "file",
        EntryTag::Resource => "resource",
        EntryTag::Archive => "archive",
        EntryTag::Dir => "folder",
    }
}

fn parse_scope(v: &str) -> Option<MatchScope> {
    Some(match v.to_ascii_lowercase().as_str() {
        "name" | "names" => MatchScope::Names,
        "hash" | "hashes" => MatchScope::Hashes,
        "text" | "content" | "contents" => MatchScope::Text,
        "all" | "any" => MatchScope::All,
        _ => return None,
    })
}

/// `1024`, `4k`, `4kb`, `1.5mb`, `2g` (units of 1024) in bytes.
pub fn parse_size(v: &str) -> Option<u64> {
    let v = v.trim().to_ascii_lowercase();
    let digits = v.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(v.len());
    let (number, unit) = v.split_at(digits);
    let number: f64 = number.parse().ok()?;
    let factor: u64 = match unit.trim() {
        "" | "b" => 1,
        "k" | "kb" | "kib" => 1 << 10,
        "m" | "mb" | "mib" => 1 << 20,
        "g" | "gb" | "gib" => 1 << 30,
        _ => return None,
    };
    (number >= 0.0).then(|| (number * factor as f64).round() as u64)
}

/// The smallest and largest size, if any.
type SizeRange = (Option<u64>, Option<u64>);

/// A comparison before a size and the range it leaves.
type Bound = (&'static str, fn(u64) -> SizeRange);

/// `>1mb`, `>=1mb`, `<10kb`, `<=10kb`, `10kb..2mb` or `1mb` as the smallest and largest size.
fn parse_size_range(v: &str) -> Option<SizeRange> {
    if let Some((a, b)) = v.split_once("..") {
        return parse_bounds(a, b);
    }
    let bounds: [Bound; 4] = [
        (">=", |s| (Some(s), None)),
        (">", |s| (Some(s.saturating_add(1)), None)),
        ("<=", |s| (None, Some(s))),
        ("<", |s| (None, Some(s.saturating_sub(1)))),
    ];
    match bounds.iter().find_map(|(prefix, bound)| Some((v.strip_prefix(prefix)?, bound))) {
        Some((size, bound)) => parse_size(size).map(bound),
        None => parse_size(v).map(|s| (Some(s), Some(s))),
    }
}

/// `a..b`, either end left out for no limit, not both.
fn parse_bounds(a: &str, b: &str) -> Option<SizeRange> {
    let end = |s: &str| if s.is_empty() { Some(None) } else { parse_size(s).map(Some) };
    let (min, max) = (end(a)?, end(b)?);
    (min.is_some() || max.is_some()).then_some((min, max))
}

/// The words of a query. Quotes in an operator keep a value with spaces together; in the text they are text.
fn split_words(query: &str) -> Vec<&str> {
    let mut words = Vec::new();
    let mut rest = query.trim_start();
    while !rest.is_empty() {
        let mut quoted = false;
        let operator = starts_operator(rest);
        let end = rest.find(|c: char| {
            quoted ^= operator && c == '"';
            !quoted && c.is_whitespace()
        });
        let (word, after) = rest.split_at(end.unwrap_or(rest.len()));
        words.push(word);
        rest = after.trim_start();
    }
    words
}

fn starts_operator(word: &str) -> bool {
    let key = word.strip_prefix('-').unwrap_or(word).split(':').next().unwrap_or_default();
    key.len() < word.len() && ["ext", "in", "kind", "only", "size"].iter().any(|k| key.eq_ignore_ascii_case(k))
}

/// The values of a list operator, split at the commas outside quotes, without the quotes.
fn values(value: &str) -> impl Iterator<Item = String> {
    let mut quoted = false;
    value
        .split(move |c: char| {
            quoted ^= c == '"';
            !quoted && c == ','
        })
        .map(|v| v.replace('"', "").trim().to_owned())
        .filter(|v| !v.is_empty())
}

/// A value of a list operator, in quotes if it would fall apart without.
pub fn quoted(value: &str) -> String {
    let apart = value.contains(|c: char| c == ',' || c.is_whitespace());
    if apart { format!("\"{value}\"") } else { value.to_owned() }
}

/// A folder of `in:` with `/` between its parts and none at its end; one at its start stays.
fn folder(value: &str) -> Option<String> {
    let path = value.replace('\\', "/");
    let parts = path.trim_matches('/');
    let start = if path.starts_with('/') { "/" } else { "" };
    (!parts.is_empty()).then(|| format!("{start}{parts}"))
}

/// A size in the largest unit it is a whole number of.
fn size_text(bytes: u64) -> String {
    for (unit, factor) in [("gb", 1u64 << 30), ("mb", 1 << 20), ("kb", 1 << 10)] {
        if bytes >= factor && bytes.is_multiple_of(factor) {
            return format!("{}{unit}", bytes / factor);
        }
    }
    bytes.to_string()
}

/// A string literal of SQL.
fn sql_str(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_operators_from_the_text() {
        let q = Query::parse("adder ext:.YFT,ytd -in:mods in:x64e.rpf kind:res only:name size:>1mb");
        assert_eq!(q.text, "adder");
        let f = &q.filter;
        assert_eq!(f.exts, ["yft", "ytd"]);
        assert_eq!((f.within.clone(), f.not_within.clone()), (vec!["x64e.rpf".to_owned()], vec!["mods".to_owned()]));
        assert_eq!(f.kinds, [EntryTag::Resource]);
        assert_eq!(f.scope, MatchScope::Names);
        assert_eq!((f.min_size, f.max_size), (Some((1 << 20) + 1), None));
    }

    #[test]
    fn keeps_what_is_no_operator() {
        let q = Query::parse("C:\\games kind:car only:everything -c");
        assert_eq!(q.text, "C:\\games kind:car only:everything -c");
        assert!(q.filter.is_empty());
        assert_eq!(Query::parse("ext:ydr").text, "");
    }

    #[test]
    fn reads_sizes() {
        assert_eq!(parse_size("1024"), Some(1024));
        assert_eq!(parse_size("4kb"), Some(4096));
        assert_eq!(parse_size("1.5M"), Some(3 << 19));
        assert_eq!(parse_size("1tb"), None);
        assert_eq!(parse_size_range("10kb..2mb"), Some((Some(10 << 10), Some(2 << 20))));
        assert_eq!(parse_size_range("..2mb"), Some((None, Some(2 << 20))));
        assert_eq!(parse_size_range("<=1k"), Some((None, Some(1024))));
        assert_eq!(parse_size_range(".."), None);
    }

    #[test]
    fn describes_itself_as_operators() {
        let text = "ext:ydr,ytd -in:mods kind:file only:text size:1kb..2mb";
        let f = Query::parse(text).filter;
        assert_eq!(f.describe(), text);
        assert_eq!(Query::parse(&f.describe()).filter, f);
    }

    #[test]
    fn quotes_keep_a_path_with_spaces_and_commas_together() {
        let text = "ext:ydr in:\"/my mods/a, b\",x64e.rpf";
        let q = Query::parse(&format!("say \"no more\" {text}"));
        assert_eq!(q.text, "say \"no more\"");
        assert_eq!(q.filter.within, ["/my mods/a, b", "x64e.rpf"]);
        assert_eq!(q.filter.describe(), text);
        assert_eq!(Query::parse("in:\\x64\\audio\\ in:/ in:a/").filter.within, ["/x64/audio", "a"]);
    }

    #[test]
    fn a_folder_from_the_game_folder_on_holds_beside_the_parts() {
        let f = Query::parse("in:/x64/a_b,/mods/x64/a_b in:levels ext:y*d").filter;
        assert_eq!(
            f.sql(),
            " AND (e.name LIKE '%.y%d' ESCAPE '\\') AND (('/' || e.vpath) LIKE '/x64/a\\_b/%' ESCAPE '\\' OR \
             ('/' || e.vpath) LIKE '/mods/x64/a\\_b/%' ESCAPE '\\') AND (('/' || e.vpath) LIKE '%/levels%' ESCAPE '\\')"
        );
    }

    #[test]
    fn quotes_values_in_sql() {
        let f = Query::parse("ext:y'd_r in:a%b").filter;
        assert_eq!(
            f.sql(),
            " AND (e.name LIKE '%.y''d\\_r' ESCAPE '\\') AND (('/' || e.vpath) LIKE '%/a\\%b%' ESCAPE '\\')"
        );
    }
}
