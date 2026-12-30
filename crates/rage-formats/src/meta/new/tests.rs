use std::collections::HashSet;

use super::*;
use crate::meta::{from_xml, parse, to_xml};
use rage_resource::Resource;

const ALL: [(Kind, Layout); 6] = [
    (Kind::Map, Layout::Gta5),
    (Kind::Types, Layout::Gta5),
    (Kind::Map, Layout::Gta5Enhanced),
    (Kind::Types, Layout::Gta5Enhanced),
    (Kind::Map, Layout::Rdr2),
    (Kind::Types, Layout::Rdr2),
];

/// A new file, read from what would be stored.
fn new_file(kind: Kind, layout: Layout) -> Resource {
    match layout {
        Layout::Rdr2 => rdr2(kind, "made_up").unwrap(),
        _ => read(&gta5(kind, layout == Layout::Gta5Enhanced, "made_up").unwrap()),
    }
}

fn read(file: &[u8]) -> Resource {
    Resource::from_rsc7(file).unwrap()
}

/// `file` saved with `xml`.
fn saved(file: &Resource, xml: &str) -> Resource {
    if file.version == VERSION_RDR2 {
        write_rdr2::from_xml(file, xml).unwrap()
    } else {
        read(&from_xml(file, xml).unwrap())
    }
}

fn xml_of(file: &Resource) -> String {
    let (xml, problems) = to_xml(file).unwrap();
    assert!(problems.is_empty(), "{problems:?}");
    xml
}

const EXTENSION: &str = "<extensions><Item type=\"CExtensionDefLadder\"><name>hash_00000007</name>\
     <top x=\"1\" y=\"2\" z=\"3\"/></Item></extensions>";

#[test]
fn a_new_file_holds_its_name_and_reads_without_faults() {
    for (kind, layout) in ALL {
        let file = new_file(kind, layout);
        let xml = xml_of(&file);
        assert!(xml.contains(&format!("<{}>", kind.root())), "{xml}");
        assert!(parse(&file).is_ok());
        assert_eq!(names::parse_value("made_up"), joaat("made_up"));
        let name = format!("<name>{}</name>", names::value(joaat("made_up")));
        assert!(xml.contains(&name), "{layout:?} {xml}");
        // Saved unchanged, it stays as it is.
        assert_eq!(saved(&file, &xml).system, file.system, "{kind:?} {layout:?}");
    }
}

#[test]
fn objects_with_extensions_can_be_put_into_a_new_file() {
    for (kind, layout) in ALL {
        let file = new_file(kind, layout);
        let (list, item, id) = match kind {
            Kind::Map if layout == Layout::Rdr2 => ("entities", "CEntityDef", "<id value=\"77\"/>"),
            Kind::Map => ("entities", "CEntityDef", "<guid value=\"77\"/>"),
            Kind::Types => ("archetypes", "CTimeArchetypeDef", "<timeFlags value=\"77\"/>"),
        };
        let xml = xml_of(&file);
        let empty = format!("<{list} />");
        assert!(xml.contains(&empty), "{xml}");
        let full = format!("<{list}><Item type=\"{item}\"><lodDist value=\"25\"/>{EXTENSION}{id}</Item></{list}>");
        let filled = saved(&file, &xml.replace(&empty, &full));
        let back = xml_of(&filled);
        for part in ["type=\"CExtensionDefLadder\"", "<lodDist value=\"25\" />", "value=\"77\"", "<top x=\"1\""] {
            assert!(back.contains(part), "{layout:?} {part}: {back}");
        }
        assert_eq!(xml_of(&saved(&filled, &back)), back);
    }
}

#[test]
fn the_first_object_of_a_map_of_rdr2_brings_the_list_of_ids() {
    let file = new_file(Kind::Map, Layout::Rdr2);
    assert!(write_rdr2::object_ids(&file).unwrap().is_empty());
    let xml = xml_of(&file)
        .replace("<entities />", "<entities><Item type=\"CEntityDef\"><id value=\"77\"/></Item></entities>");
    let ids = write_rdr2::object_ids(&saved(&file, &xml)).unwrap();
    assert_eq!(ids.len(), 1);
    assert_eq!(ids[0][..8], 77_u64.to_le_bytes());
}

