//! GTA V's audio data files (`*.rel`, `*.dat151` and the like) as text: what the preview and the command line show.

use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
use rage_core::hash::joaat;
use rage_crypto::GtaVKeys;
use rage_formats::audio::rel::{Description, Entry, Rel};

/// Extensions only GTA V's audio data has. (`x.dat54` and `x.dat54.rel` are of the same format.)
const EXTENSIONS: &[&str] = &["rel", "dat4", "dat10", "dat54", "dat149", "dat150", "dat151"];

/// Whether a file name is an audio data file, whatever the game. Of `.dat15` only the game tells, see [`in_gta5`].
pub fn is_audio_data(name: &str) -> bool {
    EXTENSIONS.contains(&crate::formats::extension(name).as_str())
}

/// Whether the file called `name` is audio data in GTA V. GTA IV has `.dat15` files too, of another format.
pub fn in_gta5(name: &str) -> bool {
    is_audio_data(name) || crate::formats::extension(name) == "dat15"
}

/// Whether a loose file is audio data, where the game it is from is not known.
pub fn is_audio_file(path: &Path) -> bool {
    let name = path.to_string_lossy();
    is_audio_data(&name) || (in_gta5(&name) && std::fs::read(path).is_ok_and(|data| Rel::parse(&data).is_ok()))
}

/// Makes the names known that an audio data file refers to by hash: those that lie next to it
/// (`game.dat151.nametable` for `game.dat151.rel` and `game.dat151`), then those of the game's index. Only few of its
/// entries have names in the file itself.
pub fn register_names(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, vpath: &str) {
    if !in_gta5(vpath) {
        return;
    }
    let end = vpath.len() - if crate::formats::extension(vpath) == "rel" { ".rel".len() } else { 0 };
    if let Ok(table) = crate::audio::read(game_dir, keys, &format!("{}.nametable", &vpath[..end])) {
        let names = table.split(|b| *b == 0).filter_map(|n| std::str::from_utf8(n).ok());
        rage_formats::names::register(names.filter(|n| !n.is_empty()));
    }
    crate::world::register_names(game_dir);
}

/// Reads an audio data file of the game (mods included).
pub fn load(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, vpath: &str) -> Result<Rel> {
    register_names(game_dir, keys.clone(), vpath);
    Ok(Rel::parse(&crate::audio::read(game_dir, keys, vpath)?)?)
}

/// The entry types with their counts, most frequent first.
pub fn type_counts(rel: &Rel) -> Vec<(String, usize)> {
    let label = |t: u8, name: Option<&str>| name.map_or_else(|| format!("type {t}"), str::to_owned);
    let mut counts: Vec<(String, usize)> = rel.type_counts().into_iter().map(|(t, n, c)| (label(t, n), c)).collect();
    counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    counts
}

/// Facts about the file as label and value: its kind, its entries and the most frequent entry types.
pub fn summary(rel: &Rel) -> Vec<(String, String)> {
    const SHOWN: usize = 8;
    let mut rows = vec![
        ("Content".to_owned(), format!("{} (type {})", rel.kind.name(), rel.type_number)),
        ("Entries".to_owned(), rel.entries.len().to_string()),
    ];
    if !rel.pack_names.is_empty() {
        rows.push(("Wave packs".to_owned(), rel.pack_names.len().to_string()));
    }
    let counts = type_counts(rel);
    if !counts.is_empty() {
        let mut shown: Vec<String> = counts.iter().take(SHOWN).map(|(name, n)| format!("{n} {name}")).collect();
        if counts.len() > SHOWN {
            shown.push(format!("… and {} more types", counts.len() - SHOWN));
        }
        rows.push(("Entry types".to_owned(), shown.join(", ")));
    }
    rows
}

/// One entry in a list: its name (or `hash_XXXXXXXX`) and what it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// Index into the file's entries.
    pub index: usize,
    pub name: String,
    /// Type and size, e.g. `SimpleSound · 14 bytes`.
    pub info: String,
}

fn row(rel: &Rel, index: usize, entry: &Entry) -> Row {
    let label = rel.type_label(entry);
    let size = format!("{} bytes", entry.len);
    let info = if label.is_empty() { size } else { format!("{label} · {size}") };
    Row { index, name: rel.entry_name(entry), info }
}

