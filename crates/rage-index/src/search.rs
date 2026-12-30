//! Querying the index: names, hashes and full text.

use std::collections::HashSet;

use rage_core::hash::joaat;
use rusqlite::params;

use crate::content::hashed_names;
use crate::pattern::like;
use crate::{EntryTag, Index, IndexError, MatchScope, Pattern, Query, SearchFilter};

/// Why an entry matched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HitReason {
    /// The name contains the query.
    Name,
    /// joaat(name) or joaat(name without extension) equals the queried hash.
    NameHash,
    /// The file's text contains the query terms.
    Content,
}

#[derive(Debug, Clone)]
pub struct Hit {
    /// Path from the game folder: the archive's path, then the path inside it.
    pub vpath: String,
    pub name: String,
    pub kind: EntryTag,
    /// Size once extracted.
    pub size: u64,
    /// Path inside the archive file on disk (through nested archives); for
    /// loose files and folders the same as `vpath`.
    pub inner_path: String,
    /// Where its stored bytes start in the archive file on disk, also for
    /// entries of nested archives. `None` for folders and loose files.
    pub offset: Option<u64>,
    /// How many bytes it takes there (compressed, encrypted).
    pub stored_size: Option<u64>,
    pub reason: HitReason,
}

#[derive(Debug, Clone, Default)]
pub struct SearchResults {
    /// The text searched for: the query without its operators.
    pub text: String,
    /// The filters the query's operators set.
    pub filter: SearchFilter,
    /// joaat of the query text, shown so users can look up names quickly.
    pub query_hash: u32,
    /// The query, if it was a hash (`0x…` or a decimal, possibly negative).
    pub hash: Option<u32>,
    /// The text is a name with wildcards (`*.ytd`), so only names were searched.
    pub pattern: bool,
    /// Strings from the dictionary that hash to `hash`.
    pub dictionary: Vec<String>,
    pub hits: Vec<Hit>,
    /// More hits exist than were returned.
    pub limited: bool,
}

/// Parses `0xB779A091`, `B779A091` (8 hex digits), `3078201489` or `-1216766607`.
pub fn parse_hash(query: &str) -> Option<u32> {
    let q = query.trim();
    if let Some(hex) = q.strip_prefix("0x").or_else(|| q.strip_prefix("0X")) {
        return u32::from_str_radix(hex, 16).ok();
    }
    if q.len() == 8 && q.chars().all(|c| c.is_ascii_hexdigit()) && q.chars().any(|c| c.is_ascii_digit()) {
        return u32::from_str_radix(q, 16).ok();
    }
    if q.len() >= 5 && q.trim_start_matches('-').chars().all(|c| c.is_ascii_digit()) {
        let v: i64 = q.parse().ok()?;
        return match v {
            0..=0xFFFF_FFFF => Some(v as u32),
            -0x8000_0000..0 => Some(v as i32 as u32),
            _ => None,
        };
    }
    None
}

/// Text languages of the games, as used in the names of its `*.rpf` language archives.
/// `brazilian` and `chinesetrad` are GTA VI's.
pub const LANGUAGES: [&str; 15] = [
    "american",
    "brazilian",
    "chinese",
    "chinesesimp",
    "chinesetrad",
    "french",
    "german",
    "italian",
    "japanese",
    "korean",
    "mexican",
    "polish",
    "portuguese",
    "russian",
    "spanish",
];

/// Language of a localized file, derived from its path (`…/germandlc.rpf/…`, `…/german_rel.rpf/…`,
/// `…/german_final.rpf/…`, `…/lang/german/…`).
pub fn language_of(vpath: &str) -> Option<&'static str> {
    vpath.split('/').find_map(|seg| {
        let seg = seg.to_ascii_lowercase();
        // GTA IV keeps its text tables loose: `common/text/german.gxt`.
        let base = seg.strip_suffix(".rpf").or_else(|| seg.strip_suffix(".gxt")).unwrap_or(&seg);
        let base = ["dlc", "_rel", "_final"].iter().find_map(|end| base.strip_suffix(end)).unwrap_or(base);
        LANGUAGES.iter().find(|&&l| l == base).copied()
    })
}

