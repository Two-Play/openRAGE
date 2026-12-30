use rage_resource::builder::{Builder, Segment};

use super::*;

fn put(b: &mut [u8], at: usize, v: &[u8]) {
    b[at..at + v.len()].copy_from_slice(v);
}

/// Adds a list in parts of `per_part` items and points `from + at` to it.
fn add_list(b: &mut Builder, root: rage_resource::builder::BlockId, at: usize, items: &[u8], size: usize, per: usize) {
    let mut head = vec![0; 48];
    put(&mut head, 8, &((items.len() / size) as u32).to_le_bytes());
    let parts: Vec<&[u8]> = items.chunks(size * per).collect();
    put(&mut head, 0x20, &(parts.len() as u32).to_le_bytes());
    let head = b.add(Segment::System, head);
    b.pointer(root, at, head, 0);
    let mut table = vec![0; parts.len() * 16];
    for (i, p) in parts.iter().enumerate() {
        put(&mut table, i * 16 + 8, &((p.len() / size) as u32).to_le_bytes());
    }
    let table = b.add(Segment::System, table);
    b.pointer(head, 0x10, table, 0);
    let firsts = (0..parts.len()).flat_map(|i| ((i * per) as u32).to_le_bytes()).collect();
    let firsts = b.add(Segment::System, firsts);
    b.pointer(head, 0x18, firsts, 0);
    for (i, p) in parts.iter().enumerate() {
        let part = b.add(Segment::System, p.to_vec());
        b.pointer(table, i * 16, part, 0);
    }
}

