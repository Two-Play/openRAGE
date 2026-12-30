use super::*;
use rage_core::hash::joaat;

fn nm(name: &str) -> u32 {
    names::register([name]);
    joaat(name)
}

fn put(d: &mut [u8], at: usize, bytes: &[u8]) {
    d[at..at + bytes.len()].copy_from_slice(bytes);
}

const ITEM: usize = 0x30;

/// The names are not those of other tests: all tests share one list of names,
/// which knows one spelling of each.
///
/// A made-up file: a list of structures `gwList` (a number `gwNumber`, a string `gwShort`
/// and a list of numbers `gwValues`) with two entries, a string `gwText` and a list of
/// pointers `gwPointers` to such a structure.
fn file(pages: u8) -> Resource {
    let root = Resource::ROOT;
    let mut s = vec![0u8; 0x600];
    let pointer = |to: usize| (root + to as u64).to_le_bytes();
    let packed = |block: u64, offset: u64| (block | offset << 20).to_le_bytes();
    put(&mut s, 8, &pointer(0x80));
    put(&mut s, 0x88, &[pages, 0]);
    put(&mut s, 0x10, b"0DRP\x7a\0\0\0");
    put(&mut s, 0x20, &[1]);
    put(&mut s, 0x28, &pointer(0x100));
    put(&mut s, 0x38, &pointer(0x300));
    put(&mut s, 0x48, &[2, 0, 0, 0, 4, 0]);
    // The structures and their entries.
    let array = |kind: u8, key: u32| (ARRAYINFO, 0u32, kind, key);
    let root_entries = [
        array(ty::STRUCTURE, nm("GwItem")),
        (nm("gwList"), 0, ty::ARRAY, 0),
        (nm("gwText"), 0x10, ty::CHAR_POINTER, 0),
        array(ty::STRUCTURE_POINTER, 0),
        (nm("gwPointers"), 0x20, ty::ARRAY, 0),
    ];
    let item_entries = [
        (nm("gwNumber"), 0, ty::UINT, 0),
        (nm("gwShort"), 0x10, ty::CHAR_POINTER, 0),
        array(ty::UINT, 0),
        (nm("gwValues"), 0x20, ty::ARRAY, 0),
    ];
    for (i, (name, size, at, entries)) in
        [("GwRoot", 0x30u32, 0x180, &root_entries[..]), ("GwItem", ITEM as u32, 0x200, &item_entries[..])]
            .into_iter()
            .enumerate()
    {
        let info = 0x100 + i * 0x20;
        put(&mut s, info, &nm(name).to_le_bytes());
        put(&mut s, info + 0x10, &pointer(at));
        put(&mut s, info + 0x18, &size.to_le_bytes());
        put(&mut s, info + 0x1E, &(entries.len() as u16).to_le_bytes());
        for (k, (name, offset, kind, key)) in entries.iter().enumerate() {
            put(&mut s, at + k * 16, &name.to_le_bytes());
            put(&mut s, at + k * 16 + 4, &offset.to_le_bytes());
            put(&mut s, at + k * 16 + 8, &[*kind]);
            put(&mut s, at + k * 16 + 12, &key.to_le_bytes());
        }
    }
    let blocks =
        [(nm("GwRoot"), 0x30u32, 0x400), (nm("GwItem"), 2 * ITEM as u32, 0x440), (0x15, 8, 0x4A0), (0x10, 0x20, 0x4C0)];
    for (i, (name, len, at)) in blocks.into_iter().enumerate() {
        put(&mut s, 0x300 + i * 16, &name.to_le_bytes());
        put(&mut s, 0x304 + i * 16, &len.to_le_bytes());
        put(&mut s, 0x308 + i * 16, &pointer(at));
    }
    // The data.
    put(&mut s, 0x400, &packed(2, 0));
    put(&mut s, 0x408, &[2, 0, 2, 0]);
    put(&mut s, 0x410, &packed(4, 0));
    put(&mut s, 0x418, &[20, 0, 21, 0]);
    put(&mut s, 0x4C0, b"twenty characters ..");
    for (i, at) in [0x440, 0x440 + ITEM].into_iter().enumerate() {
        put(&mut s, at, &[i as u8 + 1, 0, 0, 0, 0xEE]);
        put(&mut s, at + 0x10, b"abc");
        put(&mut s, at + 0x1F, &[0x83]);
    }
    put(&mut s, 0x460, &packed(3, 0));
    put(&mut s, 0x468, &[2, 0, 2, 0]);
    put(&mut s, 0x4A0, &[7, 0, 0, 0, 8, 0, 0, 0]);
    Resource { version: VERSION_RDR2, system: s, graphics: Vec::new() }
}

