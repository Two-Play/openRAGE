//! `openrage verify --meta` and `--rebuild` for GTA VI: metadata as XML and
//! back, and resources as extracted files.

use super::*;
use rage_rpf::Rpf9;
use rage_rpf::rpf9::loose::{TRAILER_LEN, Trailer};

/// A file of an archive.
type File6 = (Arc<Rpf9>, usize);

check_stats! {
    Gta6Stats {
        resources: usize,
        bytes: u64,
        meta: usize,
        values: usize,
        fixed: usize,
        problems: usize,
        other: usize,
    }
}

/// The files of an archive below `dir`, those of the archives inside too.
fn collect(rpf: &Arc<Rpf9>, dir: &str, out: &mut Vec<File6>, errors: &mut Vec<String>) {
    let entries = match rpf.entries() {
        Ok(entries) => entries,
        Err(e) => return errors.push(format!("{}: {e}", rpf.display_name())),
    };
    let prefix = if dir.is_empty() { String::new() } else { format!("{}/", dir.to_ascii_lowercase()) };
    for (i, e) in entries.iter().enumerate() {
        if !prefix.is_empty() && !rpf.entry_name(e).to_ascii_lowercase().starts_with(&prefix) {
            continue;
        }
        if !rpf.is_archive(e) {
            out.push((Arc::clone(rpf), i));
            continue;
        }
        match rpf.open_child(e) {
            Ok(child) => collect(&Arc::new(child), "", out, errors),
            Err(e) => errors.push(e.to_string()),
        }
    }
}

/// Whether a file is metadata by its name; the audio data of this game is not read.
fn is_metadata(name: &str) -> bool {
    openrage_app::metadata::is_metadata(name) && !openrage_app::audiodata::is_audio_data(name)
}

/// Of the files that `meta` is about, `count` spread evenly, and how many there are.
/// Metadata is told by its name here, so files without a known type are left out.
fn spread(files: Vec<File6>, meta: bool, count: usize) -> (Vec<File6>, usize) {
    let wanted = |(rpf, i): &File6| {
        let Ok(entries) = rpf.entries() else { return false };
        let entry = &entries[*i];
        if meta { is_metadata(&rpf.entry_name(entry)) } else { rpf.resource_parts(entry).is_some() }
    };
    let files: Vec<File6> = files.into_iter().filter(wanted).collect();
    let all = files.len();
    (even(all, count).map(|i| (Arc::clone(&files[i].0), files[i].1)).collect(), all)
}

/// `count` of `all` positions, evenly apart.
fn even(all: usize, count: usize) -> impl Iterator<Item = usize> {
    let count = count.min(all);
    (0..count).map(move |i| i * all / count)
}

/// Whether a resource comes back from the file it is extracted to: the same data and facts.
fn check_resource(rpf: &Rpf9, i: usize, s: &mut Gta6Stats) -> Result<()> {
    let entry = &rpf.entries()?[i];
    let Some(trailer) = rpf.trailer(entry)? else { return Ok(()) };
    let bytes = rpf.copy_to(entry, &mut std::io::sink())?;
    s.resources += 1;
    s.bytes += bytes;
    if Trailer::decode(&trailer.encode(), bytes + TRAILER_LEN as u64) != Some(trailer) {
        bail!("{bytes} bytes do not fit the flags {:#x} and {:#x}", trailer.system_flags, trailer.graphics_flags);
    }
    Ok(())
}

