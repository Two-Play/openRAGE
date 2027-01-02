use super::super::{BoundMaterial, CollisionMesh, Primitive, PrimitiveKind};
use super::*;

const NAME_A: u64 = 0x0A9B_954C_5A55_6A24;
const NAME_B: u64 = 0xEE90_A79D_B88C_5368;

fn material(hash: u16) -> BoundMaterial {
    BoundMaterial { hash, flags: 0x40, unknown: 7, ..Default::default() }
}

/// A strip of `n` quads along x at the height `z`, the second half of another material, and a capsule.
pub(super) fn strip(n: u32, z: f32) -> (Layer, Groups) {
    let positions = (0..=n).flat_map(|i| [[i as f32, 0.0, z], [i as f32, 1.0, z]]).collect();
    let indices: Vec<u32> = (0..n).flat_map(|i| [0, 2, 3, 0, 3, 1].map(|k| i * 2 + k)).collect();
    let count = indices.len() / 3;
    let materials = (0..count).map(|i| Some(u8::from(i >= count / 2))).collect();
    let capsule = Primitive { kind: PrimitiveKind::Capsule, vertices: [0, 2, 0, 0], radius: 0.25, material: 1 };
    let layer = Layer {
        mesh: CollisionMesh { positions, indices, materials },
        materials: vec![material(0x1084), material(0x1085)],
        primitives: vec![capsule],
        margin: 0.005,
        ..Default::default()
    };
    let of = (0..=count).map(|i| u16::from(i % 5 == 4)).collect();
    (layer, Groups { names: vec![NAME_A, NAME_B], of })
}

fn put(d: &mut [u8], at: usize, bytes: &[u8]) {
    d[at..at + bytes.len()].copy_from_slice(bytes);
}

/// A collision laid out like GTA VI's: a composite with these meshes, or the first of them alone; with a hierarchy
/// over the children if `tree`.
pub(super) fn collision(meshes: &[(Layer, Groups)], composite: bool, tree: bool) -> Resource {
    let mut system = vec![0; 0x300];
    // Where the page counts are, and those.
    put(&mut system, 8, &(SYS + 0x2E0).to_le_bytes());
    system[0x2E8] = 1;
    // A bound to copy the structure from.
    put(&mut system, 0x110, &[BVH_BOUND, 0x41]);
    put(&mut system, 0x100 + 0x130, &(SYS + 0x280).to_le_bytes());
    let blank = Resource { version: 0, system, graphics: Vec::new() };
    let mut out = Appender { system: blank.system.clone() };
    let mut bounds = Vec::new();
    for mesh in meshes {
        bounds.push(write_mesh(&mut out, &blank, SYS + 0x100, mesh).unwrap());
    }
    if !composite {
        replace_root(&mut out, bounds[0]);
        return Resource { version: 0, system: out.system, graphics: Vec::new() };
    }
    let n = bounds.len();
    let children = out.add(&padded(bounds.iter().flat_map(|b| b.to_le_bytes()).collect()));
    let row = |v: [f32; 4]| v.map(f32::to_le_bytes).concat();
    let one =
        [[1.0, 0.0, 0.0, 9.0], [0.0, 1.0, 0.0, 9.0], [0.0, 0.0, 1.0, 9.0], [0.0, 0.0, 0.0, 9.0]].map(row).concat();
    let transforms = out.add(&one.repeat(n));
    let flags = out.add(&[0x3Cu64, 0x07D3_3E40].map(u64::to_le_bytes).concat().repeat(n));
    let hierarchy = if tree {
        let node = |item, count| Node { min: [0.0; 3], max: [0.0; 3], item, count };
        let nodes = vec![node(3, 0), node(0, 1), node(1, 1)];
        let envelope = Built::envelope([0.0; 3], [1.0; 3], nodes);
        let nodes = out.add(&node_bytes(&envelope));
        out.add(&write_hierarchy(vec![0; 0x70], &envelope, nodes))
    } else {
        0
    };
    put(&mut out.system, 0x10, &[COMPOSITE, 1]);
    put(&mut out.system, 0x98, &[n as u8, 0, n as u8, 0]);
    for (at, to) in
        [(0x70, children), (0x78, transforms), (0x80, transforms), (0x88, flags), (0x90, flags), (0xA0, hierarchy)]
    {
        out.put_u64(SYS + at, to);
    }
    Composite::read(&Resource { version: 0, system: out.system.clone(), graphics: Vec::new() })
        .unwrap()
        .fit(&mut out)
        .unwrap();
    Resource { version: 0, system: out.system, graphics: Vec::new() }
}

