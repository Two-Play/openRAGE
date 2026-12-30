//! OpenIV packages for GTA IV: the old format 1.1 and the current one, image archives and packages (RPF2), into
//! the `update` folder and back out again. All data is made up.

mod common;

use std::collections::BTreeMap;
use std::io::{Cursor, Write};
use std::path::Path;

use common::{Scratch, write_img};
use openrage_app::oiv::build::ArchiveKind;
use openrage_app::oiv::export::{add_changes, add_folder, mod_changes};
use openrage_app::oiv::install::{Report, group_name, install, preview, uninstall};
use openrage_app::oiv::{Package, PackageBuilder, PackageFormat, PackageGame, PackageInfo};
use rage_rpf::vfs;

/// Its own config folder for this binary: where changes go is a setting.
fn own_config() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let config =
            Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("openrage-app-oiv-gta4-{}", std::process::id()));
        // SAFETY: runs once, before any test of this binary reads the environment; the others wait for it.
        unsafe { std::env::set_var("XDG_CONFIG_HOME", config) };
    });
}

fn fake_game(name: &str) -> Scratch {
    own_config();
    let game = Scratch::new(name);
    game.write("GTAIV.exe", b"");
    write_img(&game, "pc/models/cdimages/things.img", &[("old.dat", b"old"), ("keep.dat", b"keep")]);
    game.write("pc/data/lines.dat", b"first\r\nsecond \x93x\x94\r\nthird\r\n");
    game.write("TLAD/pc/data/lines.dat", b"tlad\r\n");
    game
}