/// FTS5 query: every whitespace-separated term must appear (prefix match).
/// Other characters end a word in the text too, so `vehicles.meta` means its
/// words next to each other. A single name may also appear as its hash.
fn fts_query(query: &str) -> Option<String> {
    let terms: Vec<String> = query
        .split_whitespace()
        .map(|t| t.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|w| !w.is_empty()).collect::<Vec<_>>())
        .filter(|words| !words.is_empty())
        .map(|words| format!("\"{}\"*", words.join(" ")))
        .collect();
    let terms = (!terms.is_empty()).then(|| terms.join(" "))?;
    Some(match hashed_names(query.trim()) {
        Some([exact, lower]) => format!("{terms} OR \"{exact}\" OR \"{lower}\""),
        None => terms,
    })
}

fn like_pattern(query: &str) -> String {
    format!("%{}%", like(query))
}

/// Collects hits in order, skipping repeated paths, until `limit` is reached.
struct Collector<'a> {
    limit: usize,
    /// How many rows to ask the database for: one more than `limit`.
    fetch: i64,
    language: Option<&'a str>,
    /// The query's filters as SQL conditions on `entries e`.
    filter: String,
    scope: MatchScope,
    seen: HashSet<String>,
    results: SearchResults,
}

impl Collector<'_> {
    fn wanted_language(&self, vpath: &str) -> bool {
        match (self.language, language_of(vpath)) {
            (Some(want), Some(lang)) => want.eq_ignore_ascii_case(lang),
            _ => true,
        }
    }

    fn push(&mut self, hits: Vec<Hit>) {
        for h in hits {
            if self.results.hits.len() >= self.limit {
                self.results.limited = true;
                return;
            }
            if self.seen.insert(h.vpath.clone()) {
                self.results.hits.push(h);
            }
        }
    }
}

fn row_to_hit(reason: HitReason) -> impl Fn(&rusqlite::Row<'_>) -> rusqlite::Result<Hit> {
    move |r| {
        Ok(Hit {
            vpath: r.get(0)?,
            name: r.get(1)?,
            kind: EntryTag::from_i64(r.get(2)?),
            size: r.get::<_, i64>(3)? as u64,
            inner_path: r.get(4)?,
            offset: r.get::<_, Option<i64>>(5)?.map(|v| v as u64),
            stored_size: r.get::<_, Option<i64>>(6)?.map(|v| v as u64),
            reason: reason.clone(),
        })
    }
}

impl Index {
    /// Searches names, hashes and text. Name and hash hits come first.
    ///
    /// With `language`, text hits in localized files of other languages are skipped. Operators in the query
    /// (`ext:ydr`, `in:x64e.rpf`, `kind:resource`, `only:name`, `size:>1mb`, see [`Query`]) narrow the hits
    /// down; with operators alone, every entry that passes them is listed. A single word with `*` or `?` is a
    /// name with wildcards (see [`Pattern`]): only names are searched then, unless `only:` asks for something else.
    pub fn search(&self, query: &str, limit: usize, language: Option<&str>) -> Result<SearchResults, IndexError> {
        let Query { text, filter } = Query::parse(query);
        let query = text.trim();
        let results = SearchResults {
            text: query.to_owned(),
            query_hash: joaat(query),
            hash: parse_hash(query),
            ..Default::default()
        };
        if query.is_empty() && filter.is_empty() {
            return Ok(results);
        }
        let hash = results.hash;
        let names = matches!(filter.scope, MatchScope::All | MatchScope::Names);
        let pattern = Pattern::parse(query).filter(|_| names);
        let mut collector = Collector {
            limit,
            fetch: limit as i64 + 1,
            language,
            filter: filter.sql(),
            scope: filter.scope,
            seen: HashSet::new(),
            results: SearchResults { filter, pattern: pattern.is_some(), ..results },
        };
        match (pattern, hash) {
            _ if query.is_empty() => self.list_filtered(&mut collector)?,
            (Some(pattern), _) => self.search_pattern(&pattern, &mut collector)?,
            (None, Some(hash)) => self.search_hash(hash, &mut collector)?,
            (None, None) => self.search_words(query, &mut collector)?,
        }
        Ok(collector.results)
    }

