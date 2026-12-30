//! `openrage audio` on a GTA V audio data file (`.rel`, `.dat54` and the like).

use std::path::Path;
use std::sync::Arc;

use anyhow::{Result, bail};
use openrage_app::audiodata::{self, Query, Row};
use rage_crypto::GtaVKeys;
use rage_formats::audio::rel::Rel;

/// What to print about the file besides its summary.
pub(crate) enum AudioDataShow {
    Summary,
    /// The entries matching a search (all of them for an empty one).
    Entries(String),
    /// The content of the entries of this name.
    Entry(String),
}

impl AudioDataShow {
    pub(crate) fn new(entries: bool, find: Option<String>, entry: Option<String>) -> Self {
        match (entry, find) {
            (Some(name), _) => AudioDataShow::Entry(name),
            (None, Some(text)) => AudioDataShow::Entries(text),
            (None, None) if entries => AudioDataShow::Entries(String::new()),
            (None, None) => AudioDataShow::Summary,
        }
    }
}

pub(crate) fn cmd_audio_data(
    game_dir: &Path,
    path: &str,
    show: &AudioDataShow,
    keys: Option<Arc<GtaVKeys>>,
) -> Result<()> {
    let rel = audiodata::load(game_dir, keys, path)?;
    match show {
        AudioDataShow::Summary => {
            outln!("{}", audiodata::summary_text(&rel));
            outln!("--entries lists the entries, --find TEXT searches them, --entry NAME shows one.");
        }
        AudioDataShow::Entries(text) => print_entries(&rel, text),
        AudioDataShow::Entry(name) => print_entry(&rel, name)?,
    }
    Ok(())
}

fn matching(rel: &Rel, text: &str) -> Vec<Row> {
    let query = Query::new(text);
    audiodata::rows(rel).into_iter().filter(|r| query.matches(rel, r)).collect()
}

fn print_entries(rel: &Rel, text: &str) {
    let rows = matching(rel, text);
    for r in &rows {
        outln!("{:<40}  {}", r.name, r.info);
    }
    outln!("{} of {} entries", rows.len(), rel.entries.len());
}

/// Prints the entries called `name` exactly: by their name, or by the hash it stands for.
fn print_entry(rel: &Rel, name: &str) -> Result<()> {
    let wanted = name.trim().to_ascii_lowercase();
    let hash_of = |r: &Row| rel.entries.get(r.index).map(|e| e.hash);
    let exact = |r: &Row| r.name.to_ascii_lowercase() == wanted || hash_of(r) == Some(audiodata::name_hash(&wanted));
    let rows: Vec<Row> = audiodata::rows(rel).into_iter().filter(exact).collect();
    if rows.is_empty() {
        bail!("no entry called {name}; --find {name} searches the names");
    }
    for (i, r) in rows.iter().enumerate() {
        let gap = if i > 0 { "\n" } else { "" };
        outln!("{gap}{}", audiodata::entry_text(rel, r.index).trim_end());
    }
    Ok(())
}