/// The rows of all entries, in the file's order.
pub fn rows(rel: &Rel) -> Vec<Row> {
    rel.entries.iter().enumerate().map(|(i, e)| row(rel, i, e)).collect()
}

/// What a search looks for: text in the name or type, or the entry a name hashes to.
pub struct Query {
    text: String,
    hash: Option<u32>,
}

/// The hash typed text stands for: `0xXXXXXXXX` or `hash_XXXXXXXX` itself, else the hash of the text as a name.
pub fn name_hash(text: &str) -> u32 {
    let text = text.trim().to_ascii_lowercase();
    let hex = text.strip_prefix("0x").or_else(|| text.strip_prefix("hash_"));
    hex.and_then(|h| u32::from_str_radix(h, 16).ok()).unwrap_or_else(|| joaat(&text))
}

impl Query {
    pub fn new(query: &str) -> Self {
        let text = query.trim().to_ascii_lowercase();
        let hash = (!text.is_empty()).then(|| name_hash(&text));
        Query { text, hash }
    }

    /// Whether the entry `row` stands for matches: an empty search matches everything.
    pub fn matches(&self, rel: &Rel, row: &Row) -> bool {
        self.text.is_empty()
            || row.name.to_ascii_lowercase().contains(&self.text)
            || row.info.to_ascii_lowercase().contains(&self.text)
            || rel.entries.get(row.index).is_some_and(|e| Some(e.hash) == self.hash)
    }
}

/// A classic hex dump: offset, sixteen bytes, their text.
fn hex_dump(bytes: &[u8], out: &mut String) {
    for (i, line) in bytes.chunks(16).enumerate() {
        let hex: Vec<String> = line.iter().map(|b| format!("{b:02X}")).collect();
        let text: String = line.iter().map(|&b| if b.is_ascii_graphic() { b as char } else { '.' }).collect();
        let _ = writeln!(out, "{:04X}  {:<47}  {text}", i * 16, hex.join(" "));
    }
}

fn fields_text(d: &Description, out: &mut String) {
    let width = d.fields.iter().map(|f| f.name.chars().count()).max().unwrap_or(0);
    for f in &d.fields {
        let _ = writeln!(out, "{:<width$}  {}", f.name, f.value);
    }
}

fn references_text(d: &Description, out: &mut String) {
    if d.references.is_empty() {
        return;
    }
    out.push_str("\nReferences marked by the file:\n");
    for r in &d.references {
        let what = if r.pack { "wave pack" } else { "entry" };
        let name = if r.name.is_empty() { "(none)" } else { &r.name };
        let _ = writeln!(out, "+{:04X}  {what:<9}  {name}", r.offset);
    }
}

/// Everything about one entry: its decoded fields, or else what is known of it and its bytes.
pub fn entry_text(rel: &Rel, index: usize) -> String {
    /// More bytes than this are cut off in the dump.
    const DUMP: usize = 4096;
    let Some(entry) = rel.entries.get(index) else { return String::new() };
    let d = rel.describe(entry);
    let mut out = format!("{}\n", rel.entry_name(entry));
    let label = rel.type_label(entry);
    let kind = if label.is_empty() { String::new() } else { format!("{label} · ") };
    let _ = writeln!(out, "{kind}{} bytes · hash 0x{:08X}\n", entry.len, entry.hash);
    fields_text(&d, &mut out);
    if d.complete {
        return out;
    }
    references_text(&d, &mut out);
    let bytes = rel.bytes(entry);
    let note = if d.fields.is_empty() { "Not decoded" } else { "Only the header is decoded" };
    let _ = writeln!(out, "\n{note}; all {} bytes:", bytes.len());
    hex_dump(&bytes[..bytes.len().min(DUMP)], &mut out);
    if bytes.len() > DUMP {
        out.push_str("…\n");
    }
    out
}

/// The summary as lines of text (label, value), with every entry type.
pub fn summary_text(rel: &Rel) -> String {
    let mut out = String::new();
    for (label, value) in summary(rel).into_iter().filter(|(l, _)| l != "Entry types") {
        let _ = writeln!(out, "{:<12} {value}", format!("{label}:"));
    }
    let counts = type_counts(rel);
    if !counts.is_empty() {
        out.push_str("Entry types:\n");
    }
    for (name, n) in counts {
        let _ = writeln!(out, "  {n:>7}  {name}");
    }
    out
}

#[cfg(test)]
mod tests;