fn words(v: &[u16]) -> Vec<u8> {
    v.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// A square of two triangles over a box from (0, 0, 0) to (100, 100, 10), a point and a portal. The sector covers
/// all of it.
fn file() -> Vec<u8> {
    builder(false).build(2).unwrap()
}

/// The mesh of [`file`] as one of either game.
fn builder(rdr2: bool) -> Builder {
    let (size_of_polygon, bits, version) = if rdr2 { (POLYGON_RDR2, 15, RDR2) } else { (POLYGON, 14, 0x1_0011) };
    let mut b = Builder::new();
    let mut root = vec![0; ROOT_SIZE];
    for (at, v) in
        [(0x10, 3u32), (0x14, version), (0x90, 6), (0x94, 2), (0x98, 9), (0x9C, 8), (0x138, 4), (0x13C, 2), (0x140, 9)]
    {
        put(&mut root, at, &v.to_le_bytes());
    }
    for at in [0x148, 0x14C, 0x150] {
        put(&mut root, at, &1u32.to_le_bytes());
    }
    let size = [100f32, 100.0, 10.0].map(f32::to_le_bytes).concat();
    put(&mut root, 0x60, &size);
    let root = b.add(Segment::System, root);
    b.add_pages_info(root, 8);
    let vertices = words(&[0, 0, 0, 32768, 0, 0, 32768, 32768, 0, 0, 32768, 65535]);
    add_list(&mut b, root, 0x70, &vertices, VERTEX, 3);
    add_list(&mut b, root, 0x80, &words(&[0, 1, 2, 0, 2, 3]), 2, 4);
    let edges: Vec<u8> = (0..12u32).flat_map(|i| ((i % 2) | (i << 5) | (5 << (5 + bits))).to_le_bytes()).collect();
    add_list(&mut b, root, 0x88, &edges, EDGE, 6);
    let mut polygons = vec![0; 2 * size_of_polygon];
    for i in 0..2 {
        let p = &mut polygons[i * size_of_polygon..];
        put(p, 0, &words(&[4, 3 << 5, i as u16 * 3, 9]));
        let high = if rdr2 { [100, 20] } else { [200, 40] };
        put(p, 0x18, &words(&[0, high[0], 0, high[0], 0, high[1]]));
        put(p, 0x24, &[1, 0, 0, 0, 2, 0, 0, 0, 0x30, 0, 0, 0]);
        if rdr2 {
            put(p, 0x30, &[0x51]);
        }
    }
    add_list(&mut b, root, 0x118, &polygons, size_of_polygon, 1);

    let mut sector = vec![0; 96];
    put(&mut sector, 16, &size);
    let high = if rdr2 { [200, 20] } else { [400, 40] };
    put(&mut sector, 0x20, &words(&[0, high[0], 0, high[0], 0, high[1]]));
    let sector = b.add(Segment::System, sector);
    b.pointer(root, 0x120, sector, 0);
    let mut inside = vec![0; 32];
    put(&mut inside, 0x18, &words(&[2, 1]));
    let inside = b.add(Segment::System, inside);
    b.pointer(sector, 0x2C, inside, 0);
    let ids = b.add(Segment::System, words(&[0, 1]));
    b.pointer(inside, 0x08, ids, 0);
    let points = b.add(Segment::System, [words(&[100, 200, 300]), vec![7, 1]].concat());
    b.pointer(inside, 0x10, points, 0);
    let mut portal =
        [vec![1, 2, 3, 0], words(&[1, 2, 3, 4, 5, 6, 0, 0, 1, 1]), 0x8009u32.to_le_bytes().to_vec()].concat();
    if rdr2 {
        portal = [vec![1, 2], words(&[1, 2, 3, 4, 5, 6, 0, 0, 1, 1, 9, 8]), vec![0; 6]].concat();
    }
    let portal = b.add(Segment::System, portal);
    b.pointer(root, 0x128, portal, 0);
    let link = b.add(Segment::System, words(&[0]));
    b.pointer(root, 0x130, link, 0);
    b
}

fn open() -> (Resource, String) {
    let res = Resource::from_rsc7(&file()).unwrap();
    let (xml, polygons) = to_xml(&res).unwrap();
    assert_eq!(polygons, 2);
    (res, xml)
}

/// The system segment after `xml` was written.
fn written(res: &Resource, xml: &str) -> Vec<u8> {
    edited(res, xml).unwrap().expect("a change").system
}

#[test]
fn the_xml_shows_the_mesh() {
    let (_, xml) = open();
    for part in [
        "<NavMesh area=\"9\" flags=\"3\">",
        "<Areas>9 8</Areas>",
        "<Vertex x=\"50.0008\" y=\"50.0008\" z=\"0.00000\" />",
        "<Polygon flags=\"0x4 0x1 0x2 0x30\">",
        "<Corner vertex=\"2\" to=\"0 4 5\" also=\"1 5 5\" />",
        "angle=\"7\" type=\"1\" />",
        "polygons=\"0 0 1 1\" areas=\"0x8009\" />",
        "<PortalLinks>0</PortalLinks>",
    ] {
        assert!(xml.contains(part), "{part} in {xml}");
    }
}

#[test]
fn unchanged_xml_writes_nothing() {
    let (res, xml) = open();
    assert!(edited(&res, &xml).unwrap().is_none());
    assert_eq!(check(&res).unwrap(), 2);
}

#[test]
fn a_changed_value_is_the_only_difference() {
    let (res, xml) = open();
    let new = written(&res, &xml.replace("angle=\"7\" type=\"1\"", "angle=\"9\" type=\"1\""));
    let differ: Vec<usize> = (0..new.len()).filter(|&i| new[i] != res.system[i]).collect();
    assert_eq!(differ.len(), 1);
    assert_eq!((res.system[differ[0]], new[differ[0]]), (7, 9));
}

#[test]
fn a_moved_vertex_gives_its_polygons_a_new_box() {
    let (res, xml) = open();
    let moved = xml.replacen("<Vertex x=\"50.0008\" y=\"0.0000\"", "<Vertex x=\"75\" y=\"0.0000\"", 1);
    let new = Resource { version: 2, system: written(&res, &moved), graphics: Vec::new() };
    let mesh = Mesh::read(&new).unwrap();
    let boxes: Vec<u16> = mesh.polygons.ranges().map(|r| new.system.u16_at(r.start + 0x1A).unwrap()).collect();
    // 75 metres are 300 quarters, and the steps of the box are a little above; the other polygon keeps its own.
    assert!(matches!(boxes[..], [300 | 301, 200]), "{boxes:?}");
}

#[test]
fn what_does_not_fit_is_refused() {
    let (res, xml) = open();
    let error = |from: &str, to: &str| {
        assert!(xml.contains(from), "{from}");
        edited(&res, &xml.replacen(from, to, 1)).err().unwrap().to_string()
    };
    assert!(error("vertex=\"3\"", "vertex=\"4\"").contains("none of the mesh"));
    assert!(error("x=\"50.0008\"", "x=\"101\"").contains("outside the box"));
    assert!(error("to=\"0 4 5\"", "to=\"2 4 5\"").contains("too large"));
    assert!(error("area=\"9\"", "area=\"10\"").contains("another area"));
    assert!(error("flags=\"0x4 ", "flags=\"0x10004 ").contains("16 bits"));
    assert!(error("<Points>", "<Points><Point />").contains("nothing added or removed"));
    assert!(error("vertex=", "node=").contains("not known"));
}

#[test]
fn a_file_with_something_unknown_is_refused() {
    let (mut res, ..) = open();
    let last = res.system.len() - 1;
    res.system[last] = 1;
    assert!(to_xml(&res).unwrap_err().to_string().contains("unknown"));
}

#[test]
fn a_mesh_of_red_dead_redemption_2_has_more_flags_and_polygons() {
    let res = builder(true).build_one_page(2).unwrap();
    let (xml, polygons) = to_xml(&res).unwrap();
    assert_eq!(polygons, 2);
    assert!(xml.contains("<Polygon flags=\"0x4 0x1 0x2 0x30 0x51\">"), "{xml}");
    assert!(xml.contains("to=\"0 4 5\" also=\"1 5 5\""), "{xml}");
    assert!(xml.contains("polygons=\"0 0 1 1\" areas=\"9 8\"") && !xml.contains("angle=\"2\" flags"), "{xml}");
    assert_eq!(check(&res).unwrap(), 2);
    let new = written(&res, &xml.replacen("0x51", "0x52", 1).replacen("to=\"0 4 5\"", "to=\"0 32767 5\"", 1));
    let (text, _) = to_xml(&Resource { version: 2, system: new, graphics: Vec::new() }).unwrap();
    assert!(text.contains("0x52") && text.contains("to=\"0 32767 5\""), "{text}");
    assert!(edited(&res, &xml.replacen(" 0x51", "", 1)).is_err());
    let areas = xml.replacen("areas=\"9 8\"", "areas=\"9 7\"", 1);
    let new = written(&res, &areas);
    assert_eq!(new.iter().zip(&res.system).filter(|(a, b)| a != b).count(), 1);
}