/// Converts a metadata file to XML and, with `rebuild`, checks every value.
fn check_meta(rpf: &Rpf9, i: usize, rebuild: bool, s: &mut Gta6Stats) -> Result<()> {
    let entry = &rpf.entries()?[i];
    let name = rpf.entry_name(entry);
    // Files without a known type are metadata by their magic.
    let magic = || rpf.read_start(entry, 4).is_ok_and(|b| b.starts_with(b"PSIN") || b.starts_with(b"RBF0"));
    let wanted = is_metadata(&name) || (rpf.resource_parts(entry).is_none() && magic());
    if !wanted {
        return Ok(());
    }
    s.meta += 1;
    let xml = openrage_app::metadata::from_rpf9(rpf, i)?;
    s.problems += xml.errors.len();
    if !rebuild {
        return Ok(());
    }
    if !openrage_app::metadata::can_edit(rpf, i)? {
        s.other += 1;
        return Ok(());
    }
    let (data, changes) = openrage_app::metadata::edit_gta6(&openrage_app::rpf9::file(rpf, i)?, &xml.text)?;
    let mut before = rpf.read(entry)?;
    before.extend(rpf.trailer(entry)?.iter().flat_map(Trailer::encode));
    if data != before || !changes.is_empty() {
        bail!("the unchanged XML changes the file");
    }
    let checked = openrage_app::metadata::check_rpf9(rpf, i)?;
    s.values += checked.values;
    s.fixed += checked.fixed.len();
    if let Some(first) = checked.fixed.first() {
        outln!("{}/{name}: {} values cannot be changed, first: {first}", rpf.display_name(), checked.fixed.len());
    }
    Ok(())
}

pub(crate) fn cmd_verify_gta6_files(
    game_dir: &Path,
    within: &str,
    (meta, rebuild): (bool, bool),
    sample: Option<usize>,
) -> Result<()> {
    let started = Instant::now();
    let (mut files, mut errors) = (Vec::new(), Vec::new());
    match vfs::resolve(game_dir, within, None)? {
        Node::Rpf9Dir(rpf, dir) => collect(&rpf, &dir, &mut files, &mut errors),
        Node::Rpf9File(rpf, i) => files.push((rpf, i)),
        Node::Dir(dir) => {
            let mut found = Vec::new();
            collect_rpfs(&dir, &mut found);
            for path in found.iter().filter(|p| Rpf9::file_is_rpf9(p)) {
                match Rpf9::open(path) {
                    Ok(rpf) => collect(&Arc::new(rpf), "", &mut files, &mut errors),
                    Err(e) => errors.push(e.to_string()),
                }
            }
        }
        _ => bail!("{within}: not a GTA VI archive"),
    }
    if let Some(count) = sample {
        let all;
        (files, all) = spread(files, meta, count);
        outln!("Sample: {} of {all} files ({:.1}s to list them)", files.len(), started.elapsed().as_secs_f32());
    }
    let stats: Vec<Gta6Stats> = files
        .par_iter()
        .map(|(rpf, i)| {
            let mut s = Gta6Stats::default();
            let checked = if meta { check_meta(rpf, *i, rebuild, &mut s) } else { check_resource(rpf, *i, &mut s) };
            if let Err(e) = checked {
                let name = rpf.entries().map(|es| rpf.entry_name(&es[*i])).unwrap_or_default();
                s.errors.push(format!("{}/{name}: {e:#}", rpf.display_name()));
            }
            s
        })
        .collect();
    let (total, errors) = merge_checked(stats, errors);
    print_failures(&errors, 40);
    if meta {
        outln!("{} metadata files, {} parts not readable", total.meta, total.problems);
        if rebuild {
            outln!(
                "{} values would be written as stored, {} cannot be changed; {} files of another layout (text, PSO) left out",
                total.values,
                total.fixed,
                total.other
            );
        }
    } else {
        outln!("{} resources ({}) keep their data, flags and names as files", total.resources, human(total.bytes));
    }
    outln!("{} errors ({:.1}s)", errors.len(), started.elapsed().as_secs_f32());
    if !errors.is_empty() {
        bail!("verification found {} errors", errors.len());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::even;

    #[test]
    fn a_sample_is_spread_over_all_files() {
        assert_eq!(even(10, 3).collect::<Vec<_>>(), [0, 3, 6]);
        assert_eq!(even(2, 5).collect::<Vec<_>>(), [0, 1]);
        assert_eq!(even(0, 5).count(), 0);
    }
}
