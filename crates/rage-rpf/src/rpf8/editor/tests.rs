use super::*;
use crate::rpf8::RSC8_MAGIC;

/// A plain RPF8 archive with these files (stored as is) and, if `names`, a
/// plain name table. Entries are packed right after the table, without
/// slack, like the game's archives.
fn build(files: &[(&str, &[u8])], names: bool) -> Vec<u8> {
    let mut entries: Vec<(Entry, &[u8])> = files
        .iter()
        .map(|(p, d)| {
            let (hash, ext) = path_hash(p, 'y');
            let mut e = Entry::new_plain(hash, ext, false, d.len() as u64);
            e.path = Some((*p).to_owned());
            (e, *d)
        })
        .collect();
    entries.sort_by_key(|(e, _)| e.hash);
    let table_end = (HEADER_LEN + SIGNATURE_LEN) as usize + entries.len() * ENTRY_LEN;
    let mut data = Vec::new();
    let mut at = table_end.next_multiple_of(16) as u64;
    for (e, d) in &mut entries {
        e.offset = at;
        e.size_on_disk = (d.len() as u64).next_multiple_of(16);
        data.extend(*d);
        data.resize(data.len().next_multiple_of(16), 0);
        at += e.size_on_disk;
    }
    let blob: Vec<u8> =
        if names { files.iter().flat_map(|(p, _)| [p.as_bytes(), b"\0"].concat()).collect() } else { Vec::new() };
    let mut out = Vec::new();
    out.extend(MAGIC.to_le_bytes());
    out.extend((entries.len() as u32).to_le_bytes());
    out.extend((blob.len() as u32).to_le_bytes());
    out.extend(PLAINTEXT.to_le_bytes());
    out.extend([b'y', 0]);
    out.extend((0..=255u8).collect::<Vec<_>>());
    for (e, _) in &entries {
        out.extend(e.to_bytes());
    }
    out.resize(table_end.next_multiple_of(16), 0);
    out.extend(data);
    out.extend(blob);
    out
}

fn temp(name: &str, bytes: &[u8]) -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!("openrage-rpf8-edit-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("t.rpf");
    std::fs::write(&path, bytes).unwrap();
    (dir, path)
}

fn read(rpf: &Rpf8, path: &str) -> Vec<u8> {
    let i = rpf.find(path).unwrap_or_else(|| panic!("{path} missing"));
    rpf.read(&rpf.entries().unwrap()[i]).unwrap()
}

fn commit(editor: Rpf8Editor) -> (CommitStats, Backup) {
    let mut kept = None;
    let stats = editor
        .commit(&mut |b| {
            kept = Some(b.clone());
            Ok(())
        })
        .unwrap();
    (stats, kept.unwrap())
}

#[test]
fn entries_round_trip_through_bytes() {
    let mut raw = [0u8; 24];
    raw[..8]
        .copy_from_slice(&(0x1234_5678u64 | 3 << 32 | 7 << 40 | 5 << 48 | 1 << 56 | 1 << 58 | 1 << 63).to_le_bytes());
    raw[8..16].copy_from_slice(&(0x40u64 >> 4 | (0x1230u64 >> 4) << 28 | 2 << 59).to_le_bytes());
    raw[16..].copy_from_slice(&0xABCD_EF01u64.to_le_bytes());
    let e = Entry::parse(&raw);
    assert_eq!(e.to_bytes(), raw, "unknown bits survive");
}

