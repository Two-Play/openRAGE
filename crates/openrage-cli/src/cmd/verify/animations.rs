//! `openrage verify --animations`: clip dictionaries of GTA V and GTA VI.

use super::*;
use rage_formats::clip;

/// A GTA VI clip dictionary: its archive and its entry.
type Clip6File = (Arc<rage_rpf::Rpf9>, usize);

/// Whether a value of a track does not add up: a rotation (format 1) that is
/// no unit quaternion, or a value that is not finite.
fn bad_value(v: &[f32; 4], format: u8) -> bool {
    if format == 1 {
        let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        !(0.99..=1.01).contains(&n)
    } else {
        v.iter().any(|x| !x.is_finite())
    }
}

/// The clip dictionaries of an archive and the archives inside.
fn collect_clip6(rpf: Arc<rage_rpf::Rpf9>, dir: &str, out: &mut Vec<Clip6File>, errors: &mut Vec<String>) {
    let entries = match rpf.entries() {
        Ok(entries) => entries,
        Err(e) => return errors.push(format!("{}: {e}", rpf.display_name())),
    };
    let prefix = if dir.is_empty() { String::new() } else { format!("{}/", dir.to_ascii_lowercase()) };
    for (i, e) in entries.iter().enumerate() {
        let name = rpf.entry_name(e).to_ascii_lowercase();
        if !name.starts_with(&prefix) {
            continue;
        }
        if name.ends_with(".#cd") {
            out.push((Arc::clone(&rpf), i));
        } else if rpf.is_archive(e) {
            collect_clip6_inside(&rpf, e, out, errors);
        }
    }
}

/// The clip dictionaries of an archive inside another.
fn collect_clip6_inside(
    rpf: &rage_rpf::Rpf9,
    e: &rage_rpf::rpf9::Entry,
    out: &mut Vec<Clip6File>,
    errors: &mut Vec<String>,
) {
    match rpf.open_child(e) {
        Ok(child) => collect_clip6(Arc::new(child), "", out, errors),
        Err(e) => errors.push(e.to_string()),
    }
}

/// Values checked and bad ones of one GTA VI animation, every seventh frame.
fn check_clip6_animation(a: &clip::Animation) -> Result<(usize, usize)> {
    let (mut values, mut bad) = (0, 0);
    for (t, track) in a.tracks.iter().enumerate() {
        for f in (0..a.frames).step_by(7) {
            let Some(v) = a.value(t, f as f32) else { bail!("a track without values") };
            values += 1;
            if bad_value(&v, track.format) {
                bad += 1;
            }
        }
    }
    Ok((values, bad))
}

/// Clips, animations, tracks, values checked and bad values of one GTA VI clip dictionary.
fn check_clip6((rpf, i): &Clip6File) -> Result<[usize; 5]> {
    let (system, graphics) = openrage_app::rpf9::resource(rpf, *i)?;
    let dict =
        openrage_app::anim::rpf9_clip_dictionary(rpf, &rage_resource::Resource { version: 0, system, graphics })?;
    let (mut tracks, mut values, mut bad) = (0, 0, 0);
    for a in &dict.animations {
        tracks += a.tracks.len();
        let (v, b) = check_clip6_animation(a)?;
        values += v;
        bad += b;
    }
    Ok([dict.clips.len(), dict.animations.len(), tracks, values, bad])
}

/// The path of a GTA VI clip dictionary in errors.
fn clip6_name((rpf, i): &Clip6File) -> String {
    let name = rpf.entries().ok().and_then(|es| es.get(*i).map(|e| rpf.entry_name(e)));
    format!("{}/{}", rpf.display_name(), name.unwrap_or_default())
}

/// Adds up the counts of the dictionaries read; the others go to `errors`.
fn sum_clip6(results: Vec<Result<[usize; 5], String>>, errors: &mut Vec<String>) -> [usize; 5] {
    let mut total = [0usize; 5];
    for r in results {
        match r {
            Ok(counts) => {
                for (sum, n) in total.iter_mut().zip(counts) {
                    *sum += n;
                }
            }
            Err(e) => errors.push(e),
        }
    }
    total
}

/// Reads every GTA VI clip dictionary (`.#cd`) below a path, archives inside
/// included, and checks its values. An animation that does not add up is an
/// error of the reader already.
fn verify_gta6_animations(node: Node, within: &str) -> Result<()> {
    let started = Instant::now();
    let (mut files, mut errors) = (Vec::new(), Vec::new());
    match node {
        Node::Rpf9Dir(rpf, dir) => collect_clip6(rpf, &dir, &mut files, &mut errors),
        Node::Rpf9File(rpf, i) => files.push((rpf, i)),
        _ => bail!("{within}: not a GTA VI archive"),
    }
    let results: Vec<_> =
        files.par_iter().map(|file| check_clip6(file).map_err(|e| format!("{}: {e:#}", clip6_name(file)))).collect();
    let total = sum_clip6(results, &mut errors);
    print_failures(&errors, 40);
    outln!(
        "{} clip dictionaries, {} clips, {} animations, {} tracks; {} values checked, {} bad; {} errors ({:.1}s)",
        files.len(),
        total[0],
        total[1],
        total[2],
        total[3],
        total[4],
        errors.len(),
        started.elapsed().as_secs_f32()
    );
    if !errors.is_empty() || total[4] > 0 {
        bail!("verification found {} errors", errors.len() + total[4]);
    }
    Ok(())
}

