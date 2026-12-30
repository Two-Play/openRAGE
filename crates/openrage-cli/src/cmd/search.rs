//! The search index: `index`, `search`, `find`.

use rage_rpf::{Gta4Archive, Gta4EntryId, Rpf8, RpfError};

use crate::*;

pub(crate) fn open_index(game_dir: &Path) -> Result<rage_index::Index> {
    let path = openrage_app::index_path(game_dir).context("no cache directory available")?;
    Ok(rage_index::Index::open(&path)?)
}

pub(crate) fn cmd_index(game_dir: &Path, keys: Option<Arc<GtaVKeys>>) -> Result<()> {
    let mut index = open_index(game_dir)?;
    // A GTA VI archive reports each part of it: not a line for every one.
    let mut last = (0, Instant::now());
    let stats = index.update(game_dir, keys, &AtomicBool::new(false), &mut |p| {
        if p.archives_done == last.0 && last.1.elapsed().as_secs() < 2 {
            return;
        }
        last = (p.archives_done, Instant::now());
        eprintln!("  [{}/{}] {} ({} entries)", p.archives_done, p.archives_total, p.current, p.entries);
    })?;
    let names = openrage_app::rpf9::learn_names(&mut index)?;
    if names > 0 {
        outln!("Learned {names} names of GTA VI files from other archives.");
    }
    let s = index.stats()?;
    outln!(
        "Indexed {} archives, removed {}, unchanged {} in {:.1}s ({} read errors).",
        stats.archives_indexed,
        stats.archives_removed,
        stats.archives_unchanged,
        stats.seconds,
        stats.read_errors
    );
    outln!(
        "Index: {} archives, {} entries, {} text documents, {} dictionary strings, {} on disk ({})",
        s.archives,
        s.entries,
        s.text_documents,
        s.dictionary,
        human(s.file_bytes),
        index.path().display()
    );
    Ok(())
}

pub(crate) fn cmd_search(
    game_dir: &Path,
    query: &str,
    limit: usize,
    lang: Option<&str>,
    keys: Option<Arc<GtaVKeys>>,
) -> Result<()> {
    let index = searchable_index(game_dir, lang)?;
    let started = Instant::now();
    let results = index.search(query, limit, lang)?;
    let elapsed = started.elapsed();
    let needle = results.hash.map(|h| format!("0x{h:08X}")).unwrap_or_else(|| results.text.clone());
    if json() {
        print_search_json(game_dir, query, &results, &needle, keys);
        return Ok(());
    }
    if !results.text.is_empty() && !results.pattern {
        print_search_hash(&results.text, &results);
    }
    if !results.filter.is_empty() {
        outln!("Filters: {}", results.filter.describe());
    }
    print_search_hits(game_dir, &results, &needle, keys);
    eprintln!(
        "{} hits{} in {:.0} ms",
        results.hits.len(),
        if results.limited { " (limited, use -n for more)" } else { "" },
        elapsed.as_secs_f64() * 1000.0
    );
    Ok(())
}

/// The index to search in `lang`: the language must be known and the index built.
fn searchable_index(game_dir: &Path, lang: Option<&str>) -> Result<rage_index::Index> {
    if let Some(l) = lang.filter(|l| !rage_index::LANGUAGES.contains(l)) {
        bail!("unknown language {l:?}; use one of {} or `all`", rage_index::LANGUAGES.join(", "));
    }
    let index = open_index(game_dir)?;
    if index.stats()?.updated_at.is_none() {
        bail!("the search index has not been built yet; run `openrage index` first");
    }
    Ok(index)
}

/// One line per hit, with the matching line of text hits below.
fn print_search_hits(game_dir: &Path, results: &rage_index::SearchResults, needle: &str, keys: Option<Arc<GtaVKeys>>) {
    for hit in &results.hits {
        outln!("{:<5} {:>8}  {}", hit_reason(&hit.reason), human(hit.size), hit.vpath);
        if hit.reason == rage_index::HitReason::Content
            && let Some(line) = content_snippet(game_dir, &hit.vpath, needle, keys.clone())
        {
            outln!("      └ {line}");
        }
    }
}

