use rage_resource::builder::{Builder, Segment};

use super::*;

/// The page flags of a written file.
fn flags(file: &[u8]) -> (u32, u32) {
    (file.u32_at(8).unwrap(), file.u32_at(12).unwrap())
}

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
    let mut b = Builder::new();
    let mut root = vec![0; ROOT_SIZE];
    for (at, v) in [(0x10, 3u32), (0x90, 6), (0x94, 2), (0x98, 9), (0x9C, 8), (0x138, 4), (0x13C, 2), (0x140, 9)] {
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
    let edges: Vec<u8> = (0..12u32).flat_map(|i| ((i % 2) | (i << 5) | (5 << 19)).to_le_bytes()).collect();
    add_list(&mut b, root, 0x88, &edges, EDGE, 6);
    let mut polygons = vec![0; 2 * POLYGON];
    for i in 0..2 {
        let p = &mut polygons[i * POLYGON..];
        put(p, 0, &words(&[4, 3 << 5, i as u16 * 3, 9]));
        put(p, 0x18, &words(&[0, 200, 0, 200, 0, 40]));
        put(p, 0x24, &[1, 0, 0, 0, 2, 0, 0, 0, 0x30, 0, 0, 0]);
    }
    add_list(&mut b, root, 0x118, &polygons, POLYGON, 1);

    let mut sector = vec![0; 96];
    put(&mut sector, 16, &size);
    put(&mut sector, 0x20, &words(&[0, 400, 0, 400, 0, 40]));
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
    let portal = [vec![1, 2, 3, 0], words(&[1, 2, 3, 4, 5, 6, 0, 0, 1, 1]), 0x8009u32.to_le_bytes().to_vec()].concat();
    let portal = b.add(Segment::System, portal);
    b.pointer(root, 0x128, portal, 0);
    let link = b.add(Segment::System, words(&[0]));
    b.pointer(root, 0x130, link, 0);
    b.build(2).unwrap()
}

fn open() -> (Resource, (u32, u32), String) {
    let file = file();
    let res = Resource::from_rsc7(&file).unwrap();
    let (xml, polygons) = to_xml(&res).unwrap();
    assert_eq!(polygons, 2);
    (res, flags(&file), xml)
}

/// The system segment after `xml` was written.
fn written(res: &Resource, flags: (u32, u32), xml: &str) -> Vec<u8> {
    let file = from_xml(res, flags, xml).unwrap().expect("a change");
    Resource::from_rsc7(&file).unwrap().system
}

#[test]
fn the_xml_shows_the_mesh() {
    let (_, _, xml) = open();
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
    let (res, flags, xml) = open();
    assert_eq!(from_xml(&res, flags, &xml).unwrap(), None);
    assert_eq!(check(&res).unwrap(), 2);
}

#[test]
fn a_changed_value_is_the_only_difference() {
    let (res, flags, xml) = open();
    let new = written(&res, flags, &xml.replace("angle=\"7\" type=\"1\"", "angle=\"9\" type=\"1\""));
    let differ: Vec<usize> = (0..new.len()).filter(|&i| new[i] != res.system[i]).collect();
    assert_eq!(differ.len(), 1);
    assert_eq!((res.system[differ[0]], new[differ[0]]), (7, 9));
}

#[test]
fn a_moved_vertex_gives_its_polygons_a_new_box() {
    let (res, flags, xml) = open();
    let moved = xml.replacen("<Vertex x=\"50.0008\" y=\"0.0000\"", "<Vertex x=\"75\" y=\"0.0000\"", 1);
    let new = Resource { version: 2, system: written(&res, flags, &moved), graphics: Vec::new() };
    let mesh = Mesh::read(&new).unwrap();
    let boxes: Vec<u16> = mesh.polygons.ranges().map(|r| new.system.u16_at(r.start + 0x1A).unwrap()).collect();
    // 75 metres are 300 quarters, and the steps of the box are a little above; the other polygon keeps its own.
    assert!(matches!(boxes[..], [300 | 301, 200]), "{boxes:?}");
}

#[test]
fn what_does_not_fit_is_refused() {
    let (res, flags, xml) = open();
    let error = |from: &str, to: &str| {
        assert!(xml.contains(from), "{from}");
        from_xml(&res, flags, &xml.replacen(from, to, 1)).unwrap_err().to_string()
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