    /// Every entry that passes the filters, when there is no text to search for.
    fn list_filtered(&self, c: &mut Collector) -> Result<(), IndexError> {
        if c.scope == MatchScope::Text {
            return Ok(());
        }
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT e.vpath, e.name, e.kind, e.size, e.inner_path, e.offset, e.stored_size FROM entries e
             WHERE 1{} ORDER BY e.id LIMIT ?1",
            c.filter
        ))?;
        let hits = stmt.query_map([c.fetch], row_to_hit(HitReason::Name))?.collect::<Result<_, _>>()?;
        c.push(hits);
        Ok(())
    }

    /// Every entry whose name fits the pattern, by name.
    fn search_pattern(&self, pattern: &Pattern, c: &mut Collector) -> Result<(), IndexError> {
        let (what, like) = pattern.sql();
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT vpath, name, kind, size, inner_path, offset, stored_size FROM entries e
             WHERE {what} LIKE ?1 ESCAPE '\\'{} ORDER BY name COLLATE NOCASE, vpath LIMIT ?2",
            c.filter
        ))?;
        let hits = stmt.query_map(params![like, c.fetch], row_to_hit(HitReason::Name))?.collect::<Result<_, _>>()?;
        c.push(hits);
        Ok(())
    }

    /// Hits for a query that is a hash: dictionary strings, names with that hash, and texts that contain it.
    fn search_hash(&self, hash: u32, c: &mut Collector) -> Result<(), IndexError> {
        let fetch = c.fetch;
        let mut stmt =
            self.conn.prepare_cached("SELECT string FROM hashes WHERE hash = ?1 ORDER BY string LIMIT 50")?;
        c.results.dictionary = stmt.query_map([hash as i64], |r| r.get(0))?.collect::<Result<_, _>>()?;
        if c.scope != MatchScope::Text {
            c.push(self.search_name_hash(hash, c)?);
        }
        if !matches!(c.scope, MatchScope::All | MatchScope::Text) {
            return Ok(());
        }
        // GXT2 labels are indexed as `0xHASH text` lines, unknown names in
        // metadata as `hash_HASH`.
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT e.vpath, e.name, e.kind, e.size, e.inner_path, e.offset, e.stored_size FROM content JOIN entries e ON e.id = content.rowid
                 WHERE content MATCH ?1{} ORDER BY rank LIMIT ?2",
            c.filter
        ))?;
        let hits: Vec<Hit> = stmt
            .query_map(
                params![format!("\"0x{hash:08x}\" OR \"hash_{hash:08x}\""), fetch * 20],
                row_to_hit(HitReason::Content),
            )?
            .collect::<Result<_, _>>()?;
        c.push(hits.into_iter().filter(|h| c.wanted_language(&h.vpath)).collect());
        Ok(())
    }

    /// Hits for a query that is a name, a path or words of a text.
    fn search_words(&self, query: &str, c: &mut Collector) -> Result<(), IndexError> {
        let mut names = match c.scope {
            MatchScope::All | MatchScope::Names => self.search_names(query, c)?,
            MatchScope::Hashes => self.search_name_hash(joaat(query), c)?,
            MatchScope::Text => Vec::new(),
        };
        let texts = match c.scope {
            MatchScope::All | MatchScope::Text => self.search_texts(query, c)?,
            _ => Vec::new(),
        };
        // Names come first, but leave room for some text hits: a common word
        // is in more names than are shown.
        let limit = c.limit;
        let named: HashSet<&str> = names.iter().map(|h| h.vpath.as_str()).collect();
        let room = texts.iter().filter(|h| !named.contains(h.vpath.as_str())).take(limit / 4).count();
        if names.len() > limit - room {
            names.truncate(limit - room);
            c.results.limited = true;
        }
        c.push(names);
        c.push(texts);
        Ok(())
    }

    /// Entries whose name, or name without extension, has the hash.
    fn search_name_hash(&self, hash: u32, c: &Collector) -> Result<Vec<Hit>, IndexError> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT vpath, name, kind, size, inner_path, offset, stored_size FROM entries e
             WHERE (name_hash = ?1 OR stem_hash = ?1){} ORDER BY vpath LIMIT ?2",
            c.filter
        ))?;
        let hits = stmt
            .query_map(params![hash as i64, c.fetch], row_to_hit(HitReason::NameHash))?
            .collect::<Result<_, _>>()?;
        Ok(hits)
    }

    fn search_names(&self, query: &str, c: &Collector) -> Result<Vec<Hit>, IndexError> {
        let fetch = c.fetch;
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT vpath, name, kind, size, inner_path, offset, stored_size FROM entries e
             WHERE (name LIKE ?1 ESCAPE '\\' OR ?5 AND vpath LIKE ?1 ESCAPE '\\'
                 OR name_hash = ?3 OR stem_hash = ?3){}        -- also where only the hash is known
             ORDER BY CASE
                 WHEN name_hash = ?3 OR stem_hash = ?3 THEN 0   -- exact name or stem
                 WHEN name LIKE ?4 ESCAPE '\\' THEN 1          -- prefix
                 ELSE 2 END,
             length(name), vpath LIMIT ?2",
            c.filter
        ))?;
        let prefix = format!("{}%", like_pattern(query).trim_start_matches('%'));
        let path = query.contains(['/', '\\']);
        let pattern = like_pattern(&query.replace('\\', "/"));
        let names = stmt
            .query_map(params![pattern, fetch, joaat(query) as i64, prefix, path], row_to_hit(HitReason::Name))?
            .collect::<Result<_, _>>()?;
        Ok(names)
    }

    /// Hits in the text of files, in the wanted language; none if the query has no words.
    fn search_texts(&self, query: &str, c: &Collector) -> Result<Vec<Hit>, IndexError> {
        let Some(fts) = fts_query(query) else {
            return Ok(Vec::new());
        };
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT e.vpath, e.name, e.kind, e.size, e.inner_path, e.offset, e.stored_size FROM content JOIN entries e ON e.id = content.rowid
                 WHERE content MATCH ?1{} ORDER BY rank LIMIT ?2",
            c.filter
        ))?;
        let mut texts: Vec<Hit> =
            stmt.query_map(params![fts, c.fetch * 20], row_to_hit(HitReason::Content))?.collect::<Result<_, _>>()?;
        texts.retain(|h| c.wanted_language(&h.vpath));
        Ok(texts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hash_forms() {
        assert_eq!(parse_hash("0xB779A091"), Some(0xB779_A091));
        assert_eq!(parse_hash("b779a091"), Some(0xB779_A091));
        assert_eq!(parse_hash("3078201489"), Some(0xB779_A091));
        assert_eq!(parse_hash("-1216765807"), Some(0xB779_A091));
        assert_eq!(parse_hash("adder"), None);
        assert_eq!(parse_hash("deadbeef"), None); // 8 hex letters without digits read as a word
        assert_eq!(parse_hash("123"), None);
    }

    #[test]
    fn detects_languages() {
        assert_eq!(language_of("x64b.rpf/data/lang/chinese_rel.rpf/global.gxt2"), Some("chinese"));
        assert_eq!(language_of("update/x/dlc.rpf/x64/data/lang/germandlc.rpf/a.gxt2"), Some("german"));
        assert_eq!(language_of("data.rpf/data/lang/chinesetrad_final.rpf/a.#ldbmt"), Some("chinesetrad"));
        assert_eq!(language_of("x64e.rpf/levels/gta5/vehicles.rpf/adder.yft"), None);
    }

    #[test]
    fn finds_paths_and_unnamed_entries_by_the_hash_of_their_name() {
        let dir = std::env::temp_dir().join(format!("openrage-index-search-{}", std::process::id()));
        let index = Index::open(&dir.join("index.sqlite")).unwrap();
        for (vpath, hash) in [("a.rpf/cars/adder.#ft", None), ("a.rpf/entries/000001_00ff.#mt", Some(joaat("adder")))] {
            let name = vpath.rsplit('/').next().unwrap();
            index
                .conn
                .execute(
                    "INSERT INTO entries(source, vpath, inner_path, name, kind, size, name_hash, stem_hash)
                     VALUES(1, ?1, ?1, ?2, 2, 0, ?3, ?3)",
                    params![vpath, name, hash.unwrap_or_else(|| joaat(name)) as i64],
                )
                .unwrap();
        }
        let hits =
            |q: &str| -> Vec<String> { index.search(q, 20, None).unwrap().hits.into_iter().map(|h| h.vpath).collect() };
        assert_eq!(hits("Adder").len(), 2);
        assert_eq!(hits("0xB779A091"), ["a.rpf/entries/000001_00ff.#mt"]);
        assert_eq!(hits("cars/add"), ["a.rpf/cars/adder.#ft"]);
        assert_eq!(hits("cars\\add"), ["a.rpf/cars/adder.#ft"]);
        assert!(hits("cars").is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn filters_narrow_the_hits_down() {
        // An index in memory: nothing on disk to clean up.
        let index = Index::open(std::path::Path::new(":memory:")).unwrap();
        let entries = [
            ("x64e.rpf/levels/adder.ydr", 3, 2048),
            ("x64e.rpf/levels/adder.ytd", 3, 10),
            ("x64a.rpf/adder.xml", 2, 500),
            ("mods/x64e.rpf/adder.ydr", 3, 4096),
        ];
        for (i, (vpath, kind, size)) in entries.into_iter().enumerate() {
            let name = vpath.rsplit('/').next().unwrap();
            let insert = "INSERT INTO entries(id, source, vpath, inner_path, name, kind, size, name_hash, stem_hash)
                          VALUES(?1, 1, ?2, ?2, ?3, ?4, ?5, ?6, ?7)";
            let stem = name.split('.').next().unwrap();
            index
                .conn
                .execute(insert, params![i as i64, vpath, name, kind, size, joaat(name) as i64, joaat(stem) as i64])
                .unwrap();
        }
        index.conn.execute("INSERT INTO content(rowid, body) VALUES(2, 'the adder handling')", []).unwrap();
        let hits = |q: &str| -> Vec<String> {
            let mut v: Vec<String> = index.search(q, 20, None).unwrap().hits.into_iter().map(|h| h.vpath).collect();
            v.sort();
            v
        };
        assert_eq!(hits("adder ext:ydr -in:mods"), ["x64e.rpf/levels/adder.ydr"]);
        assert_eq!(
            hits("adder in:x64e.rpf"),
            ["mods/x64e.rpf/adder.ydr", "x64e.rpf/levels/adder.ydr", "x64e.rpf/levels/adder.ytd"]
        );
        assert_eq!(hits("adder in:levels size:>1kb"), ["x64e.rpf/levels/adder.ydr"]);
        assert_eq!(hits("adder kind:file"), ["x64a.rpf/adder.xml"]);
        assert_eq!(hits("handling only:text"), ["x64a.rpf/adder.xml"]);
        assert!(hits("handling only:name").is_empty());
        assert_eq!(hits("adder only:hash").len(), 4);
        assert_eq!(hits("0xB779A091 ext:xml"), ["x64a.rpf/adder.xml"]);
        // Operators alone list what passes them.
        assert_eq!(hits("ext:ydr,ytd size:<=2kb"), ["x64e.rpf/levels/adder.ydr", "x64e.rpf/levels/adder.ytd"]);
        let results = index.search("adder ext:ydr", 20, None).unwrap();
        assert_eq!((results.text.as_str(), results.filter.describe().as_str()), ("adder", "ext:ydr"));
    }

    #[test]
    fn text_hits_have_room_beside_names() {
        let dir = std::env::temp_dir().join(format!("openrage-index-room-{}", std::process::id()));
        let index = Index::open(&dir.join("index.sqlite")).unwrap();
        for i in 0..30 {
            let name = if i < 20 { format!("motel_{i}.#dr") } else { format!("{i}.xml") };
            let insert = "INSERT INTO entries(id, source, vpath, inner_path, name, kind, size, name_hash, stem_hash)
                          VALUES(?1, 1, ?2, ?2, ?2, 2, 0, 0, 0)";
            index.conn.execute(insert, params![i, name]).unwrap();
            if i >= 20 {
                index.conn.execute("INSERT INTO content(rowid, body) VALUES(?1, 'a motel')", [i]).unwrap();
            }
        }
        let results = index.search("motel", 12, None).unwrap();
        let texts = results.hits.iter().filter(|h| h.reason == HitReason::Content).count();
        assert_eq!((results.hits.len(), texts, results.limited), (12, 3, true));
        let results = index.search("motel", 30, None).unwrap();
        assert_eq!((results.hits.len(), results.limited), (30, false));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn builds_fts_queries() {
        let hash = joaat("weapon_pistol");
        let expected = format!("\"weapon_pistol\"* OR \"hash_{hash:08x}\" OR \"hash_{hash:08x}\"");
        assert_eq!(fts_query("weapon_pistol"), Some(expected));
        // The text is split at the dot, too.
        assert_eq!(fts_query("vehicles.meta").as_deref(), Some("\"vehicles meta\"*"));
        assert_eq!(fts_query("a \"b\" -c").as_deref(), Some("\"a\"* \"b\"* \"c\"*"));
        assert_eq!(fts_query("  ").as_deref(), None);
    }
}
