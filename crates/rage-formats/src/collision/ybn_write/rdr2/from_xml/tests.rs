use rage_resource::Resource;
use roxmltree::Document;

use super::*;
use crate::collision::ybn_write::{bounds_xml_rdr2, check_bvh_rdr2};

const XML: &str = r#"<Bounds type="Composite">
<Mass value="14" />
<Bounds>
<Item type="GeometryBVH">
<BoxMin x="-1" y="-1" z="0" />
<BoxMax x="1" y="1" z="0" />
<Margin value="0.005" />
<TypeFlags>CF_MAP_TYPE_MOVER</TypeFlags>
<Vertices>
-1, -1, 0
1, -1, 0
1, 1, 0
</Vertices>
<Polygons>
Tri 0 0 1 2
</Polygons>
</Item>
<Item type="Capsule">
<BoxMin x="4" y="4" z="4" />
<BoxMax x="6" y="8" z="6" />
<Margin value="1" />
<HalfHeight value="1" />
<IncludeFlags>CF_PED_TYPE</IncludeFlags>
<Material><Item><Name>DEFAULT</Name><RoomID value="3" /></Item></Material>
</Item>
</Bounds>
</Bounds>"#;

#[test]
fn a_composite_is_written_from_its_xml_alone() {
    let doc = Document::parse(XML).unwrap();
    let mut out = Appender { system: vec![0; 16] };
    let at = append_bounds_xml_rdr2(doc.root_element(), &mut out).unwrap();
    let res = Resource { version: 0, system: out.system, graphics: Vec::new() };
    assert_eq!(res.u8(at + 0x10).unwrap(), COMPOSITE);
    assert_eq!(res.u16(at + 0x9A).unwrap(), 2);
    let list = res.u64(at + 0x70).unwrap();
    for i in 0..2 {
        let bound = res.u64(list + i * 8).unwrap();
        if res.u8(bound + 0x10).unwrap() == BVH_BOUND {
            check_bvh_rdr2(&res, bound).unwrap();
        }
    }
    let back = bounds_xml_rdr2(&res, at, "Bounds").unwrap();
    for part in
        ["type=\"Capsule\"", "<HalfHeight value=\"1\" />", "<RoomID value=\"3\" />", "Tri 0 ", "<Mass value=\"14\" />"]
    {
        assert!(back.contains(part), "{part}: {back}");
    }
    let again = Document::parse(&back).unwrap();
    let mut twice = Appender { system: vec![0; 16] };
    append_bounds_xml_rdr2(again.root_element(), &mut twice).unwrap();
}

#[test]
fn what_cannot_be_written_from_xml_is_refused() {
    let refused = |from: &str, to: &str| {
        let xml = XML.replace(from, to);
        let doc = Document::parse(&xml).unwrap();
        append_bounds_xml_rdr2(doc.root_element(), &mut Appender { system: vec![0; 16] }).err().unwrap().to_string()
    };
    assert!(refused("type=\"Capsule\"", "type=\"Disc\"").contains("Disc"));
    assert!(refused("<HalfHeight value=\"1\" />", "<Transform>1</Transform>").contains("Transform"));
}