fn xml(res: &Resource) -> String {
    let (xml, problems) = to_xml(res).unwrap();
    assert!(problems.is_empty(), "{problems:?}");
    xml
}

fn edited(res: Resource, new: &str) -> Resource {
    let (out, changes) = edit_xml(res, new).unwrap();
    assert!(!changes.is_empty());
    assert_eq!(xml(&out), new);
    out
}

const LAST: &str = "  </Item>\n </gwList>";

#[test]
fn nothing_changes_without_an_edit() {
    let res = file(1);
    let (same, changes) = edit_xml(file(1), &xml(&res)).unwrap();
    assert!(same.system == res.system && changes.is_empty());
}

#[test]
fn entries_are_added_in_front_between_and_behind_and_removed_again() {
    let before = xml(&file(1));
    let item = "  <Item>\n   <gwNumber value=\"9\" />\n   <gwShort>a text of more than 15</gwShort>\n   <gwValues>1 2 3 4</gwValues>\n  </Item>\n";
    let first = before.find("  <Item>").unwrap();
    let second = first + 1 + before[first + 1..].find("  <Item>").unwrap();
    for at in [first, second, before.find(" </gwList>").unwrap()] {
        let more = format!("{}{item}{}", &before[..at], &before[at..]);
        let grown = edited(file(1), &more);
        // All that was there still is, but for the header of the list and the file's own.
        let changed = (0x80..0x600).filter(|i| grown.system[*i] != file(1).system[*i]).collect::<Vec<_>>();
        assert!(changed.iter().all(|i| (0x400..0x410).contains(i)), "{changed:x?}");
        // The byte the XML does not show is that of the other entries.
        let meta = parse(&grown).unwrap();
        let list = meta.blocks.iter().rfind(|b| b.name == nm("GwItem")).unwrap();
        assert!(list.data.chunks(ITEM).all(|item| item[4] == 0xEE) && list.data.len() == 3 * ITEM);
        edited(grown, &before);
    }
}

#[test]
fn an_empty_list_and_a_list_of_pointers_get_entries() {
    let before = xml(&file(1));
    let pointers = "<gwPointers>\n  <Item type=\"GwItem\">\n   <gwNumber value=\"3\" />\n   <gwShort></gwShort>\n   <gwValues />\n  </Item>\n </gwPointers>";
    assert!(before.contains("<gwPointers />"), "{before}");
    let grown = edited(file(1), &before.replace("<gwPointers />", pointers));
    let two = pointers.replace(" </gwPointers>", &pointers["<gwPointers>\n".len()..]).replacen(
        "value=\"3\"",
        "value=\"4\"",
        1,
    );
    let grown = edited(grown, &before.replace("<gwPointers />", &two));
    edited(grown, &before);
    let emptied = format!(
        "{} <gwList itemType=\"GwItem\" />{}",
        &before[..before.find(" <gwList").unwrap()],
        &before[before.find(LAST).unwrap() + LAST.len()..]
    );
    let empty = edited(file(1), &emptied);
    edited(empty, &before);
}