/// Why a hit matched, as one word.
fn hit_reason(r: &rage_index::HitReason) -> &'static str {
    match r {
        rage_index::HitReason::Name => "name",
        rage_index::HitReason::NameHash => "hash",
        rage_index::HitReason::Content => "text",
    }
}

/// The results as one JSON document, the matching line of text hits included.
fn print_search_json(
    game_dir: &Path,
    query: &str,
    results: &rage_index::SearchResults,
    needle: &str,
    keys: Option<Arc<GtaVKeys>>,
) {
    let hits: Vec<_> = results
        .hits
        .iter()
        .map(|hit| {
            let snippet = (hit.reason == rage_index::HitReason::Content)
                .then(|| content_snippet(game_dir, &hit.vpath, needle, keys.clone()))
                .flatten();
            serde_json::json!({
                "match": hit_reason(&hit.reason),
                "size": hit.size,
                "path": hit.vpath,
                "archive": archive_of(hit),
                "inner_path": hit.inner_path,
                "offset": hit.offset,
                "stored_size": hit.stored_size,
                "line": snippet,
            })
        })
        .collect();
    let value = serde_json::json!({
        "query": query,
        "text": results.text,
        "filters": results.filter.describe(),
        "query_hash": format!("0x{:08X}", results.query_hash),
        "hash": results.hash.map(|h| format!("0x{h:08X}")),
        "hash_strings": results.dictionary,
        "hits": hits,
        "limited": results.limited,
    });
    outln!("{value:#}");
}

/// The hash the query names and its known strings, or the hash of the query.
fn print_search_hash(query: &str, results: &rage_index::SearchResults) {
    match results.hash {
        Some(hash) => {
            outln!("Hash 0x{hash:08X} = {} (signed {})", hash, hash as i32);
            if results.dictionary.is_empty() {
                outln!("  no known string for this hash");
            }
            for s in &results.dictionary {
                outln!("  = \"{s}\"");
            }
        }
        None => outln!("joaat(\"{query}\") = 0x{:08X}", results.query_hash),
    }
}

/// The archive file on disk a hit lies in; `None` for loose files and folders.
fn archive_of(hit: &rage_index::Hit) -> Option<&str> {
    let archive = hit.vpath.strip_suffix(&hit.inner_path)?.strip_suffix('/')?;
    (!archive.is_empty()).then_some(archive)
}

/// Matching line of an indexed text document, read back from the archive.
pub(crate) fn content_snippet(
    game_dir: &Path,
    vpath: &str,
    query: &str,
    keys: Option<Arc<GtaVKeys>>,
) -> Option<String> {
    let text = rage_index::node_text(&vfs::resolve(game_dir, vpath, keys).ok()?)?;
    rage_index::snippet(&text, query)
}

