//! Writing archives anew without the space edits left behind ([`rage_rpf::Compactor`]).

mod common;

use std::path::Path;

use common::Scratch;
use common::gta4::{Item, img_file, img3, package};
use rage_rpf::gta4_editor::{ImgEdit, commit_img};
use rage_rpf::gta4_rpf_editor::{RpfEdit, commit_rpf};
use rage_rpf::{ArchiveEditor, ArchiveWriter, Compactor, Gta4Archive, Rpf7, file_entry, vfs};

/// Writes `path` anew beside it and returns (old length, new length).
fn compact(path: &Path) -> (u64, u64) {
    let plan = Compactor::open(path, None, None).unwrap();
    let lens = (plan.old_len(), plan.new_len());
    let before = std::fs::read(path).unwrap();
    let out = path.with_extension("new");
    plan.write(&out).unwrap();
    assert_eq!(std::fs::read(path).unwrap(), before, "the old archive is only read");
    assert_eq!(std::fs::metadata(&out).unwrap().len(), lens.1);
    lens
}

fn edit(path: &Path, change: impl FnOnce(&mut ArchiveEditor)) {
    let mut ed = ArchiveEditor::open(path, None).unwrap();
    change(&mut ed);
    ed.commit(&mut |_| Ok(())).unwrap();
}

fn noise(n: usize, seed: u32) -> Vec<u8> {
    let mut x = seed | 1;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .collect()
}

/// Paths and contents, archives inside opened; folders end in `/`.
fn contents(path: &Path) -> Vec<(String, Vec<u8>)> {
    let rpf = std::sync::Arc::new(Rpf7::open(path, None).unwrap());
    let mut out = Vec::new();
    vfs::walk(
        &rpf,
        Rpf7::ROOT,
        "",
        true,
        &mut |a, id, p| match a.entry(id) {
            e if e.is_dir() => out.push((format!("{p}/"), Vec::new())),
            e if e.is_archive() => out.push((p.to_owned(), Vec::new())),
            _ => out.push((p.to_owned(), a.read(id).unwrap())),
        },
        &mut |e| panic!("{e}"),
    );
    out.sort();
    out
}

fn nested_archive(s: &Scratch) -> Vec<u8> {
    let mut inner = ArchiveWriter::new();
    inner.add_file("a.dat", noise(9000, 1)).unwrap();
    inner.add_file("b.dat", b"bee".to_vec()).unwrap();
    let path = s.write("inner.rpf", &inner.build().unwrap());
    edit(&path, |ed| ed.set("a.dat", file_entry("a.dat", noise(700, 2)).unwrap()).unwrap());
    std::fs::read(path).unwrap()
}

#[test]
fn an_edited_gta_v_archive_loses_only_its_unused_space() {
    let s = Scratch::new();
    let mut w = ArchiveWriter::new();
    w.add_file("data/a.meta", noise(20_000, 3)).unwrap();
    w.add_file("data/b.txt", b"bee".to_vec()).unwrap();
    w.add_file("nested.rpf", nested_archive(&s)).unwrap();
    w.add_dir("empty/inner");
    let path = s.write("a.rpf", &w.build().unwrap());
    edit(&path, |ed| ed.set("data/a.meta", file_entry("a.meta", noise(600, 4)).unwrap()).unwrap());
    let (old, new) = compact(&path);
    assert!(new + 20_000 + 8000 < old, "both archives shrink: {old} to {new}");
    let written = path.with_extension("new");
    assert_eq!(contents(&written), contents(&path));
    assert!(contents(&written).iter().any(|(p, _)| p == "empty/inner/"), "empty folders stay");
    let written_again = s.path().join("again.rpf");
    std::fs::rename(&written, &written_again).unwrap();
    let (again, same) = compact(&written_again);
    assert_eq!(again, same, "nothing is left to save");
}