#[test]
fn strings_get_longer_and_shorter() {
    let before = xml(&file(1));
    for (old, new) in [
        ("<gwText>twenty characters ..", "<gwText>more than the twenty characters &amp; ü"),
        ("<gwText>twenty characters ..", "<gwText>short"),
        ("<gwText>twenty characters ..", "<gwText>"),
        ("<gwShort>abc", "<gwShort>exactly 16 bytes"),
        ("<gwValues>7 8", "<gwValues>7 8 9"),
        ("<gwValues>7 8", "<gwValues>8"),
    ] {
        let grown = edited(file(1), &before.replacen(old, new, 1));
        edited(grown, &before);
    }
}

#[test]
fn several_pages_become_one_and_what_is_not_known_is_refused() {
    let before = xml(&file(1));
    let longer = before.replace("twenty", "one and twenty");
    assert_eq!(edited(file(2), &longer).system[0x88..0x8A], [1, 0]);
    let unknown = before.replace("<gwPointers />", "<gwPointers><Item type=\"Unknown\" /></gwPointers>");
    assert!(edit_xml(file(1), &unknown).err().unwrap().to_string().contains("does not know the type"));
    // A value can still be changed in place.
    assert!(edit_xml(file(2), &before.replace("value=\"1\"", "value=\"5\"")).is_ok());
}

#[test]
fn all_of_a_grown_file_stays_in_memory() {
    let mut res = file(1);
    put(&mut res.system, KEPT_PAGES, &[1, 0]);
    let longer = xml(&res).replace("twenty", "one and twenty");
    assert_eq!(edited(res, &longer).system[KEPT_PAGES..KEPT_PAGES + 2], [0, 0]);
}

#[test]
fn a_file_with_object_ids_keeps_its_number_of_entries() {
    let with_ids = || {
        let mut res = file(1);
        let ids = Resource::ROOT + res.system.len() as u64;
        put(&mut res.system, OBJECT_IDS as usize, &ids.to_le_bytes());
        res.system.extend([&[1, 0, 0, 0][..], &[0xA5; 16], &[0; 12]].concat());
        res
    };
    let before = xml(&with_ids());
    let fewer = before.replacen("<gwValues>7 8", "<gwValues>7", 1);
    assert!(edit_xml(with_ids(), &fewer).err().unwrap().to_string().contains("ids for its objects"));
    edited(with_ids(), &before.replace("twenty", "one and twenty"));
}

#[test]
fn entries_are_matched_by_their_content() {
    let entry = |n: &u32| format!("<Item><n>{n}</n></Item>");
    let doc = |list: &[u32]| format!("<L>{}</L>", list.iter().map(entry).collect::<String>());
    let check = |old: &[u32], new: &[u32], expected: &[Origin]| {
        let (a, b) = (doc(old), doc(new));
        let (a, b) = (Document::parse(&a).unwrap(), Document::parse(&b).unwrap());
        let nodes = |d| elements(Document::root_element(d)).collect::<Vec<_>>();
        assert_eq!(align(&nodes(&a), &nodes(&b)), expected, "{old:?} {new:?}");
    };
    use Origin::{New, Old};
    check(&[1, 2, 3], &[1, 3], &[Old(0), Old(2)]);
    check(&[1, 2, 3], &[1, 9, 2, 3], &[Old(0), New(0), Old(1), Old(2)]);
    check(&[1, 2, 3, 4], &[2, 8, 9, 4, 5], &[Old(1), Old(2), New(0), Old(3), New(0)]);
    check(&[], &[1], &[New(0)]);
    check(&[1], &[], &[]);
    check(&[1, 1, 1], &[1, 1], &[Old(0), Old(1)]);
}

#[test]
fn a_page_table_outside_the_file_is_an_error() {
    let before = xml(&file(1));
    let longer = before.replacen("abc", "a text of more than 15", 1);
    for pointer in [0, Resource::ROOT + 0x10_0000, u64::MAX] {
        let mut res = file(1);
        put(&mut res.system, 8, &pointer.to_le_bytes());
        assert!(edit_xml(res, &longer).is_err(), "{pointer:x}");
    }
}
