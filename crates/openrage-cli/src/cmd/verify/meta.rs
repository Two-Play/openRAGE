//! `openrage verify --meta`: metadata files read as XML, and PSO files converted back.

use super::*;
use std::collections::BTreeMap;

/// Per worker: files and bytes of XML by extension, errors, files with unreadable parts.
#[derive(Default)]
struct MetaStats {
    counts: BTreeMap<String, (usize, usize)>,
    errors: Vec<String>,
    problems: Vec<String>,
}

impl CheckStats for MetaStats {
    fn merge(&mut self, other: MetaStats) {
        for (k, v) in other.counts {
            let e = self.counts.entry(k).or_default();
            e.0 += v.0;
            e.1 += v.1;
        }
        self.errors.extend(other.errors);
        self.problems.extend(other.problems);
    }

    fn take_errors(&mut self) -> Vec<String> {
        std::mem::take(&mut self.errors)
    }
}

fn check_meta(a: &Rpf7, id: EntryId, p: &str, s: &mut MetaStats) {
    let name = &a.entry(id).name;
    let ext = name.rsplit('.').next().unwrap_or_default().to_ascii_lowercase();
    let result = a.read(id).map_err(anyhow::Error::from).and_then(|d| openrage_app::metadata::from_bytes(&d));
    let c = s.counts.entry(ext).or_insert((0, 0));
    c.0 += 1;
    match result {
        Ok(x) => {
            c.1 += x.text.len();
            if let Some(e) = x.errors.first() {
                s.problems.push(format!("{p}: {} problems, first: {e}", x.errors.len()));
            }
        }
        Err(e) => s.errors.push(format!("{p}: {e:#}")),
    }
}

pub(crate) fn cmd_verify_meta(game_dir: &Path, within: &str, keys: Option<Arc<GtaVKeys>>) -> Result<()> {
    let starts = archive_roots(game_dir, within, keys)?;
    let started = Instant::now();
    let (mut t, errors) = check_entries(&starts, |e| openrage_app::metadata::is_metadata(&e.name), check_meta);
    t.problems.sort();
    print_failures(&errors, 30);
    for e in t.problems.iter().take(30) {
        outln!("PART {e}");
    }
    for (ext, (n, bytes)) in &t.counts {
        outln!("  .{ext:<5} {n:>6} files, {} of XML", human(*bytes as u64));
    }
    let total: usize = t.counts.values().map(|c| c.0).sum();
    outln!(
        "{total} metadata files, {} errors, {} with unreadable parts ({:.1}s)",
        errors.len(),
        t.problems.len(),
        started.elapsed().as_secs_f32()
    );
    if !errors.is_empty() || !t.problems.is_empty() {
        bail!("{} errors, {} partial", errors.len(), t.problems.len());
    }
    Ok(())
}

/// What converting one PSO file to XML and back gave.
pub(crate) enum PsoRoundTrip {
    /// The same bytes.
    Identical,
    /// Other bytes that read back to the same XML.
    SameXml,
    /// The original has parts that cannot be read, so its XML is incomplete.
    Unreadable,
    /// The original reads, but uses something the writer does not do yet.
    Unsupported,
}

/// Converts a PSO file to XML and back, and compares.
pub(crate) fn pso_round_trip(data: &[u8], rdr2: bool) -> Result<PsoRoundTrip, String> {
    use rage_formats::pso;
    let parse = |d: &[u8]| if rdr2 { pso::parse_rdr2(d) } else { pso::parse(d) };
    let original = parse(data).map_err(|e| e.to_string())?;
    let (xml, problems) = original.to_xml_with_limit(1 << 30);
    if !problems.is_empty() {
        return Ok(PsoRoundTrip::Unreadable);
    }
    let written = original.from_xml(&xml).map_err(|e| format!("writing: {e}"))?;
    if written == data {
        return Ok(PsoRoundTrip::Identical);
    }
    let (again, problems) = parse(&written).map_err(|e| format!("reading back: {e}"))?.to_xml_with_limit(1 << 30);
    if let Some(p) = problems.first() {
        return Err(format!("reading back: {p}"));
    }
    if again != xml {
        let line = xml.lines().zip(again.lines()).position(|(a, b)| a != b).unwrap_or(0);
        let show = |t: &str| t.lines().nth(line).unwrap_or("(end)").trim().chars().take(120).collect::<String>();
        return Err(format!("XML differs at line {}: {} → {}", line + 1, show(&xml), show(&again)));
    }
    Ok(PsoRoundTrip::SameXml)
}

