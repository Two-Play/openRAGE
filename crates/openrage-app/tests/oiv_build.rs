//! Making OpenIV packages and installing them again: from the changes of the
//! mods folder, from a folder and from a DLC pack.

mod common;

use std::path::{Path, PathBuf};

use common::Scratch;
use openrage_app::dlc_pack::{self, Destination, Kind, Spec};
use openrage_app::install::{self, Op};
use openrage_app::oiv::export::{add_changes, add_folder, mod_changes};
use openrage_app::oiv::install::install as install_package;
use openrage_app::oiv::{Package, PackageBuilder, PackageInfo};
use rage_rpf::ArchiveWriter;
use rage_rpf::vfs::{self, Node};

const DLCLIST: &str =
    "<SMandatoryPacksData>\n\t<Paths>\n\t\t<Item>dlcpacks:/mpbeach/</Item>\n\t</Paths>\n</SMandatoryPacksData>\n";

fn game(s: &Scratch, name: &str) -> PathBuf {
    let mut w = ArchiveWriter::new();
    w.add_file("common/data/dlclist.xml", DLCLIST.as_bytes().to_vec()).unwrap();
    w.add_file("common/data/settings.txt", b"a=1\n".to_vec()).unwrap();
    w.add_file("common/data/old.dat", b"old".to_vec()).unwrap();
    s.write(&format!("{name}/update/update.rpf"), &w.build().unwrap());
    s.write(&format!("{name}/GTA5.exe"), b"");
    s.join(name)
}

fn info() -> PackageInfo {
    PackageInfo { name: "Round trip".into(), author: "Tester".into(), ..PackageInfo::default() }
}

/// A file as the game sees it with its mods folder, or `None`.
fn read(game: &Path, vpath: &str) -> Option<Vec<u8>> {
    let mods = game.join("mods");
    match vfs::resolve(&mods, vpath, None).ok()? {
        Node::ArchiveFile(rpf, id) => rpf.read(id).ok(),
        Node::PlainFile(p) => std::fs::read(p).ok(),
        _ => None,
    }
}

fn install_into(game: &Path, oiv: &Path) {
    install_package(game, None, &Package::open(oiv).unwrap()).unwrap();
}

#[test]
fn the_changes_of_the_mods_folder_install_the_same_elsewhere() {
    let s = Scratch::new("oiv-changes");
    let a = game(&s, "a");
    let ops = [
        ("common/data/new.meta".to_owned(), Op::Set(b"<new/>".to_vec())),
        ("common/data/settings.txt".to_owned(), Op::Set(b"a=2\n".to_vec())),
        ("common/data/old.dat".to_owned(), Op::Remove),
    ];
    install::apply(&a, None, "update/update.rpf", &ops, "edits").unwrap();
    dlc_pack::create(Some(&a), None, &Spec::new("mycars", Kind::Empty), &Destination::Game).unwrap();
    s.write("a/mods/scripts/readme.txt", b"loose");

    let changes = mod_changes(&a, None, &mut |_, _, _| {}).unwrap();
    let mut b = PackageBuilder::new(info());
    let warnings = add_changes(&mut b, &a, None, &changes).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    let oiv = s.join("changes.oiv");
    b.write(&oiv).unwrap();
    let assembly = b.assembly().unwrap();
    assert!(assembly.contains("<add xpath=\"/SMandatoryPacksData/Paths\" append=\"Last\">"), "{assembly}");
    assert!(!assembly.contains("source=\"update/update.rpf/common/data/dlclist.xml\""), "the list is not replaced");

    let other = game(&s, "b");
    install_into(&other, &oiv);
    assert_eq!(read(&other, "update/update.rpf/common/data/new.meta").unwrap(), b"<new/>");
    assert_eq!(read(&other, "update/update.rpf/common/data/settings.txt").unwrap(), b"a=2\n");
    assert!(read(&other, "update/update.rpf/common/data/old.dat").is_none());
    // A new loose file goes into the game folder, where loaders look for files.
    assert_eq!(std::fs::read(other.join("scripts/readme.txt")).unwrap(), b"loose");
    let list = String::from_utf8(read(&other, "update/update.rpf/common/data/dlclist.xml").unwrap()).unwrap();
    assert!(list.contains("dlcpacks:/mpbeach/") && list.contains("dlcpacks:/mycars/"), "{list}");
    assert!(read(&other, "update/x64/dlcpacks/mycars/dlc.rpf/setup2.xml").is_some());
}