pub(crate) fn cmd_find(game_dir: &Path, within: &str, pattern: &str, keys: Option<Arc<GtaVKeys>>) -> Result<()> {
    let needle = Needle::new(pattern);
    match vfs::resolve(game_dir, within, keys.clone())? {
        Node::Rpf9Dir(rpf, dir) => {
            let prefix = within.trim_end_matches('/');
            let top = if dir.is_empty() { prefix } else { prefix[..prefix.len() - dir.len()].trim_end_matches('/') };
            return find_rpf9(&[(top.to_owned(), rpf, dir)], &needle);
        }
        Node::Dir(dir)
            if openrage_app::detect::game_of(game_dir, &["gta6"]) == Some(openrage_app::batch::Game::Gta6) =>
        {
            let mut found = Vec::new();
            collect_rpfs(&dir, &mut found);
            let mut starts = Vec::new();
            for path in found.into_iter().filter(|p| rage_rpf::Rpf9::file_is_rpf9(p)) {
                let rel = path.strip_prefix(game_dir).unwrap_or(&path).to_string_lossy().replace('\\', "/");
                // Asked one after the other: the first loads the keys.
                match rage_rpf::Rpf9::open(&path) {
                    Ok(rpf) if rpf.is_native() => starts.push((rel, Arc::new(rpf), String::new())),
                    Ok(_) => eprintln!("warning: {rel}: its table cannot be read"),
                    Err(e) => eprintln!("warning: {e}"),
                }
            }
            return find_rpf9(&starts, &needle);
        }
        _ => {}
    }
    let starts = search_roots(game_dir, within, keys)?;

    let started = Instant::now();
    let results: Vec<(Vec<String>, usize)> = starts
        .par_iter()
        .map(|(prefix, root)| {
            let mut hits = Vec::new();
            let mut scanned = 0usize;
            root.walk(prefix, &mut |p| {
                scanned += 1;
                if needle.fits(p) {
                    hits.push(p.to_owned());
                }
            });
            (hits, scanned)
        })
        .collect();

    let mut total = 0;
    let mut hits = 0;
    for (h, n) in results {
        total += n;
        hits += h.len();
        h.iter().for_each(|p| outln!("{p}"));
    }
    eprintln!("{hits} matches in {total} entries ({:.1}s)", started.elapsed().as_secs_f32());
    Ok(())
}

/// A folder in an archive of any game but GTA VI, below which `find` looks.
enum Root {
    Gta5(Arc<Rpf7>, EntryId),
    /// (RPF8 archives have no folders of their own: a path in the archive.)
    Rdr2(Arc<Rpf8>, String),
    Gta4(Arc<Gta4Archive>, Gta4EntryId),
}

impl Root {
    /// The top of the archive file at `path`.
    fn open(path: &Path, keys: Option<Arc<GtaVKeys>>) -> Result<Self, RpfError> {
        if Gta4Archive::file_is_gta4(path) {
            return Ok(Self::Gta4(Arc::new(Gta4Archive::open_default(path)?), Gta4Archive::ROOT));
        }
        if Rpf8::file_is_rpf8(path) {
            return Ok(Self::Rdr2(Arc::new(Rpf8::open_default(path)?), String::new()));
        }
        Ok(Self::Gta5(Arc::new(Rpf7::open(path, keys)?), Rpf7::ROOT))
    }

    /// Calls `visit` with the path of every file and folder below, those of nested archives included.
    fn walk(&self, prefix: &str, visit: &mut dyn FnMut(&str)) {
        match self {
            Self::Gta5(rpf, dir) => {
                vfs::walk(rpf, *dir, prefix, true, &mut |_, _, p| visit(p), &mut |e| eprintln!("warning: {e}"));
            }
            Self::Gta4(archive, dir) => vfs::walk_gta4(archive, *dir, prefix, &mut |_, p| visit(p)),
            Self::Rdr2(rpf, dir) => walk_rpf8(rpf, dir, prefix, 0, visit),
        }
    }
}

/// The files and folders of an RDR2 archive below its folder `dir` (which is at `prefix`), and those of the
/// archives in it.
fn walk_rpf8(rpf: &Rpf8, dir: &str, prefix: &str, depth: u8, visit: &mut dyn FnMut(&str)) {
    let Some(entries) = rpf.entries() else {
        return eprintln!("warning: {prefix}: its table cannot be read without the keys (`openrage rdr2-keys`)");
    };
    let below = if dir.is_empty() { String::new() } else { format!("{dir}/") };
    let mut folders = std::collections::HashSet::new();
    for (i, e) in entries.iter().enumerate() {
        let name = rpf.entry_name(i);
        if !name.get(..below.len()).is_some_and(|start| start.eq_ignore_ascii_case(&below)) {
            continue;
        }
        let name = &name[below.len()..];
        for (end, _) in name.match_indices('/') {
            if folders.insert(name[..end].to_ascii_lowercase()) {
                visit(&format!("{prefix}/{}", &name[..end]));
            }
        }
        let path = format!("{prefix}/{name}");
        visit(&path);
        if e.ext_id == 0 && depth < rage_rpf::MAX_NESTING {
            match rpf.open_child(e) {
                Ok(child) => walk_rpf8(&child, "", &path, depth + 1, visit),
                Err(e) => eprintln!("warning: {path}: {e}"),
            }
        }
    }
}