pub(super) fn two(tree: bool) -> Resource {
    collision(&[strip(6, 0.0), strip(3, 10.0)], true, tree)
}

#[test]
fn a_collision_written_as_xml_reads_back_the_same() {
    for res in [two(false), two(true), collision(&[strip(6, 0.0)], false, false)] {
        let xml = to_xml(&res).unwrap();
        assert!(xml.starts_with("<GTA6Bounds type="), "{xml}");
        assert!(xml.contains("<Item>0x0a9b954c5a556a24</Item>") && xml.contains("<Flags>0x40</Flags>"), "{xml}");
        assert!(from_xml(&xml, &res).unwrap().is_none());
        assert!(check_rewrite(&res).unwrap() > 0);
    }
}

#[test]
fn a_moved_corner_changes_its_mesh_and_the_boxes_only() {
    for tree in [false, true] {
        let res = two(tree);
        let xml = to_xml(&res).unwrap();
        // The far end of the second strip, given from the centre of its box, goes up.
        let (first, second) = xml.split_at(xml.rfind("<Vertices>").unwrap());
        let line = second.lines().find(|l| l.starts_with("1.6") || l.starts_with("1.5") || l.starts_with("1.7"));
        let line = line.expect("the far end");
        let mut words: Vec<f32> = line.split(", ").map(|w| w.parse().unwrap()).collect();
        words[2] += 5.0;
        let moved = second.replacen(line, &format!("{}, {}, {}", words[0], words[1], words[2]), 1);
        let new = from_xml(&format!("{first}{moved}"), &res).unwrap().expect("a change");

        let child = |res: &Resource, i: u64| res.u64(res.u64(SYS + 0x70).unwrap() + i * 8).unwrap();
        assert_eq!(child(&new, 0), child(&res, 0), "the other mesh stays");
        assert_ne!(child(&new, 1), child(&res, 1));
        assert_eq!(
            new.system[0x300..child(&res, 0) as usize - SYS as usize],
            res.system[0x300..child(&res, 0) as usize - SYS as usize]
        );
        let (_, top) = box_of(&new, SYS).unwrap();
        assert!((top[2] - 15.0).abs() < 0.3, "{top:?}");
        assert_eq!(read_groups(&new, child(&new, 1)).unwrap().names, [NAME_A, NAME_B]);
        if tree {
            let nodes = new.u64(new.u64(SYS + 0xA0).unwrap() + 0x50).unwrap();
            assert_eq!(
                new.bytes(nodes, 12).unwrap(),
                [[0x01, 0x80]; 3].into_iter().chain([[0xFF, 0x7F]; 3]).flatten().collect::<Vec<u8>>()
            );
        }
        assert!(from_xml(&to_xml(&new).unwrap(), &new).unwrap().is_none());
    }
}

#[test]
fn polygons_keep_their_groups_when_faces_are_added_and_removed() {
    let res = collision(&[strip(40, 0.0)], true, false);
    let xml = to_xml(&res).unwrap();
    let less = xml.replacen("Tri 0 0 2 3\n", "", 1);
    assert!(
        from_xml(&less, &res).err().unwrap().to_string().contains("PolygonGroups is for 81 polygons, but there are 80")
    );
    let less = less.replacen("<PolygonGroups>\n0 4\n", "<PolygonGroups>\n0 3\n", 1);
    let new = from_xml(&less, &res).unwrap().unwrap();
    let at = new.u64(new.u64(SYS + 0x70).unwrap()).unwrap();
    let groups = read_groups(&new, at).unwrap();
    assert_eq!((groups.of.len(), groups.of.iter().filter(|g| **g == 1).count()), (80, 16));
    // Every fifth face had the second group: a face is found by its corners.
    let polygons = new.bytes(new.u64(at + 0x88).unwrap(), 80 * 16).unwrap().as_chunks::<16>().0;
    let layer = read_layer(&new, at, (0, 0)).unwrap();
    for (p, group) in polygons.iter().zip(&groups.of).filter(|(p, _)| p[3] == 0) {
        let corners = [4, 6, 8].map(|k| layer.mesh.positions[usize::from(u16::from_le_bytes([p[k], p[k + 1]]))]);
        let left = corners.iter().map(|c| c[0].round() as usize).min().unwrap();
        let upper = corners.iter().filter(|c| c[1] > 0.5).count() == 2;
        assert_eq!(*group, u16::from((left * 2 + usize::from(upper)) % 5 == 4));
    }
}