#[test]
fn a_folder_laid_out_like_the_game_becomes_a_package() {
    let s = Scratch::new("oiv-folder");
    s.write("src/update/update.rpf/common/data/new.meta", b"<n/>");
    s.write("src/update/x64/dlcpacks/mine/dlc.rpf/setup2.xml", b"<s/>");
    s.write("src/Thumbs.db", b"x");
    let a = game(&s, "a");
    let mut b = PackageBuilder::new(info());
    assert_eq!(add_folder(&mut b, &s.join("src"), Some(&a)).unwrap(), 2);
    let assembly = b.assembly().unwrap();
    assert!(assembly.contains("<archive path=\"update\\update.rpf\" createIfNotExist=\"False\""), "{assembly}");
    assert!(assembly.contains("<archive path=\"update\\x64\\dlcpacks\\mine\\dlc.rpf\" createIfNotExist=\"True\""));
    let oiv = s.join("folder.oiv");
    b.write(&oiv).unwrap();
    install_into(&a, &oiv);
    assert_eq!(read(&a, "update/update.rpf/common/data/new.meta").unwrap(), b"<n/>");
    assert_eq!(read(&a, "update/x64/dlcpacks/mine/dlc.rpf/setup2.xml").unwrap(), b"<s/>");
    assert!(add_folder(&mut PackageBuilder::new(info()), &s.join("missing"), None).is_err());
}

#[test]
fn a_dlc_pack_as_a_package_installs_the_pack_and_lists_it() {
    let s = Scratch::new("oiv-dlc");
    let oiv = s.join("out/mycars.oiv");
    let dest = Destination::Package { path: oiv.clone(), info: info() };
    let created = dlc_pack::create(None, None, &Spec::new("mycars", Kind::Empty), &dest).unwrap();
    assert!(created.listed && created.path == oiv && oiv.is_file());

    let g = game(&s, "g");
    install_into(&g, &oiv);
    assert!(read(&g, "update/x64/dlcpacks/mycars/dlc.rpf/content.xml").is_some());
    let list = String::from_utf8(read(&g, "update/update.rpf/common/data/dlclist.xml").unwrap()).unwrap();
    assert!(list.contains("<Item>dlcpacks:/mycars/</Item>"), "{list}");
}

/// Another program may write a large file over the old one, at its place and with its size.
#[test]
fn a_large_file_overwritten_in_its_place_is_in_the_package() {
    let s = Scratch::new("oiv-inplace");
    let a = game(&s, "a");
    let archive = |fill: u8, note: &[u8]| {
        let mut w = ArchiveWriter::new();
        // Random enough to be stored as it is.
        let mut x = 7u32;
        let mut noise = || {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (x >> 24) as u8 ^ fill
        };
        w.add_file("sfx/long.awc", (0..400_000).map(|_| noise()).collect::<Vec<u8>>()).unwrap();
        w.add_file("sfx/note.txt", note.to_vec()).unwrap();
        w.build().unwrap()
    };
    s.write("a/x64/audio/sfx.rpf", &archive(0, b"1"));
    s.write("a/mods/x64/audio/sfx.rpf", &archive(0x55, b"2"));
    let mut found: Vec<String> =
        mod_changes(&a, None, &mut |_, _, _| {}).unwrap().into_iter().map(|c| c.vpath).collect();
    found.sort();
    assert_eq!(found, ["x64/audio/sfx.rpf/sfx/long.awc", "x64/audio/sfx.rpf/sfx/note.txt"]);
}