/// Converts a meta resource (RDR2 `.ymap`, `.ytyp`) to XML and back, and compares.
pub(crate) fn meta_round_trip(res: &rage_resource::Resource) -> Result<PsoRoundTrip, String> {
    use rage_formats::meta;
    let original = meta::parse(res).map_err(|e| e.to_string())?;
    let (xml, problems) = original.to_xml();
    if !problems.is_empty() {
        return Ok(PsoRoundTrip::Unreadable);
    }
    let written = match original.from_xml(&xml).and_then(|m| m.to_resource()) {
        Ok(w) => w,
        Err(meta::MetaError::Unsupported(_)) => return Ok(PsoRoundTrip::Unsupported),
        Err(e) => return Err(format!("writing: {e}")),
    };
    if written.system == res.system && written.graphics == res.graphics {
        return Ok(PsoRoundTrip::Identical);
    }
    let (again, problems) = meta::parse(&written).map_err(|e| format!("reading back: {e}"))?.to_xml();
    if let Some(p) = problems.first() {
        return Err(format!("reading back: {p}"));
    }
    if again != xml {
        let line = xml.lines().zip(again.lines()).position(|(a, b)| a != b).unwrap_or(0);
        let show = |t: &str| t.lines().nth(line).unwrap_or("(end)").trim().chars().take(120).collect::<String>();
        return Err(format!("XML differs at line {}: {} → {}", line + 1, show(&xml), show(&again)));
    }
    Ok(PsoRoundTrip::SameXml)
}

check_stats! {
    /// Per worker: PSO files identical, with the same XML, not fully readable.
    PsoCounts {
        same: usize,
        xml: usize,
        unreadable: usize,
    }
}

fn check_pso(a: &Rpf7, id: EntryId, p: &str, c: &mut PsoCounts) {
    let data = match a.read(id) {
        Ok(d) => d,
        Err(err) => return c.errors.push(format!("{p}: {err}")),
    };
    if !rage_formats::pso::is_pso(&data) {
        return;
    }
    match pso_round_trip(&data, false) {
        Ok(PsoRoundTrip::Identical) => c.same += 1,
        Ok(PsoRoundTrip::SameXml) => c.xml += 1,
        Ok(PsoRoundTrip::Unreadable | PsoRoundTrip::Unsupported) => c.unreadable += 1,
        Err(err) => c.errors.push(format!("{p}: {err}")),
    }
}

pub(crate) fn cmd_verify_pso_rebuild(game_dir: &Path, within: &str, keys: Option<Arc<GtaVKeys>>) -> Result<()> {
    let starts = archive_roots(game_dir, within, keys)?;
    let started = Instant::now();
    let (t, errors) = check_entries(
        &starts,
        |e| {
            !(e.is_dir() || e.is_archive() || e.resource_version().is_some())
                && openrage_app::metadata::is_metadata(&e.name)
        },
        check_pso,
    );
    print_failures(&errors, 40);
    outln!(
        "{} PSO files: {} identical, {} with other bytes but the same XML, {} not fully readable \
         (skipped), {} errors ({:.1}s)",
        t.same + t.xml + t.unreadable + errors.len(),
        t.same,
        t.xml,
        t.unreadable,
        errors.len(),
        started.elapsed().as_secs_f32()
    );
    if !errors.is_empty() {
        bail!("{} PSO files do not convert back", errors.len());
    }
    Ok(())
}
