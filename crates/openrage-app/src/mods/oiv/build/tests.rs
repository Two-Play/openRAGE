use std::io::Cursor;

use super::*;
use crate::mods::oiv::package::{Command, Package, XmlCmd};

fn info() -> PackageInfo {
    PackageInfo {
        name: "My <cars> & more".into(),
        version: "1.2 Beta".into(),
        author: "Me".into(),
        description: "Short".into(),
        large_description: "Long ]]> text".into(),
        ..PackageInfo::default()
    }
}

fn read_back(builder: &PackageBuilder) -> Package {
    let mut buf = Cursor::new(Vec::new());
    builder.write_to(&mut buf).unwrap();
    buf.set_position(0);
    Package::read(buf).unwrap()
}

#[test]
fn versions_are_major_minor_and_a_tag() {
    assert_eq!(parse_version("1.2 Beta").unwrap(), (1, 2, "Beta".into()));
    assert_eq!(parse_version("3").unwrap(), (3, 0, String::new()));
    assert!(parse_version("one").unwrap_err().to_string().contains("major.minor"));
}

#[test]
fn a_package_needs_a_name_an_author_and_a_png_icon() {
    let mut i = info();
    check_info(&i).unwrap();
    i.icon = Some(b"GIF89a".to_vec());
    assert!(check_info(&i).unwrap_err().to_string().contains("PNG"));
    i.icon = None;
    i.author.clear();
    assert!(check_info(&i).unwrap_err().to_string().contains("author"));
    assert!(
        PackageBuilder::new(info())
            .write_to(Cursor::new(Vec::new()))
            .unwrap_err()
            .to_string()
            .contains("changes nothing")
    );
}

#[test]
fn paths_become_nested_archives_and_read_back() {
    let mut b = PackageBuilder::new(info());
    b.add("mods/update/update.rpf/common/data/a.meta", b"a".to_vec()).unwrap();
    b.add("update/update.rpf/x64/inner.rpf/b.txt", b"b".to_vec()).unwrap();
    b.delete("update/update.rpf/common/data/old.dat").unwrap();
    b.create_archive("update/x64/dlcpacks/mine/dlc.rpf").unwrap();
    b.add("update/x64/dlcpacks/mine/dlc.rpf/setup2.xml", b"<x/>".to_vec()).unwrap();
    b.add("scripts/readme.txt", b"r".to_vec()).unwrap();
    b.xml_add(
        "update/update.rpf/common/data/dlclist.xml",
        "/SMandatoryPacksData/Paths",
        Append::Last,
        "<Item>dlcpacks:/mine/</Item>",
    )
    .unwrap();
    // Adding the same file twice keeps the newer one only.
    b.add("update/update.rpf/common/data/a.meta", b"a2".to_vec()).unwrap();

    let p = read_back(&b);
    assert_eq!(p.metadata.name, "My <cars> & more");
    assert_eq!(p.metadata.version, "1.2 Beta");
    assert_eq!(p.metadata.large_description, "Long ]]> text");
    assert_eq!(p.target, "Five");
    assert_eq!(p.file("update/update.rpf/common/data/a.meta"), Some(&b"a2"[..]));
    assert_eq!(p.contents[0].commands.len(), 3, "{:?}", p.contents[0].commands);
    let Command::Archive { path, create: false, commands, .. } = &p.contents[0].commands[0] else {
        panic!("{:?}", p.contents[0].commands[0])
    };
    assert_eq!(path, "update\\update.rpf");
    assert!(matches!(&commands[0], Command::Add { target, .. } if target == "common\\data\\a.meta"));
    assert!(matches!(&commands[1], Command::Archive { path, create: false, .. } if path == "x64\\inner.rpf"));
    assert!(matches!(&commands[2], Command::Delete { target } if target == "common\\data\\old.dat"));
    let Command::Xml { path, commands: xml } = &commands[3] else { panic!("{:?}", commands[3]) };
    assert_eq!(path, "common\\data\\dlclist.xml");
    assert_eq!(
        xml[0],
        XmlCmd::Add {
            xpath: "/SMandatoryPacksData/Paths".into(),
            append: Append::Last,
            content: "<Item>dlcpacks:/mine/</Item>".into()
        }
    );
    let Command::Archive { path, create: true, .. } = &p.contents[0].commands[1] else {
        panic!("{:?}", p.contents[0].commands[1])
    };
    assert_eq!(path, "update\\x64\\dlcpacks\\mine\\dlc.rpf");
    assert!(matches!(&p.contents[0].commands[2], Command::Add { target, .. } if target == "scripts\\readme.txt"));
}

#[test]
fn deleting_needs_an_archive_and_paths_stay_in_the_game() {
    let mut b = PackageBuilder::new(info());
    assert!(b.delete("scripts/x.asi").unwrap_err().to_string().contains("only remove files inside archives"));
    assert!(b.add("../x", vec![]).is_err());
    assert!(b.add("C:/x", vec![]).is_err());
    assert!(b.create_archive("update/x.txt").is_err());
}