/// Where `find` starts for the folder `within`: that folder of an archive, or every archive below it on disk.
fn search_roots(game_dir: &Path, within: &str, keys: Option<Arc<GtaVKeys>>) -> Result<Vec<(String, Root)>> {
    let prefix = within.trim_end_matches('/').to_owned();
    let dir = match vfs::resolve(game_dir, within, keys.clone())? {
        Node::ArchiveDir(rpf, dir) => return Ok(vec![(prefix, Root::Gta5(rpf, dir))]),
        Node::Rpf8Dir(rpf, dir) => return Ok(vec![(prefix, Root::Rdr2(rpf, dir))]),
        Node::Gta4Dir(archive, dir) => return Ok(vec![(prefix, Root::Gta4(archive, dir))]),
        Node::Dir(dir) => dir,
        _ => bail!("{within} is not a directory"),
    };
    let mut found = Vec::new();
    openrage_app::detect::collect_archives(&dir, &["rpf", "img"], &mut found);
    // (Other files are called .img as well.)
    found.retain(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("rpf")) || Gta4Archive::file_is_gta4(p));
    let open = |path: PathBuf| {
        let rel = path.strip_prefix(game_dir).unwrap_or(&path).to_string_lossy().replace('\\', "/");
        Root::open(&path, keys.clone()).map(|root| (rel, root)).inspect_err(|e| eprintln!("warning: {e}")).ok()
    };
    Ok(found.into_iter().filter_map(open).collect())
}

/// What `find` looks for: a part of the name, or with `*` and `?` the whole name or the end of the path.
enum Needle {
    Part(String),
    Pattern(rage_index::Pattern),
}

impl Needle {
    fn new(text: &str) -> Self {
        rage_index::Pattern::parse(text).map_or_else(|| Self::Part(text.to_ascii_lowercase()), Self::Pattern)
    }

    fn fits(&self, path: &str) -> bool {
        match self {
            Self::Part(part) => path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase().contains(part),
            Self::Pattern(pattern) => pattern.matches(path),
        }
    }
}

/// `find` in GTA VI archives and those inside them, below a folder of each.
fn find_rpf9(starts: &[(String, Arc<rage_rpf::Rpf9>, String)], needle: &Needle) -> Result<()> {
    fn walk(prefix: &str, rpf: &rage_rpf::Rpf9, dir: &str, needle: &Needle) -> (usize, usize) {
        let entries = match rpf.entries() {
            Ok(entries) => entries,
            Err(e) => {
                eprintln!("warning: {e}");
                return (0, 0);
            }
        };
        let below = if dir.is_empty() { String::new() } else { format!("{dir}/") };
        entries
            .par_iter()
            .map(|e| {
                let name = rpf.entry_name(e);
                if !name.get(..below.len()).is_some_and(|start| start.eq_ignore_ascii_case(&below)) {
                    return (0, 0);
                }
                let path = format!("{prefix}/{name}");
                let mut found = (0, 1);
                if needle.fits(&path) {
                    outln!("{path}");
                    found.0 = 1;
                }
                if rpf.is_archive(e) {
                    match rpf.open_child(e) {
                        Ok(child) => {
                            let inside = walk(&path, &child, "", needle);
                            found = (found.0 + inside.0, found.1 + inside.1);
                        }
                        Err(e) => eprintln!("warning: {e}"),
                    }
                }
                found
            })
            .reduce(|| (0, 0), |a, b| (a.0 + b.0, a.1 + b.1))
    }
    let started = Instant::now();
    let (hits, total) = starts
        .iter()
        .map(|(prefix, rpf, dir)| walk(prefix, rpf, dir, needle))
        .fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    eprintln!("{hits} matches in {total} entries ({:.1}s)", started.elapsed().as_secs_f32());
    Ok(())
}