check_stats! {
    /// Per worker: files, clips, animations, frame-count mismatches, bad values, errors.
    AnimStats {
        files: usize,
        clips: usize,
        anims: usize,
        mismatch: usize,
        bad: usize,
        partly: usize,
        full: usize,
        joined: usize,
    }
}

/// Whether the blocks of an animation hold its frames, end to end or overlapping by one.
fn frames_mismatch(an: &clip::Animation) -> bool {
    let blocks = an.block_frames();
    let sum: usize = blocks.iter().sum();
    let overlapped = sum.saturating_sub(blocks.len().saturating_sub(1));
    sum != an.frames && overlapped != an.frames
}

/// Bad values of one animation, every seventh frame; tracks without values are skipped.
fn bad_values(an: &clip::Animation) -> usize {
    let mut bad = 0;
    for (t, tr) in an.tracks.iter().enumerate() {
        for f in (0..an.frames).step_by(7) {
            if an.value(t, f as f32).is_some_and(|v| bad_value(&v, tr.format)) {
                bad += 1;
            }
        }
    }
    bad
}

fn check_ycd(a: &Rpf7, id: EntryId, p: &str, s: &mut AnimStats) {
    s.files += 1;
    let parsed =
        a.read_resource(id).map_err(|e| e.to_string()).and_then(|r| clip::parse_ycd(&r).map_err(|e| e.to_string()));
    match parsed {
        Ok(d) => {
            s.clips += d.clips.len();
            s.anims += d.animations.len();
            for an in &d.animations {
                s.mismatch += usize::from(frames_mismatch(an));
                s.bad += bad_values(an);
            }
        }
        Err(e) => s.errors.push(format!("{p}: {e}")),
    }
}

pub(crate) fn cmd_verify_animations(game_dir: &Path, within: &str, keys: Option<Arc<GtaVKeys>>) -> Result<()> {
    if let node @ (Node::Rpf9Dir(..) | Node::Rpf9File(..)) = vfs::resolve(game_dir, within, keys.clone())? {
        return verify_gta6_animations(node, within);
    }
    let starts = archive_roots(game_dir, within, keys)?;
    let started = Instant::now();
    let (t, errors): (AnimStats, _) =
        check_entries(&starts, |e| has_extension(&e.name, &[".ycd"]) && e.resource_version().is_some(), check_ycd);
    print_failures(&errors, 40);
    outln!(
        "{} clip dictionaries, {} clips, {} animations; {} with unexpected frame counts, {} bad values; {} errors ({:.1}s)",
        t.files,
        t.clips,
        t.anims,
        t.mismatch,
        t.bad,
        errors.len(),
        started.elapsed().as_secs_f32()
    );
    fail_on_errors(&errors)
}

/// Writes a clip dictionary anew from its XML, in memory.
fn check_ycd_writer(a: &Rpf7, id: EntryId, p: &str, s: &mut AnimStats) {
    let rage_rpf::EntryKind::Resource { system_flags, graphics_flags, .. } = a.entry(id).kind else { return };
    s.files += 1;
    let checked = a.read_resource(id).map_err(|e| e.to_string()).and_then(|r| {
        rage_formats::ycd_write::gta5::check(&r, (system_flags, graphics_flags)).map_err(|e| e.to_string())
    });
    match checked {
        Ok(c) => {
            s.anims += c.animations;
            s.partly += usize::from(!c.all && c.animations > 0);
            s.full += usize::from(!c.all && c.animations == 0);
            s.joined += usize::from(c.joined);
        }
        Err(e) => s.errors.push(format!("{p}: {e}")),
    }
}

/// `verify --animations --rebuild`: every GTA V clip dictionary through its XML.
pub(crate) fn cmd_verify_animations_rebuild(game_dir: &Path, within: &str, keys: Option<Arc<GtaVKeys>>) -> Result<()> {
    let starts = archive_roots(game_dir, within, keys)?;
    let started = Instant::now();
    let is_ycd = |e: &rage_rpf::Entry| has_extension(&e.name, &[".ycd"]) && e.resource_version().is_some();
    let (t, errors): (AnimStats, _) = check_entries(&starts, is_ycd, check_ycd_writer);
    print_failures(&errors, 40);
    outln!(
        "{} clip dictionaries unchanged by their XML, {} animations written anew (in {} files only the first, as not all \
         fit at once; none in {}, which are full; in {} the last pages were joined); {} errors ({:.1}s)",
        t.files - errors.len().min(t.files),
        t.anims,
        t.partly,
        t.full,
        t.joined,
        errors.len(),
        started.elapsed().as_secs_f32()
    );
    fail_on_errors(&errors)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotations_must_be_unit_quaternions_and_other_values_finite() {
        assert!(!bad_value(&[0.0, 0.0, 0.0, 1.0], 1));
        assert!(bad_value(&[0.0, 0.0, 0.0, 0.5], 1));
        assert!(bad_value(&[f32::NAN, 0.0, 0.0, 1.0], 1));
        assert!(bad_value(&[f32::INFINITY, 0.0, 0.0, 0.0], 1));
        assert!(!bad_value(&[100.0, -3.0, 0.5, 0.0], 0));
        assert!(bad_value(&[f32::NAN, 0.0, 0.0, 0.0], 0));
        assert!(bad_value(&[0.0, f32::NEG_INFINITY, 0.0, 0.0], 0));
    }
}
