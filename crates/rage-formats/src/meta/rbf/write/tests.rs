use super::*;

/// A made-up file: a list of lines, each with a number, a flag, a place, a name and text.
fn file(rule: Names, lines: &[(u32, &str)]) -> Vec<u8> {
    let line = |(id, text): &(u32, &str)| {
        Value::Element(Element {
            name: "Item".into(),
            attributes: vec![Value::Str("key".into(), format!("k{id}")), Value::Uint("order".into(), *id)],
            children: vec![
                Value::Uint("Id".into(), *id),
                Value::Bool("On".into(), id % 2 == 0),
                Value::Float3("At".into(), [1.0, 2.5, -3.0]),
                Value::Str("Name".into(), String::new()),
                Value::Element(Element {
                    name: "Text".into(),
                    children: vec![Value::Bytes([text.as_bytes(), &[0]].concat())],
                    ..Default::default()
                }),
                Value::Element(Element {
                    name: "Bytes".into(),
                    attributes: vec![Value::Str("content".into(), "char_array".into())],
                    children: vec![Value::Bytes(vec![1, 2, 3])],
                    ..Default::default()
                }),
            ],
            words: [0, 7],
            ..Default::default()
        })
    };
    let root = Element { name: "Lines".into(), children: lines.iter().map(line).collect(), ..Default::default() };
    write_file(&Raw { names: rule, root }).unwrap()
}

fn error(original: &[u8], xml: &str) -> String {
    from_xml(original, xml).unwrap_err().to_string()
}

#[test]
fn unchanged_xml_gives_the_same_file() {
    for rule in [Names::ByName, Names::ByNameAndType] {
        let original = file(rule, &[(1, "one"), (2, "two & <three>")]);
        let xml = to_xml(&original).unwrap().0;
        assert_eq!(from_xml(&original, &xml).unwrap(), original, "{rule:?}");
    }
}

#[test]
fn changes_are_written_as_the_original_stores_them() {
    let original = file(Names::ByNameAndType, &[(1, "one"), (2, "two")]);
    let xml = to_xml(&original).unwrap().0;
    let changed = xml
        .replace("<Text>one</Text>", "<Text>something longer</Text>")
        .replace("0x00000002", "0x00000004")
        .replace("k2", "k4")
        .replace("order=\"2\"", "order=\"4\"");
    let want = file(Names::ByNameAndType, &[(1, "something longer"), (4, "two")]);
    assert_eq!(from_xml(&original, &changed).unwrap(), want);
}

#[test]
fn elements_can_be_added_and_removed() {
    let original = file(Names::ByName, &[(1, "one"), (2, "two")]);
    let three = to_xml(&file(Names::ByName, &[(1, "one"), (2, "two"), (3, "three")])).unwrap().0;
    assert_eq!(from_xml(&original, &three).unwrap(), file(Names::ByName, &[(1, "one"), (2, "two"), (3, "three")]));
    let one = to_xml(&file(Names::ByName, &[(2, "two")])).unwrap().0;
    assert_eq!(from_xml(&original, &one).unwrap(), file(Names::ByName, &[(2, "two")]));
}

#[test]
fn what_the_original_does_not_have_is_refused() {
    let original = file(Names::ByName, &[(1, "one")]);
    let xml = to_xml(&original).unwrap().0;
    assert!(error(&original, &xml.replace("Name", "Title")).contains("no <Title> in <Item>"));
    assert!(error(&original, &xml.replace("key=", "lock=")).contains("no attribute lock"));
    assert!(error(&original, &xml.replace("0x00000001", "many")).contains("not written the way it was"));
    assert!(error(&original, &xml.replace("Lines", "Rows")).contains("root element"));
    assert!(error(&original, "<Lines>").contains("XML"));
}

#[test]
fn a_file_its_xml_does_not_show_in_full_is_refused() {
    // Bytes after the end of the root.
    let mut original = file(Names::ByName, &[(1, "one")]);
    let xml = to_xml(&original).unwrap().0;
    original.push(9);
    assert!(error(&original, &xml).contains("does not know"));
    // A control character, which XML cannot hold.
    let original = file(Names::ByName, &[(1, "o\u{1}ne")]);
    let xml = to_xml(&original).unwrap().0;
    assert!(error(&original, &xml).contains("XML cannot show everything"));
}
