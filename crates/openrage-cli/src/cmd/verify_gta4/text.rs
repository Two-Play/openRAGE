//! `openrage verify --text` for GTA IV: text tables, placement files and script headers.

use super::*;

/// What `cmd_verify_gta4_text` counts.
#[derive(Default)]
struct TextTotals {
    tables: usize,
    strings: usize,
    placements: usize,
    records: usize,
    scripts: usize,
    lossy: usize,
    errors: Vec<String>,
}

/// A text table converts to text and back to the same tables; returns the tables and their strings.
fn gxt_round_trip(data: &[u8]) -> Result<(usize, usize)> {
    use rage_formats::gxt;
    let t = gxt::parse(data)?;
    let text = gxt::to_text(&t, |_| None);
    let back = gxt::parse(&gxt::write(&gxt::from_text(&text)?))?;
    anyhow::ensure!(back == t, "text form does not convert back identically");
    Ok((t.len(), t.iter().map(|t| t.entries.len()).sum()))
}

impl TextTotals {
    fn add_table(&mut self, path: &str, data: &[u8]) {
        match gxt_round_trip(data) {
            Ok((tables, strings)) => {
                self.tables += tables;
                self.strings += strings;
            }
            Err(e) => self.errors.push(format!("{path}: {e:#}")),
        }
    }

    /// A placement file's text converts back byte for byte.
    fn add_placement(&mut self, game_dir: &Path, path: &str, data: Result<Vec<u8>>) {
        self.placements += 1;
        match data.and_then(|d| openrage_app::gta4::wpl_round_trip(Some(game_dir), &d)) {
            Ok((n, l)) => {
                self.records += n;
                self.lossy += l;
            }
            Err(e) => self.errors.push(format!("{path}: {e:#}")),
        }
    }

    /// A placement file, or a script whose header must read.
    fn add_archive_entry(&mut self, game_dir: &Path, a: &Gta4Archive, id: Gta4EntryId, p: &str) {
        let lower = a.entry(id).name.to_ascii_lowercase();
        if lower.ends_with(".wpl") {
            self.add_placement(game_dir, p, a.read(id).map_err(anyhow::Error::from));
        } else if lower.ends_with(".sco") {
            self.scripts += 1;
            if a.read(id).ok().and_then(|d| rage_formats::sco::header(&d)).is_none() {
                self.errors.push(format!("{p}: not a script"));
            }
        }
    }
}

/// Text tables and placement files on disk.
fn check_gta4_text_on_disk(game_dir: &Path, dir: &Path, t: &mut TextTotals) -> Result<()> {
    let mut disk = Vec::new();
    collect_archives(dir, &["gxt", "wpl"], &mut disk);
    for p in &disk {
        let rel = p.strip_prefix(game_dir).unwrap_or(p).to_string_lossy().replace('\\', "/");
        let data = fs::read(p)?;
        if rel.to_ascii_lowercase().ends_with(".gxt") {
            t.add_table(&rel, &data);
        } else {
            t.add_placement(game_dir, &rel, Ok(data));
        }
    }
    Ok(())
}

/// Reads every GTA IV text table (`.gxt`: to text and back, identical), every
/// placement file (`.wpl`, on disk and in archives) and every script header (`.sco`).
pub(crate) fn cmd_verify_gta4_text(game_dir: &Path, within: &str) -> Result<()> {
    let started = Instant::now();
    let dir = match vfs::resolve(game_dir, within, None)? {
        Node::Dir(d) => d,
        _ => bail!("{within} is not a folder"),
    };
    let mut t = TextTotals::default();
    check_gta4_text_on_disk(game_dir, &dir, &mut t)?;
    let (starts, open_errors) = gta4_starts(game_dir, within)?;
    t.errors.extend(open_errors);
    for (prefix, a, root) in &starts {
        vfs::walk_gta4(a, *root, prefix, &mut |id, p| t.add_archive_entry(game_dir, a, id, p));
    }
    print_failures(&t.errors, 50);
    outln!(
        "placement files: text converts back byte for byte; {} records keep leftover bytes only through the original",
        t.lossy
    );
    outln!(
        "{} text tables ({} strings), {} placement files ({} records), {} scripts, {} errors ({:.1}s)",
        t.tables,
        t.strings,
        t.placements,
        t.records,
        t.scripts,
        t.errors.len(),
        started.elapsed().as_secs_f32()
    );
    fail_on_errors(&t.errors)
}