pub(crate) fn cmd_archetype(game_dir: &Path, name: &str, keys: Option<Arc<GtaVKeys>>) -> Result<()> {
    use openrage_app::world;
    let world = world::load(game_dir, keys)?;
    let files = world::files(game_dir)?;
    let Some(chain) = world::texture_chain(&world, &files, name) else {
        bail!("no archetype {name} with a texture dictionary in the game's .ytyp files");
    };
    for (i, step) in chain.iter().enumerate() {
        let file = step.file.as_deref().unwrap_or("(no .ytd of this name in the game)");
        outln!("{}{:<24} {file}", if i == 0 { "own    " } else { "parent " }, step.dictionary);
    }
    if chain.len() == 1 && world.parents.is_empty() {
        eprintln!("note: this game's files list no dictionaries above another");
    }
    Ok(())
}

/// The folder name of the copy of a file at `vpath`: the archive it lies in (its path, with `__` between folders).
fn copy_folder(vpath: &str, taken: &mut std::collections::HashSet<String>) -> String {
    let parent = vpath.rsplit_once('/').map_or("", |(parent, _)| parent);
    let base = if parent.is_empty() { "game".to_owned() } else { parent.replace('/', "__") };
    let mut label = base.clone();
    for n in 2.. {
        if taken.insert(label.to_ascii_lowercase()) {
            break;
        }
        label = format!("{base}.{n}");
    }
    label
}

/// Every copy of the file `name` that the search index knows, by the path it has in the game.
fn copies_of(index: &rage_index::Index, name: &str) -> Result<Vec<String>> {
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    let query = if ext.is_empty() { stem.to_owned() } else { format!("{stem} ext:{ext}") };
    let results = index.search(&query, 1_000_000, None)?;
    let mut found: Vec<String> = results
        .hits
        .into_iter()
        .filter(|h| h.name.eq_ignore_ascii_case(name) && !h.kind.is_container())
        .map(|h| h.vpath)
        .collect();
    found.sort();
    found.dedup();
    Ok(found)
}

pub(crate) fn cmd_copies(
    game_dir: &Path,
    name: &str,
    out: &Path,
    format: &str,
    keys: Option<Arc<GtaVKeys>>,
) -> Result<()> {
    if name.contains('/') || name.contains('\\') {
        bail!("{name:?} is a path: give the file name only (`openrage extract` takes a path)");
    }
    let index = searchable_index(game_dir, None)?;
    let found = copies_of(&index, name)?;
    if found.is_empty() {
        bail!("no file named {name} in the search index");
    }
    let mut taken = std::collections::HashSet::new();
    let mut failed = 0;
    for vpath in &found {
        let folder = out.join(copy_folder(vpath, &mut taken));
        outln!("{}  <-  {vpath}", folder.display());
        if let Err(e) = cmd_extract_paths(game_dir, std::slice::from_ref(vpath), &folder, false, format, keys.clone()) {
            eprintln!("warning: {vpath}: {e:#}");
            failed += 1;
        }
    }
    outln!("{} copies of {name}, {failed} failed", found.len());
    extraction_result(failed)
}

#[cfg(test)]
mod tests {
    use super::copy_folder;

    #[test]
    fn a_copy_is_named_after_its_archive_and_two_of_one_archive_differ() {
        let mut taken = std::collections::HashSet::new();
        assert_eq!(copy_folder("a.rpf/b/c.rpf/x.ytd", &mut taken), "a.rpf__b__c.rpf");
        assert_eq!(copy_folder("x/dlc.rpf/p.rpf/x.ytd", &mut taken), "x__dlc.rpf__p.rpf");
        assert_eq!(copy_folder("A.rpf/b/C.rpf/x.ytd", &mut taken), "A.rpf__b__C.rpf.2");
        assert_eq!(copy_folder("loose.ytd", &mut taken), "game");
    }
}
