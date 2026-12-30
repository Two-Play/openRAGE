use std::io::{Cursor, Write};

use super::*;

const HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8"?><package version="2.2" id="{A}" target="Five"><metadata><name>N</name></metadata>"#;

fn assembly(content: &str) -> String {
    format!("{HEAD}<content>{content}</content></package>")
}

fn parse_error(content: &str) -> String {
    parse_assembly(&assembly(content)).err().unwrap().to_string()
}

fn zip_of(files: &[(&str, &[u8])]) -> Cursor<Vec<u8>> {
    let mut buf = Cursor::new(Vec::new());
    let mut zip = zip::ZipWriter::new(&mut buf);
    let options = zip::write::SimpleFileOptions::default();
    for (name, data) in files {
        if name.ends_with('/') {
            zip.add_directory(*name, options).unwrap();
        } else {
            zip.start_file(*name, options).unwrap();
            zip.write_all(data).unwrap();
        }
    }
    zip.finish().unwrap();
    buf.set_position(0);
    buf
}

fn read_error(files: &[(&str, &[u8])]) -> String {
    Package::read(zip_of(files)).err().unwrap().to_string()
}

#[test]
fn a_package_needs_an_assembly_with_package_metadata_and_content() {
    assert_eq!(parse_assembly("<package").err().unwrap().to_string(), "assembly.xml is not valid XML");
    assert_eq!(parse_assembly("<other/>").err().unwrap().to_string(), "assembly.xml has no <package> root");
    assert_eq!(
        parse_assembly(r#"<package version="2.0"><content/></package>"#).err().unwrap().to_string(),
        "assembly.xml has no <metadata>"
    );
    assert_eq!(
        parse_assembly(r#"<package version="2.0"><metadata/></package>"#).err().unwrap().to_string(),
        "assembly.xml has no <content>"
    );
}

#[test]
fn formats_one_and_two_are_read() {
    let of = |version: &str| parse_assembly(&assembly("").replace("2.2", version)).err().map(|e| e.to_string());
    assert_eq!([of("1.0"), of("1.1"), of("2.0"), of("2.1")], [None, None, None, None]);
    assert_eq!(of("3.0").unwrap(), "package format 3.0 is not supported (only 1.x and 2.x)");
    assert_eq!(of("11").unwrap(), "package format 11 is not supported (only 1.x and 2.x)");
    let none = assembly("").replace(r#" version="2.2""#, "");
    assert!(parse_assembly(&none).err().unwrap().to_string().ends_with("is not supported (only 1.x and 2.x)"));
}

#[test]
fn a_package_names_the_game_it_is_for() {
    let game = |target: &str| parse_assembly(&assembly("").replace("Five", target)).unwrap().contents[0].clone();
    assert_eq!(game("five").game_name(), "GTA V");
    assert_eq!(game("IV").game_name(), "GTA IV");
    assert_eq!(game("EFLC").game_name(), "Episodes from Liberty City");
    assert_eq!(game("Payne").game_name(), "Max Payne 3");
    assert_eq!(game("Six").game_name(), "Six");
}

/// The commands and the layout of the example in the specification of format 1.1, with made-up words.
const OLD: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<package version="1.1">
  <metadata>
    <name>Old</name>
    <author>Somebody</author>
    <target><game>IV</game><game>EFLC</game></target>
    <description>Short.</description>
    <largeDescription displayName="More" link="https://example.org/" linkTitle="Page"><![CDATA[Long.]]></largeDescription>
  </metadata>
  <content gameID="IV" name="Install" description="All of it">
    <add source="content\a.txt">temp\a.txt</add>
    <replace source="content\b.txt">b.txt</replace>
    <archive:open path="pc\test.img" createIfNotExist="True" type="IMG3">
      <add source="content\a.txt">a.txt</add>
      <delete>old.txt</delete>
    </archive:open>
    <text:open path="temp\a.txt" createIfNotExist="False">
      <insert where="After" line="5" condition="Equal">last</insert>
      <delete condition="Mask">#*</delete>
    </text:open>
    <archive:rebuild path="pc\test.img" />
  </content>
  <content gameID="IV" name="Only the text" description="Less"/>
  <content gameID="EFLC" name="Install" description="All of it"/>
</package>"#;

#[test]
fn the_commands_of_format_one_are_read_though_their_prefixes_are_not_declared() {
    let p = parse_assembly(OLD).unwrap();
    assert_eq!((p.target.as_str(), p.contents.len()), ("IV, EFLC", 3));
    let m = &p.metadata;
    assert_eq!((m.name.as_str(), m.version.as_str(), m.author.as_str()), ("Old", "", "Somebody"));
    assert_eq!((m.web.as_str(), m.large_description.as_str()), ("https://example.org/", "Long."));
    let labels: Vec<String> = p.contents.iter().map(Content::label).collect();
    assert_eq!(labels, ["IV: Install", "IV: Only the text", "EFLC: Install"]);
    let c = &p.contents[0].commands;
    assert!(matches!(&c[0], Command::Add { source, target } if source == "content\\a.txt" && target == "temp\\a.txt"));
    assert!(matches!(&c[1], Command::Add { target, .. } if target == "b.txt"));
    let Command::Archive { path, create: true, kind, commands } = &c[2] else { panic!("{:?}", c[2]) };
    assert_eq!((path.as_str(), kind.as_str(), commands.len()), ("pc\\test.img", "IMG3", 2));
    let Command::Text { create: false, commands, .. } = &c[3] else { panic!("{:?}", c[3]) };
    assert_eq!(commands[1], TextCmd::Delete { line: "#*".into(), condition: Condition::Mask });
    assert!(matches!(&c[4], Command::Defragment { archive } if archive == "pc\\test.img"));
    // A package that does declare them is read as well.
    let declared = OLD.replace("version=\"1.1\"", "version=\"1.1\" xmlns:archive=\"a\" xmlns:text=\"t\"");
    assert_eq!(parse_assembly(&declared).unwrap().contents[0].commands.len(), 5);
}

#[test]
fn sources_of_format_one_count_from_the_package_itself() {
    let pkg = Package::read(zip_of(&[
        ("assembly.xml", OLD.as_bytes()),
        ("content/a.txt", b"in content"),
        ("other/b.txt", b"beside it"),
    ]))
    .unwrap();
    assert_eq!(pkg.file("content\\A.txt"), Some(&b"in content"[..]));
    assert_eq!(pkg.file("other/b.txt"), Some(&b"beside it"[..]));
    assert_eq!(pkg.file("a.txt"), None);
}

#[test]
fn several_contents_are_a_choice_to_make() {
    let mut pkg = parse_assembly(OLD).unwrap();
    assert!(pkg.chosen().is_none(), "never the first one without a word");
    assert!(pkg.choose(3).is_err());
    pkg.choose(1).unwrap();
    assert_eq!(pkg.chosen().unwrap().name, "Only the text");
    assert_eq!(parse_assembly(&assembly("")).unwrap().chosen().unwrap().game, "Five");
}

#[test]
fn unknown_commands_and_missing_attributes_are_errors() {
    assert_eq!(parse_error("<frobnicate/>"), "unknown package command <frobnicate>");
    assert_eq!(parse_error("<add>x</add>"), "<add> without source");
    assert_eq!(parse_error("<archive/>"), "<archive> without path");
    assert_eq!(parse_error("<text/>"), "<text> without path");
    assert_eq!(parse_error("<xml/>"), "<xml> without path");
    assert_eq!(parse_error("<pso/>"), "<pso> without path");
}

#[test]
fn damaged_text_commands_are_errors() {
    assert_eq!(parse_error(r#"<text path="a"><append/></text>"#), "unknown text command <append>");
    assert_eq!(
        parse_error(r#"<text path="a"><delete condition="bogus">x</delete></text>"#),
        "unknown text condition \"bogus\""
    );
}

#[test]
fn damaged_xml_commands_are_errors() {
    assert_eq!(parse_error(r#"<xml path="a"><add>x</add></xml>"#), "XML command without xpath");
    assert_eq!(parse_error(r#"<xml path="a"><move xpath="/A"/></xml>"#), "unknown XML command <move>");
}

#[test]
fn text_commands_read_their_attributes() {
    let p = parse_assembly(&assembly(
        r#"<text path="a.txt"><insert line="L">after by default</insert><insert where="BEFORE" line="L" condition="StartsWith">b</insert><replace line="R" condition="mask">c</replace><add>d</add><delete>e</delete></text>"#,
    ))
    .unwrap();
    let Command::Text { path, create, commands } = &p.contents[0].commands[0] else { panic!() };
    assert_eq!((path.as_str(), *create), ("a.txt", false));
    assert_eq!(
        commands,
        &[
            TextCmd::Insert {
                before: false,
                line: "L".into(),
                condition: Condition::Equal,
                text: "after by default".into()
            },
            TextCmd::Insert { before: true, line: "L".into(), condition: Condition::StartWith, text: "b".into() },
            TextCmd::Replace { line: "R".into(), condition: Condition::Mask, text: "c".into() },
            TextCmd::Add("d".into()),
            TextCmd::Delete { line: "e".into(), condition: Condition::Equal },
        ]
    );
}

#[test]
fn xml_commands_read_where_to_append() {
    let xml = |append: &str| {
        let attr = if append.is_empty() { String::new() } else { format!(r#" append="{append}""#) };
        let p =
            parse_assembly(&assembly(&format!(r#"<xml path="a.xml"><add xpath="/A"{attr}><B/></add></xml>"#))).unwrap();
        let Command::Xml { commands, .. } = &p.contents[0].commands[0] else { panic!() };
        let XmlCmd::Add { append, .. } = &commands[0] else { panic!() };
        *append
    };
    assert_eq!(
        [xml(""), xml("First"), xml("Last"), xml("before"), xml("AFTER"), xml("sideways")],
        [Append::Last, Append::First, Append::Last, Append::Before, Append::After, Append::Last]
    );
}

#[test]
fn xml_content_keeps_its_markup_and_loses_the_common_indent() {
    let p = parse_assembly(&assembly(
        "<xml path=\"a.xml\"><replace xpath=\"/A\">\n        <Item>\n          <Name>x</Name>\n        </Item>\n      </replace></xml>",
    ))
    .unwrap();
    let Command::Xml { commands, .. } = &p.contents[0].commands[0] else { panic!() };
    assert_eq!(
        commands[0],
        XmlCmd::Replace { xpath: "/A".into(), content: "<Item>\n  <Name>x</Name>\n</Item>".into() }
    );
    let p = parse_assembly(&assembly(r#"<xml path="a.xml"><replace xpath="/A"/></xml>"#)).unwrap();
    let Command::Xml { commands, .. } = &p.contents[0].commands[0] else { panic!() };
    assert_eq!(commands[0], XmlCmd::Replace { xpath: "/A".into(), content: String::new() });
}

#[test]
fn metadata_has_defaults_for_what_the_package_leaves_out() {
    let p = parse_assembly(&assembly("")).unwrap();
    assert_eq!((p.metadata.name.as_str(), p.metadata.version.as_str(), p.metadata.author.as_str()), ("N", "", ""));
    assert_eq!((p.id.as_str(), p.target.as_str(), p.format_version.as_str()), ("{A}", "Five", "2.2"));
    let full = format!(
        "{}<metadata><name> Name </name><version><major>3</major><minor>4</minor></version><author><displayName>Me</displayName><web>https://example.org</web></author><description>Short</description><largeDescription>Long</largeDescription><licence>MIT</licence></metadata><content/></package>",
        HEAD.split("<metadata>").next().unwrap()
    );
    let m = parse_assembly(&full).unwrap().metadata;
    assert_eq!(
        (m.name.as_str(), m.version.as_str(), m.author.as_str(), m.web.as_str()),
        ("Name", "3.4", "Me", "https://example.org")
    );
    assert_eq!((m.description.as_str(), m.large_description.as_str(), m.licence.as_str()), ("Short", "Long", "MIT"));
}

#[test]
fn an_archive_command_defaults_to_rpf7_and_nests() {
    let p = parse_assembly(&assembly(
        r#"<archive path="a.rpf" createIfNotExist="TRUE"><archive path="b.rpf" type="RPF8"><delete> x.txt </delete></archive></archive><defragmentation/>"#,
    ))
    .unwrap();
    let Command::Archive { create, kind, commands, .. } = &p.contents[0].commands[0] else { panic!() };
    assert_eq!((*create, kind.as_str()), (true, "RPF7"));
    let Command::Archive { create, kind, commands, .. } = &commands[0] else { panic!() };
    assert_eq!((*create, kind.as_str()), (false, "RPF8"));
    assert!(matches!(&commands[0], Command::Delete { target } if target == "x.txt"));
    assert!(matches!(&p.contents[0].commands[1], Command::Defragment { archive } if archive.is_empty()));
}

#[test]
fn a_file_that_is_not_a_zip_is_not_a_package() {
    assert_eq!(
        Package::read(Cursor::new(b"plain text".to_vec())).err().unwrap().to_string(),
        "not a valid .oiv (ZIP) package"
    );
}

#[test]
fn a_package_without_an_assembly_is_an_error() {
    assert_eq!(read_error(&[("content/a.txt", b"x")]), "package has no assembly.xml");
    assert_eq!(read_error(&[]), "package has no assembly.xml");
}

#[test]
fn a_damaged_assembly_is_an_error_even_with_a_byte_order_mark() {
    assert_eq!(read_error(&[("assembly.xml", b"\xef\xbb\xbf<package")]), "assembly.xml is not valid XML");
}

#[test]
fn content_files_are_found_ignoring_case_slashes_and_folders() {
    let mut xml = b"\xef\xbb\xbf".to_vec();
    xml.extend(assembly(r#"<add source="Sub\File.TXT">x</add>"#).bytes());
    let pkg = Package::read(zip_of(&[
        ("Assembly.XML", &xml),
        ("content/", b""),
        ("CONTENT\\Sub\\file.txt", b"data"),
        ("content/other.bin", b"other"),
        ("icon.PNG", b"png"),
        ("readme.txt", b"ignored"),
    ]))
    .unwrap();
    assert_eq!(pkg.file("sub/file.txt"), Some(&b"data"[..]));
    assert_eq!(pkg.file("\\Sub\\FILE.txt"), Some(&b"data"[..]));
    assert_eq!(pkg.file("/OTHER.bin"), Some(&b"other"[..]));
    assert_eq!(pkg.file("readme.txt"), None);
    assert_eq!(pkg.file("missing"), None);
    assert_eq!(pkg.icon.as_deref(), Some(&b"png"[..]));
    assert!(
        matches!(&pkg.contents[0].commands[0], Command::Add { source, target } if source == "Sub\\File.TXT" && target == "x")
    );
}