#[test]
fn the_first_grass_of_a_map_goes_into_graphics_memory() {
    let none = "<GrassInstanceList itemType=\"rage__fwGrassInstanceListDef\" />";
    let grass = "<GrassInstanceList><Item><InstanceList><Item/><Item/></InstanceList></Item></GrassInstanceList>";
    for layout in [Layout::Gta5, Layout::Gta5Enhanced] {
        let file = new_file(Kind::Map, layout);
        assert!(file.graphics.is_empty());
        let xml = xml_of(&file).replace(none, grass);
        let filled = saved(&file, &xml);
        assert!(!filled.graphics.is_empty());
        assert_eq!(xml_of(&filled).matches("<NormalX").count(), 2);
    }
}

#[test]
fn grass_and_occluders_of_rdr2_have_a_block_each() {
    let batch = "<Item><InstanceList><Item/></InstanceList></Item>";
    let file = new_file(Kind::Map, Layout::Rdr2);
    let xml = xml_of(&file).replace(
        "<GrassInstanceList itemType=\"rage__fwGrassInstanceListDef\" />",
        &format!("<GrassInstanceList>{batch}{batch}</GrassInstanceList>"),
    );
    let blocks = |file: &Resource| parse(file).unwrap().blocks.iter().map(|b| b.name).collect::<Vec<_>>();
    let plants = names::parse("rage__fwGrassInstanceListDef__InstanceData");
    assert_eq!(blocks(&saved(&file, &xml)).iter().filter(|b| **b == plants).count(), 2);
}

#[test]
fn the_tables_name_every_structure_and_enum_they_refer_to() {
    for layout in [Layout::Gta5, Layout::Gta5Enhanced, Layout::Rdr2] {
        let meta = parse(&template(Kind::Map, layout).unwrap()).unwrap();
        let used =
            meta.structs.values().flat_map(|info| &info.entries).filter(|e| e.kind == ty::STRUCTURE && e.key != 0);
        let missing: HashSet<String> =
            used.filter(|e| !meta.structs.contains_key(&e.key)).map(|e| names::field(e.key)).collect();
        // Lists that are empty in every file of the game: none describes what would be in them.
        let expected: &[&str] = match layout {
            Layout::Rdr2 => {
                &["CMloTimeCycleModifier", "hash_4EB04539", "rage__fwContainerLodDef", "hash_3BC4AC19", "CCarGen"]
            }
            _ => &["rage__fwPropInstanceListDef", "rage__fwContainerLodDef"],
        };
        assert_eq!(missing, expected.iter().map(|n| (*n).to_owned()).collect(), "{layout:?}");
        for (name, info) in &meta.structs {
            assert!(
                info.entries.iter().all(|e| e.name == ARRAYINFO || e.offset < info.size),
                "{}",
                names::field(*name)
            );
        }
    }
}

#[test]
fn enhanced_differs_from_legacy_where_its_table_says_so() {
    let fields = |layout| {
        let meta = parse(&template(Kind::Types, layout).unwrap()).unwrap();
        (meta.structs.len(), meta.structs[&names::parse("CBaseArchetypeDef")].entries.len())
    };
    assert_eq!(fields(Layout::Gta5), (43, 17));
    assert_eq!(fields(Layout::Gta5Enhanced), (43, 19));
}

#[test]
fn only_maps_and_object_types_can_be_made() {
    assert_eq!(Kind::of_extension("ymap"), Some(Kind::Map));
    assert_eq!(Kind::of_extension("ytyp"), Some(Kind::Types));
    assert_eq!(Kind::of_extension("ymt"), None);
}

#[test]
fn a_damaged_table_is_refused_with_its_line() {
    assert!(structure(["a", "xyz", "0", "8"], &[]).is_none());
    assert!(structure(["a", "0", "0", "8"], &[vec!["b", "0"]]).is_none());
    assert!(enumeration(["a", "0"], &[vec!["b"]], Layout::Rdr2).is_none());
}