/// `xml` with the first vertex of the mesh somewhere else.
fn with_moved_vertex(xml: &str) -> String {
    let (head, vertices) = xml.split_once("<Vertices>\n").unwrap();
    let (_, rest) = vertices.split_once('\n').unwrap();
    format!("{head}<Vertices>\n0, 0.5, 0.125\n{rest}")
}

#[test]
fn a_mesh_without_groups_stays_without() {
    let (layer, _) = strip(6, 0.0);
    let res = collision(&[(layer, Groups::default())], true, false);
    let xml = to_xml(&res).unwrap();
    assert!(!xml.contains("Groups"));
    assert!(from_xml(&xml, &res).unwrap().is_none());
    let new = from_xml(&with_moved_vertex(&xml), &res).unwrap().unwrap();
    let at = new.u64(new.u64(SYS + 0x70).unwrap()).unwrap();
    assert_eq!(read_groups(&new, at).unwrap(), Groups::default());
    assert_eq!([NAMES, RUNS].map(|o| new.u64(at + o as u64).unwrap()), [0, 0]);
    let grouped = xml.replacen("<Vertices>", "<Groups><Item>0x0a9b954c5a556a24</Item></Groups>\n<Vertices>", 1);
    assert!(from_xml(&grouped, &res).err().unwrap().to_string().contains("one without can have none"));
}

#[test]
fn groups_for_more_polygons_than_there_are_need_a_list_that_fits() {
    let mut res = collision(&[strip(6, 0.0), strip(3, 10.0)], true, false);
    let at = res.u64(res.u64(SYS + 0x70).unwrap()).unwrap();
    let first_run = (res.u64(at + RUNS as u64).unwrap() - SYS) as usize;
    res.system[first_run + 2] += 1;
    let xml = to_xml(&res).unwrap();
    assert!(xml.contains("<PolygonGroups fits=\"false\" />"));
    assert!(from_xml(&xml, &res).unwrap().is_none());
    assert_eq!(check_rewrite(&res).unwrap(), 1);
    let moved = with_moved_vertex(&xml);
    assert!(from_xml(&moved, &res).err().unwrap().to_string().contains("needs a list that fits"));
    let listed = moved.replacen("<PolygonGroups fits=\"false\" />", "<PolygonGroups>\n1 13\n</PolygonGroups>", 1);
    let new = from_xml(&listed, &res).unwrap().unwrap();
    let at = new.u64(new.u64(SYS + 0x70).unwrap()).unwrap();
    assert_eq!(read_groups(&new, at).unwrap().of, [1; 13]);
}

#[test]
fn flags_change_in_place() {
    let res = two(false);
    let xml = to_xml(&res).unwrap().replacen("<TypeFlags>0x3c</TypeFlags>", "<TypeFlags>0x7c</TypeFlags>", 1);
    let new = from_xml(&xml, &res).unwrap().unwrap();
    let changed: Vec<usize> = (0..res.system.len()).filter(|&i| res.system[i] != new.system[i]).collect();
    assert_eq!((changed.len(), new.system.len()), (1, res.system.len()));
}

#[test]
fn what_cannot_be_written_is_refused() {
    let res = two(false);
    let xml = to_xml(&res).unwrap();
    let refused = |text: &str| from_xml(text, &res).err().unwrap().to_string();
    assert!(refused("<RDR2Bounds />").contains("not a <GTA6Bounds>"));
    let one = to_xml(&collision(&[strip(6, 0.0)], true, false)).unwrap();
    assert!(refused(&one).contains("cannot be added or removed: the collision has 2, not 1"));
    let (whole, bounds) = xml.split_once("<Bounds>").unwrap();
    let heavier = |xml: &str| xml.replacen("<Mass value=\"", "<Mass value=\"9", 1);
    assert!(refused(&format!("{}<Bounds>{bounds}", heavier(whole))).contains("the mass, inertia and margin"));
    assert!(refused(&format!("{whole}<Bounds>{}", heavier(bounds))).contains("bound 0: only polygons"));
    assert!(refused(&xml.replacen("type=\"GeometryBVH\"", "type=\"Box\"", 1)).contains("bound 0: only polygons"));
    assert!(refused(&xml.replacen("0x0a9b", "wrong", 1)).contains("a group is no hash"));
    assert!(refused(&xml.replacen("<PolygonGroups>\n", "<PolygonGroups>\n8 4\n", 1)).contains("`8 4` is not a group"));
}

#[test]
fn the_xml_of_red_dead_redemption_2_has_no_groups() {
    let res = two(false);
    let xml = super::super::bounds_xml_rdr2(&res, SYS, "RDR2Bounds").unwrap();
    assert!(!xml.contains("Groups"));
}