fn gta4_contents(path: &Path) -> Vec<(String, Vec<u8>)> {
    let a = Gta4Archive::open(path, None).unwrap();
    let mut out = Vec::new();
    vfs::walk_gta4(&a, Gta4Archive::ROOT, "", &mut |id, p| {
        out.push((p.to_owned(), if a.entry(id).is_dir() { Vec::new() } else { a.read(id).unwrap() }));
    });
    out
}

#[test]
fn an_edited_image_archive_loses_only_its_unused_space() {
    let s = Scratch::new();
    let path = s.write("a.img", &img3(&[img_file("one.txt", &noise(9000, 5)), img_file("two.dat", &noise(3000, 6))]));
    commit_img(&path, None, &[ImgEdit::Set { name: "one.txt".into(), data: b"short".to_vec() }]).unwrap();
    let (old, new) = compact(&path);
    assert_eq!(old - new, 5 * 2048);
    assert_eq!(gta4_contents(&path.with_extension("new")), gta4_contents(&path));
}

#[test]
fn edited_packages_lose_only_their_unused_space() {
    let s = Scratch::new();
    for rpf3 in [false, true] {
        let items = [
            Item::Dir { name: "/", first: 1, count: 2 },
            Item::File { name: "a", data: noise(9000, 7) },
            Item::Resource { name: "b", data: noise(100, 8), rtype: 8, flags: 1 },
        ];
        let path = s.write(&format!("{rpf3}.rpf"), &package(rpf3, &items));
        commit_rpf(&path, None, &[RpfEdit::Set { path: "a".into(), data: b"short".to_vec() }]).unwrap();
        let (old, new) = compact(&path);
        assert_eq!(old - new, 5 * 2048);
        let written = path.with_extension("new");
        assert_eq!(gta4_contents(&written), gta4_contents(&path));
        // A later edit finds the archive as the editor left it.
        commit_rpf(&written, None, &[RpfEdit::Remove { path: "b".into() }]).unwrap();
    }
}

#[cfg(feature = "rdr2")]
#[test]
fn an_edited_rdr2_archive_loses_only_its_unused_space() {
    use rage_rpf::Rpf8;
    use rage_rpf::rpf8_editor::{Rpf8Editor, empty_archive};
    let s = Scratch::new();
    let path = s.write("a.rpf", &empty_archive());
    let change = |set: &[(&str, Vec<u8>)]| {
        let mut ed = Rpf8Editor::open(&path, None, None).unwrap();
        for (name, data) in set {
            ed.set(name, data.clone()).unwrap();
        }
        ed.commit(&mut |_| Ok(())).unwrap();
    };
    change(&[("x/a.dat", noise(9000, 9)), ("x/b.dat", noise(50, 10)), ("x/none.dat", Vec::new())]);
    change(&[("x/a.dat", noise(100, 11))]);
    let (old, new) = compact(&path);
    assert!(new + 9000 <= old, "{old} to {new}");
    let read = |p: &Path| {
        let rpf = Rpf8::open(p).unwrap();
        let entries = rpf.entries().unwrap().to_vec();
        let all: Vec<_> = entries.iter().enumerate().map(|(i, e)| (rpf.entry_name(i), rpf.read(e).unwrap())).collect();
        all
    };
    assert_eq!(read(&path.with_extension("new")), read(&path));
    // The game's own table, which cannot be written again.
    let mut encrypted = std::fs::read(&path).unwrap();
    encrypted[12..14].copy_from_slice(&3u16.to_le_bytes());
    let encrypted = s.write("b.rpf", &encrypted);
    assert!(Compactor::open(&encrypted, None, None).is_err());
}

#[test]
fn an_archive_that_cannot_be_read_whole_is_refused() {
    let s = Scratch::new();
    let mut cut = img3(&[img_file("one.txt", &noise(9000, 12))]);
    cut.truncate(5000);
    let path = s.write("a.img", &cut);
    let plan = Compactor::open(&path, None, None).unwrap();
    assert!(plan.write(&path.with_extension("new")).is_err());
}