fn zip_of(files: &[(&str, &[u8])]) -> Package {
    let mut buf = Cursor::new(Vec::new());
    let mut zip = zip::ZipWriter::new(&mut buf);
    for (name, data) in files {
        zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap();
    buf.set_position(0);
    Package::read(buf).unwrap()
}

/// Every file below `root` but OpenRAGE's own records.
fn files(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(dir: &Path, root: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            let rel = p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            if rel.contains(".openrage") {
                continue;
            }
            if p.is_dir() {
                walk(&p, root, out);
            } else {
                out.insert(rel, std::fs::read(&p).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

fn read(game: &Path, vpath: &str) -> Option<Vec<u8>> {
    match vfs::resolve(&game.join("update"), vpath, None).ok()? {
        vfs::Node::Gta4File(a, id) => a.read(id).ok(),
        vfs::Node::PlainFile(p) => std::fs::read(p).ok(),
        _ => None,
    }
}

fn steps(r: &Report) -> Vec<(String, String)> {
    r.steps.iter().map(|s| (s.action.to_owned(), s.target.clone())).collect()
}

/// Installs the package as the preview says, leaves the game's own files alone, and takes it back out.
fn install_and_back(game: &Scratch, pkg: &Package, check: impl Fn(&Path)) {
    let before = files(game.path());
    let plan = preview(game.path(), None, pkg).unwrap();
    assert!(plan.blockers.is_empty(), "{:?}", plan.blockers);
    assert_eq!(files(game.path()), before, "a preview writes nothing");
    let done = install(game.path(), None, pkg).unwrap();
    assert_eq!(steps(&done), steps(&plan));
    let after = files(game.path());
    for (name, data) in before.iter().filter(|(n, _)| !n.starts_with("update/")) {
        assert_eq!(after.get(name), Some(data), "{name} of the game itself");
    }
    check(game.path());
    let mut pkg = pkg.clone();
    pkg.choose_only(game.path());
    uninstall(game.path(), &group_name(&pkg)).unwrap();
    assert_eq!(files(game.path()), before, "uninstalled");
}

/// The commands the description of format 1.1 shows, on made-up files.
const OLD: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<package version="1.1">
  <metadata>
    <name>Old</name>
    <author>Somebody</author>
    <target><game>IV</game><game>EFLC</game></target>
    <description>Short</description>
  </metadata>
  <content gameID="IV" name="Install" description="All of it">
    <add source="content\new.txt">pc\data\new.txt</add>
    <archive:open path="pc\models\cdimages\things.img" createIfNotExist="False" type="IMG3">
      <replace source="content\new.dat">old.dat</replace>
      <add source="content\new.dat">new.dat</add>
      <delete>keep.dat</delete>
    </archive:open>
    <archive:open path="pc\test.img" createIfNotExist="True" type="IMG3">
      <add source="content\new.dat">inside.dat</add>
    </archive:open>
    <delete>pc\test.img</delete>
    <text:open path="pc\data\lines.dat" createIfNotExist="False">
      <add>fourth</add>
      <delete condition="Equal">first</delete>
    </text:open>
  </content>
  <content gameID="EFLC" name="Install" description="For the episodes">
    <add source="content\new.txt">TLAD\pc\data\lines.dat</add>
  </content>
</package>"#;

fn old_package() -> Package {
    zip_of(&[("assembly.xml", OLD.as_bytes()), ("content/new.txt", b"new text"), ("content/new.dat", b"new data")])
}

#[test]
fn a_package_of_format_one_is_installed_and_undone() {
    let game = fake_game("oiv4-old");
    let mut pkg = old_package();
    let plan = preview(game.path(), None, &pkg).unwrap();
    assert_eq!(plan.blockers.len(), 1, "a choice is to be made: {:?}", plan.blockers);
    assert!(plan.blockers[0].contains("\"IV: Install\", \"EFLC: Install\""), "{:?}", plan.blockers);
    assert!(install(game.path(), None, &pkg).is_err());
    pkg.choose(0).unwrap();
    install_and_back(&game, &pkg, |g| {
        assert_eq!(read(g, "pc/data/new.txt").as_deref(), Some(&b"new text"[..]));
        let img = "pc/models/cdimages/things.img";
        assert_eq!(read(g, &format!("{img}/old.dat")).as_deref(), Some(&b"new data"[..]));
        assert_eq!(read(g, &format!("{img}/new.dat")).as_deref(), Some(&b"new data"[..]));
        assert_eq!(read(g, &format!("{img}/keep.dat")), None);
        assert!(!g.join("update/pc/test.img").exists(), "created and deleted again");
        let text = read(g, "pc/data/lines.dat").unwrap();
        assert!(text.windows(10).any(|w| w == b"second \x93x\x94"), "bytes that are not UTF-8 stay: {text:?}");
        assert!(!text.starts_with(b"first") && text.windows(6).any(|w| w == b"fourth"));
    });
    pkg.choose(1).unwrap();
    assert_eq!(group_name(&pkg), "Old (EFLC: Install)", "each content is undone by itself");
    install_and_back(&game, &pkg, |g| {
        assert_eq!(read(g, "TLAD/pc/data/lines.dat").as_deref(), Some(&b"new text"[..]));
    });
}

#[test]
fn a_package_for_the_episodes_needs_them() {
    let game = Scratch::new("oiv4-no-episodes");
    own_config();
    game.write("GTAIV.exe", b"");
    let mut pkg = old_package();
    pkg.contents.remove(0);
    let plan = preview(game.path(), None, &pkg).unwrap();
    assert_eq!(plan.blockers, ["the package is for Episodes from Liberty City, not for GTA IV"]);
    assert!(plan.steps.is_empty() && install(game.path(), None, &pkg).is_err());
}

fn new_format(target: &str, content: &str) -> Package {
    let assembly = format!(
        "<package version=\"2.0\" id=\"{{1}}\" target=\"{target}\"><metadata><name>Look</name><version><major>1</major>\
         <minor>0</minor></version></metadata><content>{content}</content></package>"
    );
    zip_of(&[("assembly.xml", assembly.as_bytes()), ("content/a.dat", b"new data")])
}

/// Packages made for GTA IV with OpenIV's own editor call every archive RPF7 and begin paths with a backslash.
#[test]
fn a_package_of_the_current_format_is_installed_though_it_calls_image_archives_rpf7() {
    let game = fake_game("oiv4-new");
    let pkg = new_format(
        "IV",
        r#"<add source="a.dat">\pc\data\lines.dat</add>
           <archive path="\pc\models\cdimages\things.img" createIfNotExist="True" type="RPF7"><add source="a.dat">\old.dat</add></archive>
           <archive path="pc\new\more.img" createIfNotExist="True" type="RPF7"><add source="a.dat">x.dat</add></archive>
           <archive path="common\new.rpf" createIfNotExist="True" type="RPF2"><add source="a.dat">deep\er\x.dat</add></archive>"#,
    );
    install_and_back(&game, &pkg, |g| {
        for file in ["pc/data/lines.dat", "pc/new/more.img/x.dat", "common/new.rpf/deep/er/x.dat"] {
            assert_eq!(read(g, file).as_deref(), Some(&b"new data"[..]), "{file}");
        }
        let img = "pc/models/cdimages/things.img";
        assert_eq!(read(g, &format!("{img}/old.dat")).as_deref(), Some(&b"new data"[..]));
        assert_eq!(read(g, &format!("{img}/keep.dat")).as_deref(), Some(&b"keep"[..]));
    });
}

#[test]
fn what_gta_iv_has_no_place_for_stops_the_installation_before_it_starts() {
    let game = fake_game("oiv4-blockers");
    let blockers =
        |target: &str, content: &str| preview(game.path(), None, &new_format(target, content)).unwrap().blockers;
    let img = r#"<archive path="pc\models\cdimages\things.img" createIfNotExist="False" type="IMG3">"#;
    assert_eq!(
        blockers("IV", &format!("{img}<add source=\"a.dat\">folder\\a.dat</add></archive>")),
        ["pc/models/cdimages/things.img/folder/a.dat: image archives have no folders"]
    );
    assert_eq!(
        blockers("IV", &format!("{img}<archive path=\"b.img\" createIfNotExist=\"True\"/></archive>")),
        ["pc/models/cdimages/things.img/b.img: GTA IV has no archives inside archives"]
    );
    assert_eq!(
        blockers("IV", r#"<archive path="pc\audio\new.rpf" createIfNotExist="True" type="RPF3"/>"#),
        ["archive type RPF3 is not supported for GTA IV"]
    );
    assert_eq!(blockers("Five", ""), ["the package is for GTA V, not for GTA IV"]);
}

fn info() -> PackageInfo {
    PackageInfo { name: "Made".into(), version: "1.2".into(), author: "Tester".into(), ..PackageInfo::default() }
}

/// What the update folder holds becomes a package that puts the same into another copy of the game.
#[test]
fn changes_become_a_package_in_both_formats() {
    let source = fake_game("oiv4-source");
    let pkg = new_format(
        "IV",
        r#"<add source="a.dat">pc\data\lines.dat</add>
           <archive path="pc\models\cdimages\things.img" type="IMG3"><add source="a.dat">new.dat</add><delete>keep.dat</delete></archive>
           <archive path="common\new.rpf" createIfNotExist="True" type="RPF2"><add source="a.dat">deep\x.dat</add></archive>"#,
    );
    install(source.path(), None, &pkg).unwrap();
    let changes = mod_changes(source.path(), None, &mut |_, _, _| true).unwrap();
    for format in [PackageFormat::New, PackageFormat::Old] {
        let mut b = PackageBuilder::for_game(info(), PackageGame::Iv, format);
        let warnings = add_changes(&mut b, source.path(), None, &changes).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let script = b.assembly().unwrap();
        assert!(script.contains("type=\"IMG3\"") && script.contains("type=\"RPF2\""), "{script}");
        let file = source.join("made.oiv");
        b.write(&file).unwrap();
        let made = Package::open(&file).unwrap();
        assert_eq!(made.contents[0].game, "IV");
        let other = fake_game("oiv4-target");
        install_and_back(&other, &made, |g| {
            for file in ["pc/data/lines.dat", "pc/models/cdimages/things.img/new.dat", "common/new.rpf/deep/x.dat"] {
                assert_eq!(read(g, file).as_deref(), Some(&b"new data"[..]), "{file} ({format:?})");
            }
            assert_eq!(read(g, "pc/models/cdimages/things.img/keep.dat"), None);
        });
    }
}

#[test]
fn a_folder_becomes_a_package_and_the_format_says_what_it_cannot_hold() {
    let game = fake_game("oiv4-folder");
    let dir = Scratch::new("oiv4-folder-source");
    dir.write("TLAD/pc/data/lines.dat", b"changed");
    let mut b = PackageBuilder::for_game(info(), PackageGame::Iv, PackageFormat::Old);
    assert_eq!(add_folder(&mut b, dir.path(), Some(game.path())).unwrap(), 1);
    assert!(b.assembly().unwrap().contains("<game>EFLC</game>"), "only the episodes are changed");
    // An image archive the game has is opened, another one created.
    dir.write("pc/models/cdimages/things.img/a.dat", b"a");
    dir.write("pc/new.img/b.dat", b"b");
    let mut b = PackageBuilder::for_game(info(), PackageGame::Iv, PackageFormat::Old);
    add_folder(&mut b, dir.path(), Some(game.path())).unwrap();
    let script = b.assembly().unwrap();
    assert!(script.contains("<game>IV</game>"), "{script}");
    assert!(
        script.contains(r#"path="pc\models\cdimages\things.img" createIfNotExist="False" type="IMG3""#),
        "{script}"
    );
    assert!(script.contains(r#"path="pc\new.img" createIfNotExist="True" type="IMG3""#), "{script}");
    b.archive_kind("pc/audio/sfx/x.rpf", ArchiveKind::Rpf3);
    b.add("pc/audio/sfx/x.rpf/a", b"x".to_vec()).unwrap();
    assert!(b.assembly().unwrap().contains(r#"type="RPF3""#));
    b.add("a.rpf/b.rpf/c", b"x".to_vec()).unwrap();
    assert!(b.assembly().unwrap_err().to_string().contains("no archives inside archives"));
    let five = PackageBuilder::for_game(info(), PackageGame::Five, PackageFormat::Old);
    assert!(five.assembly().is_err(), "there was no format 1.1 for GTA V");
}
