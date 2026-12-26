//! `openrage compare`: what differs between two files.

use std::ops::Range;

use rage_rpf::rpf9::loose::Trailer;

use crate::*;

/// A file to compare: its parts with their names, and the XML of metadata.
struct Side {
    parts: Vec<(&'static str, Vec<u8>)>,
    trailer: Option<Trailer>,
    xml: Option<String>,
}

/// A path in the game or, if there is none, a file on disk.
pub(crate) fn find_file(game_dir: &Path, path: &str, keys: Option<Arc<GtaVKeys>>) -> Result<Node> {
    match vfs::resolve(game_dir, path, keys.clone()) {
        Err(e) => match Path::new(path).canonicalize() {
            Ok(full) if full.is_file() => Ok(vfs::resolve(game_dir, &full.to_string_lossy(), keys)?),
            _ => Err(e.into()),
        },
        Ok(node) => Ok(node),
    }
}

fn load(game_dir: &Path, path: &str, keys: Option<Arc<GtaVKeys>>) -> Result<Side> {
    let data = match find_file(game_dir, path, keys)? {
        Node::Rpf9File(rpf, i) => {
            let entries = rpf.entries()?;
            let entry = &entries[i];
            let xml = openrage_app::metadata::is_metadata(&rpf.entry_name(entry))
                .then(|| openrage_app::metadata::from_rpf9(&rpf, i).ok().map(|x| x.text))
                .flatten();
            if let Some(trailer) = rpf.trailer(entry)? {
                let (system, graphics) = openrage_app::rpf9::resource(&rpf, i)?;
                let parts = vec![("system part", system), ("graphics part", graphics)];
                return Ok(Side { parts, trailer: Some(trailer), xml });
            }
            rpf.read(entry)?
        }
        Node::ArchiveFile(rpf, id) => rpf.read(id)?,
        Node::PlainFile(file) => fs::read(file)?,
        _ => bail!("{path}: not a file that can be compared"),
    };
    let xml = openrage_app::metadata::from_bytes(&data).ok().map(|x| x.text);
    Ok(Side { parts: vec![("file", data)], trailer: None, xml })
}

/// Where two byte strings differ, up to the end of the shorter one.
/// Differences less than 8 bytes apart are one.
fn differences(a: &[u8], b: &[u8]) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    for at in a.iter().zip(b).enumerate().filter(|(_, (x, y))| x != y).map(|(i, _)| i) {
        match out.last_mut() {
            Some(last) if at < last.end + 8 => last.end = at + 1,
            _ => out.push(at..at + 1),
        }
    }
    out
}

fn hex(bytes: &[u8]) -> String {
    let shown: Vec<String> = bytes.iter().take(16).map(|b| format!("{b:02x}")).collect();
    format!("{}{}", shown.join(" "), if bytes.len() > 16 { " …" } else { "" })
}

/// Prints where a part differs; returns whether it does.
fn compare_part(name: &str, a: &[u8], b: &[u8], max: usize) -> bool {
    if a == b {
        outln!("{name}: the same ({} bytes)", a.len());
        return false;
    }
    let found = differences(a, b);
    let bytes: usize =
        found.iter().map(|r| a[r.clone()].iter().zip(&b[r.clone()]).filter(|(x, y)| x != y).count()).sum();
    outln!("{name}: {} and {} bytes, {bytes} bytes differ in {} places", a.len(), b.len(), found.len());
    for r in found.iter().take(max) {
        outln!("  {:#x}: {} -> {}", r.start, hex(&a[r.clone()]), hex(&b[r.clone()]));
    }
    if found.len() > max {
        outln!("  … and {} more", found.len() - max);
    }
    true
}

/// Prints the lines of two XML texts that differ.
fn compare_xml(a: &str, b: &str, max: usize) {
    let (a, b): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
    if a.len() != b.len() {
        return outln!("XML: {} and {} lines; the structure differs", a.len(), b.len());
    }
    let changed: Vec<usize> = (0..a.len()).filter(|i| a[*i] != b[*i]).collect();
    outln!("XML: {} of {} lines differ", changed.len(), a.len());
    for i in changed.iter().take(max) {
        outln!("  line {}: {} -> {}", i + 1, a[*i].trim(), b[*i].trim());
    }
}

pub(crate) fn cmd_compare(
    game_dir: &Path,
    (a, b): (&str, &str),
    max: usize,
    keys: Option<Arc<GtaVKeys>>,
) -> Result<()> {
    let (a, b) = (load(game_dir, a, keys.clone())?, load(game_dir, b, keys)?);
    if a.parts.len() != b.parts.len() {
        bail!("one is a resource with its parts, the other is not; extract it again with this version");
    }
    let mut differs = false;
    if a.trailer != b.trailer {
        differs = true;
        outln!("archive facts: {:x?}\n            -> {:x?}", a.trailer, b.trailer);
    }
    for ((name, x), (_, y)) in a.parts.iter().zip(&b.parts) {
        differs |= compare_part(name, x, y, max);
    }
    if !differs {
        outln!("The files are the same.");
    } else if let (Some(x), Some(y)) = (&a.xml, &b.xml) {
        compare_xml(x, y, max);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_byte_is_found_and_near_ones_are_one_place() {
        let a = [0u8; 64];
        let mut b = a;
        assert!(differences(&a, &b).is_empty());
        b[5] = 1;
        let first = 5..6;
        let one = std::slice::from_ref(&first);
        assert_eq!(differences(&a, &b), one);
        b[9] = 1;
        b[40] = 1;
        assert_eq!(differences(&a, &b), [5..10, 40..41]);
        assert_eq!(differences(&a, &b[..8]), one);
    }
}