#[test]
fn edits_read_back_and_undo_exactly() {
    let original = build(&[("data/a.txt", b"first file"), ("data/b.txt", b"second"), ("data/c.ymt", b"meta")], true);
    let (dir, path) = temp("edit", &original);

    let mut ed = Rpf8Editor::open(&path, None, None).unwrap();
    ed.set("data/a.txt", b"replaced, and longer than before".to_vec()).unwrap();
    // Two new entries grow the table over the first entry's data.
    ed.set("data/new.txt", b"brand new".to_vec()).unwrap();
    ed.set("data/more/d.txt", vec![7; 40]).unwrap();
    ed.set("data/more/e.txt", vec![8; 3]).unwrap();
    ed.set("data/more/f.txt", Vec::new()).unwrap();
    assert_eq!(ed.remove("data/b.txt"), 1);
    ed.rename("data/c.ymt", "data/renamed.ymt").unwrap();
    assert!(ed.rename("data/renamed.ymt", "data/x.ydr").is_err(), "extension ids cannot change");
    let (stats, backup) = commit(ed);
    assert!(stats.changed);
    assert!(stats.relocated >= 1, "the grown table pushed an entry to the end");
    assert_eq!(std::fs::metadata(&path).unwrap().len() % 16, 0);

    let rpf = Rpf8::open(&path).unwrap();
    assert!(!rpf.header().is_encrypted());
    assert_eq!(rpf.entries().unwrap().len(), 6);
    assert_eq!(read(&rpf, "data/more/f.txt"), b"");
    assert_eq!(read(&rpf, "data/a.txt"), b"replaced, and longer than before");
    assert_eq!(read(&rpf, "data/new.txt"), b"brand new");
    assert_eq!(read(&rpf, "data/more/d.txt"), vec![7; 40]);
    assert_eq!(read(&rpf, "data/renamed.ymt"), b"meta");
    assert!(rpf.find("data/b.txt").is_none());
    let hashes: Vec<u32> = rpf.entries().unwrap().iter().map(|e| e.hash).collect();
    assert!(hashes.is_sorted(), "sorted by hash for the game's binary search");
    // The signature block is kept.
    let now = std::fs::read(&path).unwrap();
    assert_eq!(now[16..272], original[16..272]);

    backup.restore(&path).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), original, "undo gives the original bytes back");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn resources_are_stored_from_rsc8_files() {
    let original = build(&[("a.txt", b"x")], false);
    let (dir, path) = temp("rsc", &original);
    let pages = vec![0x5Au8; 0x30];
    // 0x20 bytes of virtual pages, 0x10 of physical ones, version 2.
    let flags: u64 = 0x20 | 0x10 << 32 | 2;
    let mut file = Vec::new();
    file.extend(RSC8_MAGIC.to_le_bytes());
    file.extend(crate::rpf8::uncompressed_info(2).to_le_bytes());
    file.extend(flags.to_le_bytes());
    file.extend(&pages);
    let mut ed = Rpf8Editor::open(&path, None, None).unwrap();
    assert!(ed.set("textures/t.ytd", b"not a resource".to_vec()).is_ok());
    assert!(ed.set("textures/t.ytd", file.clone()).is_err(), "a plain file cannot become a resource");
    assert!(ed.remove("textures/t.ytd") == 1);
    ed.set("textures/t.ytd", file.clone()).unwrap();
    commit(ed);
    let rpf = Rpf8::open(&path).unwrap();
    let e = &rpf.entries().unwrap()[rpf.find("textures/t.ytd").expect("named by the new name table")];
    assert!(e.is_resource);
    assert_eq!(e.size_or_flags, flags);
    let res = rpf.read_resource(e).unwrap();
    assert_eq!(res.system.len(), 0x20);
    assert_eq!(res.graphics.len(), 0x10);
    assert_eq!(rpf.resource_file(e).unwrap(), file, "exported again as the same file");
    let loose = crate::rpf8::parse_resource_file(&file).unwrap();
    assert_eq!((loose.version, loose.system, loose.graphics), (res.version, res.system, res.graphics));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn oodle_pages_are_stored_unpacked() {
    let original = build(&[("a.txt", b"x")], false);
    let (dir, path) = temp("oodle", &original);
    // Two blocks of virtual pages, the second one short; 0x10 physical ones.
    let (virt, phys) = (0x40000 + 0x30, 0x10);
    let pages: Vec<u8> = (0..virt + phys).map(|i| (i * 13 % 251) as u8).collect();
    let mut plain = Vec::new();
    plain.extend(RSC8_MAGIC.to_le_bytes());
    plain.extend(crate::rpf8::uncompressed_info(2).to_le_bytes());
    plain.extend((virt as u64 | (phys as u64) << 32 | 2).to_le_bytes());
    plain.extend(&pages);
    let packed = crate::rpf8::oodle_stored_resource_file(&plain).unwrap();
    assert!(packed.len() > plain.len());
    let mut ed = Rpf8Editor::open(&path, None, None).unwrap();
    ed.set("textures/t.ytd", packed).unwrap();
    // Pages that do not unpack are refused, and nothing is added for them.
    let mut damaged = crate::rpf8::oodle_stored_resource_file(&plain).unwrap();
    damaged.truncate(0x100);
    assert!(ed.set("textures/bad.ytd", damaged).is_err());
    commit(ed);
    let rpf = Rpf8::open(&path).unwrap();
    assert!(rpf.find("textures/bad.ytd").is_none());
    let e = &rpf.entries().unwrap()[rpf.find("textures/t.ytd").unwrap()];
    assert!(e.is_resource);
    let res = rpf.read_resource(e).unwrap();
    assert_eq!((res.system.len(), res.graphics.len()), (virt, phys));
    assert_eq!([res.system, res.graphics].concat(), pages, "no `CC 06` block headers in the pages");
    assert_eq!(rpf.resource_file(e).unwrap(), plain, "exported as the uncompressed file");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_file_is_found_by_its_path_and_by_its_hash_with_or_without_its_name() {
    let (hash, _) = path_hash("data/a.meta", 'y');
    let unnamed = Entry::new_plain(hash, path_hash("data/a.meta", 'y').1, false, 0).display_name('y');
    for names in [false, true] {
        let (dir, path) = temp(&format!("by-hash-{names}"), &build(&[("data/a.meta", b"\x01")], false));
        let mut rpf = Rpf8::open(&path).unwrap();
        if names {
            let mut index = crate::rpf8::names::NameIndex::default();
            index.add_path("data/a.meta", 'y');
            rpf.set_names(std::sync::Arc::new(index));
        }
        assert_eq!(rpf.entry_name(0) == unnamed, !names);
        assert_eq!((rpf.find(&unnamed), rpf.find("hash/00000001.meta")), (Some(0), None), "{names}");
        assert_eq!((rpf.find("Data/A.meta"), rpf.find("data/a.ymt"), rpf.find("a.meta")), (Some(0), None, None));
        let now = format!("a.rpf/x/b.rpf/{}", rpf.entry_name(0));
        for kept in [&unnamed, "data/a.meta"] {
            assert_eq!(rpf.shown_path(&format!("a.rpf/x/b.rpf/{kept}"), 0), now, "{names}");
        }
        std::fs::remove_dir_all(dir).ok();
    }
}

#[test]
fn an_unnamed_file_is_listed_with_the_extension_its_contents_give_it() {
    let files: [(&str, &[u8]); 5] =
        [("a.meta", b"<a/>"), ("b", b"ADAT\x01\x00"), ("c", b"\x01\x02"), ("d", b"RPF8\x01"), ("e.ymt", b"<e/>")];
    let (dir, path) = temp("by-content", &build(&files, false));
    let rpf = Rpf8::open(&path).unwrap();
    let hash = |name: &str| format!("hash/{:08X}", path_hash(name, 'y').0);
    let shown = |name: &str| rpf.entry_name(rpf.find(&hash(name)).unwrap());
    assert_eq!(shown("a.meta"), hash("a.meta") + ".xml");
    assert_eq!(shown("b"), hash("b") + ".awc");
    // Of no known type, an archive that is not listed as one, and one with an extension of its own.
    assert_eq!([shown("c"), shown("d")], [hash("c"), hash("d")]);
    assert_eq!(rpf.entry_name(rpf.find(&(hash("e") + ".ymt")).unwrap()), hash("e") + ".ymt");
    let (folders, listed) = rpf.list_dir("hash");
    assert!(folders.is_empty() && listed.len() == 5);
    // It is found as it is listed, as it was listed before, and by its real path.
    let (a, name) = (rpf.find("a.meta"), hash("a.meta"));
    assert!(a.is_some() && ["", ".xml", ".txt"].iter().all(|ext| rpf.find(&format!("{name}{ext}")) == a));
    assert_eq!(rpf.find(&(name.clone() + ".ymt")), a, "an extension that archives store");
    // Written under that name it stays the same entry, and is listed as what it is then.
    let mut ed = Rpf8Editor::open(&path, None, None).unwrap();
    ed.set(&(name.clone() + ".xml"), b"now a text".to_vec()).unwrap();
    commit(ed);
    let rpf = Rpf8::open(&path).unwrap();
    assert_eq!((rpf.entries().unwrap().len(), rpf.find(&(name.clone() + ".xml"))), (5, a));
    assert_eq!(rpf.entry_name(a.unwrap()), name + ".txt");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_name_without_the_extension_of_its_entry_gets_it() {
    let (dir, path) = temp("no-extension", &build(&[("x/_manifest", b"PSIN"), ("x/readme", b"text")], true));
    let mut file = std::fs::read(&path).unwrap();
    // The table names it by its stem, and the entry says it is a manifest (.ymf).
    let at = (0..2).map(|i| (HEADER_LEN + SIGNATURE_LEN) as usize + i * ENTRY_LEN);
    let hash = path_hash("x/_manifest", 'y').0.to_le_bytes();
    let entry = at.into_iter().find(|&at| file[at..at + 4] == hash).unwrap();
    file[entry + 6] = 1;
    std::fs::write(&path, file).unwrap();
    let rpf = Rpf8::open(&path).unwrap();
    let i = rpf.find("x/_manifest.ymf").unwrap();
    assert_eq!((rpf.entry_name(i).as_str(), rpf.find("x/_manifest")), ("x/_manifest.ymf", Some(i)));
    // A name that says no type is what the file is called.
    assert_eq!(rpf.entry_name(rpf.find("x/readme").unwrap()), "x/readme");
    // Changed, renamed and removed under the name it is shown with, it is the same entry.
    let edit = |change: &dyn Fn(&mut Rpf8Editor)| {
        let mut ed = Rpf8Editor::open(&path, None, None).unwrap();
        change(&mut ed);
        commit(ed);
        let rpf = Rpf8::open(&path).unwrap();
        let mut names: Vec<String> = (0..rpf.entries().unwrap().len()).map(|i| rpf.entry_name(i)).collect();
        names.sort();
        names
    };
    let set = edit(&|ed| ed.set("x/_manifest.ymf", b"PSIN2".to_vec()).unwrap());
    assert_eq!(set, ["x/_manifest.ymf", "x/readme"]);
    assert_eq!(read(&Rpf8::open(&path).unwrap(), "x/_manifest"), b"PSIN2");
    let renamed = edit(&|ed| ed.rename("x/_manifest.ymf", "x/other.ymf").unwrap());
    assert_eq!(renamed, ["x/other.ymf", "x/readme"]);
    assert_eq!(edit(&|ed| assert_eq!(ed.remove("x/other.ymf"), 1)), ["x/readme"]);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn an_unnamed_file_keeps_its_entry_and_leaves_others_alone() {
    // `ymt` is an extension that archives store, but the first entry has none; the second one has another.
    let (dir, path) = temp("shown-as", &build(&[("a", b"PSIN\x01"), ("b.ytd", b"x")], false));
    let hash = |name: &str| format!("hash/{:08X}", path_hash(name, 'y').0);
    let shown = hash("a") + ".ymt";
    let rpf = Rpf8::open(&path).unwrap();
    assert_eq!(rpf.find(&shown).map(|i| rpf.entry_name(i)).as_ref(), Some(&shown));
    let mut ed = Rpf8Editor::open(&path, None, None).unwrap();
    ed.set(&shown, b"PSIN\x02".to_vec()).unwrap();
    let other = hash("b") + ".ymt";
    assert!(!ed.exists(&other), "a dictionary is no metadata");
    ed.set(&other, b"PSIN\x03".to_vec()).unwrap();
    commit(ed);
    let rpf = Rpf8::open(&path).unwrap();
    assert_eq!(rpf.entries().unwrap().len(), 3);
    assert_eq!((read(&rpf, &shown), read(&rpf, "b.ytd")), (b"PSIN\x02".to_vec(), b"x".to_vec()));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_shader_preset_is_named_after_its_shader_if_its_hash_proves_it() {
    let real = "common/shaders/db/glass_pv.sps";
    let files: [(&str, &[u8]); 2] =
        [(real, b"shader Glass_PV\r\n"), ("common/shaders/db/other.sps", b"shader glass\r\n")];
    let (dir, path) = temp("presets", &build(&files, false));
    let mut rpf = Rpf8::open(&path).unwrap();
    rpf.set_names(Default::default());
    let other = format!("hash/{:08X}.sps", path_hash("common/shaders/db/other.sps", 'y').0);
    let shown = |path: &str| rpf.entry_name(rpf.find(path).unwrap());
    assert_eq!([shown(real), shown("common/shaders/db/other.sps")], [real.to_owned(), other]);
    assert_eq!(shown(&format!("hash/{:08X}.sps", path_hash(real, 'y').0)), real, "as it was called before");
    assert!(rpf.is_dir("common/shaders"));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_sound_archive_takes_no_chance_names_but_given_ones() {
    let (dir, _) = temp("sounds", b"");
    let path = dir.join("x64/audio/t.rpf");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, build(&[("alpha.sps", b"ADAT"), ("own.bin", b"ADAT")], false)).unwrap();
    let mut index = crate::rpf8::names::NameIndex::default();
    index.add_found("alpha.sps");
    index.add_path("own.bin", 'y');
    let mut rpf = Rpf8::open(&path).unwrap();
    rpf.set_names(std::sync::Arc::new(index));
    let shown = |path: &str| rpf.entry_name(rpf.find(path).unwrap());
    assert_eq!(shown("alpha.sps"), format!("hash/{:08X}.awc", path_hash("alpha.sps", 'y').0));
    assert_eq!(shown("own.bin"), "own.bin");
    std::fs::remove_dir_all(dir).ok();
}

/// An archive whose file is followed by `stored`, and an entry for a resource with these pages in it.
fn resource_behind(name: &str, stored: &[u8], compression: Compression, pages: (u64, u64)) -> (PathBuf, Rpf8, Entry) {
    let (dir, path) = temp(name, &build(&[("a.txt", b"x")], false));
    let mut file = std::fs::read(&path).unwrap();
    let mut entry = Entry::new_plain(1, 5, true, pages.0 | 2 | pages.1 << 32);
    (entry.offset, entry.size_on_disk, entry.compression) = (file.len() as u64, 16 + stored.len() as u64, compression);
    file.extend([0xEE; 16]);
    file.extend(stored);
    std::fs::write(&path, file).unwrap();
    (dir, Rpf8::open(&path).unwrap(), entry)
}

#[test]
fn the_virtual_pages_are_read_without_the_physical_ones() {
    use std::io::Write;
    const PHYSICAL: u64 = 0x180000;
    for (case, virt) in [0x30, 0x40000, 0x40030].into_iter().enumerate() {
        let pages: Vec<u8> = (0..virt + PHYSICAL).map(|i| (i * i % 251) as u8).collect();
        let mut deflated = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::none());
        deflated.write_all(&pages).unwrap();
        let oodle = pages.chunks(0x40000).flat_map(|block| [&[0xCC, 0x06], block].concat()).collect();
        let packed = [
            (Compression::None, pages.clone()),
            (Compression::Deflate, deflated.finish().unwrap()),
            (Compression::Oodle, oodle),
        ];
        for (compression, stored) in packed {
            let name = format!("start-{case}-{compression:?}");
            let (dir, rpf, entry) = resource_behind(&name, &stored, compression, (virt, PHYSICAL));
            let whole = rpf.read_resource(&entry).unwrap();
            assert_eq!([whole.system.as_slice(), &whole.graphics].concat(), pages, "{name}");
            let start = rpf.read_system(&entry).unwrap();
            assert_eq!((start.version, start.graphics.len()), (whole.version, 0), "{name}");
            assert!(start.system == whole.system, "{name}");
            // The end of the file is not there: only who reads it notices.
            let file = std::fs::OpenOptions::new().write(true).open(rpf.path()).unwrap();
            file.set_len(entry.offset + entry.size_on_disk - PHYSICAL / 2).unwrap();
            assert!(rpf.read_resource(&entry).is_err(), "{name}");
            assert!(rpf.read_system(&entry).unwrap().system == whole.system, "{name}");
            std::fs::remove_dir_all(dir).ok();
        }
    }
}

#[test]
fn unreadable_name_tables_are_kept() {
    let mut original = build(&[("a.txt", b"alpha"), ("b.txt", b"beta")], true);
    // Scramble the name table, as the game's encrypted ones look.
    let n = original.len();
    for b in &mut original[n - 12..] {
        *b ^= 0x9C;
    }
    let (dir, path) = temp("names", &original);
    let blob = original[n - 12..].to_vec();
    let mut ed = Rpf8Editor::open(&path, None, None).unwrap();
    let (ha, _) = path_hash("a.txt", 'y');
    ed.set(&format!("hash/{ha:08X}"), b"ALPHA".to_vec()).unwrap();
    ed.set("c.txt", b"gamma".to_vec()).unwrap();
    assert_eq!(ed.added_names().len(), 1);
    commit(ed);
    let now = std::fs::read(&path).unwrap();
    assert_eq!(now[now.len() - 12..], blob[..]);
    let rpf = Rpf8::open(&path).unwrap();
    assert_eq!(read(&rpf, &format!("hash/{ha:08X}")), b"ALPHA");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn nested_archives_open_after_a_rebuild() {
    let inner = build(&[("x.txt", b"inside")], true);
    let outer = build(&[("data/inner.rpf", &inner), ("data/y.txt", b"outside")], true);
    let (dir, path) = temp("nested", &outer);
    // Change the nested archive in a file of its own, then put it back.
    let inner_path = dir.join("inner.rpf");
    let rpf = Rpf8::open(&path).unwrap();
    std::fs::write(&inner_path, read(&rpf, "data/inner.rpf")).unwrap();
    let mut sub = Rpf8Editor::open(&inner_path, None, None).unwrap();
    sub.set("x.txt", b"changed inside".to_vec()).unwrap();
    sub.set("z.txt", b"new inside".to_vec()).unwrap();
    commit(sub);
    let mut ed = Rpf8Editor::open(&path, None, None).unwrap();
    ed.set("data/inner.rpf", std::fs::read(&inner_path).unwrap()).unwrap();
    commit(ed);

    let rpf = Rpf8::open(&path).unwrap();
    let e = &rpf.entries().unwrap()[rpf.find("data/inner.rpf").unwrap()];
    let child = rpf.open_child(e).unwrap();
    assert_eq!(read(&child, "x.txt"), b"changed inside");
    assert_eq!(read(&child, "z.txt"), b"new inside");
    assert_eq!(read(&rpf, "data/y.txt"), b"outside");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn archives_grow_from_nothing() {
    let (dir, path) = temp("empty", &empty_archive());
    assert_eq!(Rpf8::open(&path).unwrap().entries().unwrap().len(), 0);
    let mut ed = Rpf8Editor::open(&path, None, None).unwrap();
    ed.set("x64/data/a.ymt", b"a".to_vec()).unwrap();
    assert!(ed.set("x64/data", b"b".to_vec()).is_err(), "a folder of another entry");
    commit(ed);
    let rpf = Rpf8::open(&path).unwrap();
    assert_eq!(read(&rpf, "x64/data/a.ymt"), b"a");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_deflated_resource_file_is_stored_unpacked() {
    let res = rage_resource::Resource { version: 162, system: vec![7; 4096], graphics: Vec::new() };
    let (entry, data) = super::new_entry(crate::rpf8::stream_file(&res, true).unwrap()).unwrap();
    assert!(entry.is_resource);
    assert_eq!(data.len(), 16 + 4096);
    assert_eq!(parse_resource_file(&data).unwrap().system, res.system);
}

#[test]
fn a_deflated_resource_file_with_graphics_is_written_unpacked() {
    let (system, graphics) = (vec![7; 4096], vec![9; 8192]);
    // `stream_file` writes no graphics segment: the header of version 162 and the deflated pages by hand.
    let flags = (4096 | 0xA) as u64 | (8192u64 | 0x2) << 32;
    let mut file = [&b"RSC8"[..], &162u32.to_le_bytes(), &flags.to_le_bytes()].concat();
    let mut z = flate2::write::DeflateEncoder::new(&mut file, flate2::Compression::default());
    std::io::Write::write_all(&mut z, &[&system[..], &graphics[..]].concat()).unwrap();
    z.finish().unwrap();

    let (dir, path) = temp("deflated-graphics", &empty_archive());
    let mut ed = Rpf8Editor::open(&path, None, None).unwrap();
    ed.set("x64/a.ytd", file).unwrap();
    commit(ed);

    let rpf = Rpf8::open(&path).unwrap();
    let e = &rpf.entries().unwrap()[rpf.find("x64/a.ytd").unwrap()];
    assert!(e.is_resource);
    let stored = rpf.resource_file(e).unwrap();
    assert_eq!(stored.len(), 16 + system.len() + graphics.len());
    let res = parse_resource_file(&stored).unwrap();
    assert_eq!(res.version, 162);
    assert!(res.system == system && res.graphics == graphics);
    std::fs::remove_dir_all(dir).ok();
}
