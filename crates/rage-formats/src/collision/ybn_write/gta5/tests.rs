use super::super::tests::support::*;
use super::super::{bvh_bounds, check_bvh, replace_collision};
use super::*;

/// A bound with every kind of polygon, colours, corner flags, two materials of one type and two vertices in one
/// place.
fn full() -> CollisionBound {
    let positions = [[0, 0, 0], [4, 0, 0], [4, 4, 0], [0, 4, 0], [4, 0, 0], [1, 1, 2], [3, 1, 3], [1, 3, 3], [3, 3, 2]];
    let primitive = |kind, vertices, radius, material| Primitive { kind, vertices, radius, material };
    let material = |room, colour| CollisionMaterial { kind: 56, room, colour, ..Default::default() };
    CollisionBound {
        type_flags: 0x8000_003E,
        include_flags: 0x07F3_BEC0,
        mesh: CollisionMesh {
            positions: positions.iter().map(|p| p.map(|x| x as f32)).collect(),
            indices: vec![0, 1, 2, 0, 2, 3, 4, 5, 6],
            materials: vec![Some(0), Some(1), Some(1)],
        },
        corner_flags: vec![[true, false, false], [false, true, true], [false; 3]],
        primitives: vec![
            primitive(PrimitiveKind::Box, [5, 6, 7, 8], 0.0, 1),
            primitive(PrimitiveKind::Sphere, [5, 0, 0, 0], 0.5, 0),
            primitive(PrimitiveKind::Capsule, [5, 8, 0, 0], 0.25, 0),
            primitive(PrimitiveKind::Cylinder, [6, 7, 0, 0], 0.75, 1),
        ],
        materials: vec![
            CollisionMaterial { ped_density: 7, flags: 0x8241, procedural: 9, unknown: 300, ..material(31, 2) },
            material(3, 0),
        ],
        vertex_colours: (0..9).map(|i| [i, 20, 30, 255]).collect(),
        material_colours: vec![[1, 2, 3, 4], [5, 6, 7, 8]],
        margin: 0.005,
        inertia: [1.0; 3],
        volume: 1.0,
    }
}

/// `b` with its polygons in an order that does not depend on the hierarchy, and places rounded.
fn sorted(b: &CollisionBound) -> impl PartialEq + std::fmt::Debug {
    let round = |v: &[f32; 3]| v.map(|x| (x * 100.0).round() as i32);
    let mut triangles: Vec<_> = (0..b.mesh.indices.len() / 3)
        .map(|i| (b.mesh.indices[i * 3..i * 3 + 3].to_vec(), b.corner_flags[i], b.mesh.materials[i]))
        .collect();
    triangles.sort();
    let mut primitives: Vec<_> =
        b.primitives.iter().map(|p| (p.kind, p.points().to_vec(), p.radius.to_bits(), p.material)).collect();
    primitives.sort();
    let places: Vec<_> = b.mesh.positions.iter().map(round).collect();
    let rest = (b.materials.clone(), b.vertex_colours.clone(), b.material_colours.clone(), b.margin.to_bits());
    (triangles, primitives, places, rest, (b.type_flags, b.include_flags, b.volume.to_bits(), round(&b.inertia)))
}

/// `n` bounds, each 10 further along.
fn several(n: usize) -> Vec<CollisionBound> {
    let moved = |i: usize| {
        let mut b = full();
        b.mesh.positions.iter_mut().for_each(|p| p[0] += i as f32 * 10.0);
        b.type_flags = i as u32;
        b
    };
    (0..n).map(moved).collect()
}

fn written(bounds: &[CollisionBound]) -> Resource {
    let res = read(&replace_collision_bounds(&composite_with_bvh(1), bounds, None).unwrap());
    let all = bvh_bounds(&res, SYS);
    assert_eq!(all.len(), bounds.len());
    all.iter().for_each(|&b| check_bvh(&res, b).unwrap());
    res
}

#[test]
fn a_written_bound_comes_back_with_everything_it_had() {
    let back = read_bounds(&written(&[full()])).unwrap();
    let want = full();
    assert_eq!(sorted(&back[0]), sorted(&want));
}

#[test]
fn the_xml_holds_everything_of_a_bound() {
    let xml = bounds_xml(&written(&[full()])).unwrap();
    for line in [
        "<CompositeFlags1>MAP_WEAPON, MAP_DYNAMIC, MAP_ANIMAL, MAP_COVER, MAP_VEHICLE, MAP_DEEP_SURFACE</CompositeFlags1>",
        "<Flags>FLAG_STAIRS, FLAG_NO_CAM_COLLISION, FLAG_NO_NAVMESH, FLAG_NO_CAM_COLLISION_ALLOW_CLIPPING</Flags>",
        "<Triangle m=\"0\" v1=\"0\" v2=\"1\" v3=\"2\" f1=\"1\" f2=\"0\" f3=\"0\" />",
        "<Sphere m=\"0\" v=\"5\" radius=\"0.5\" />",
        "<Box m=\"1\" v1=\"5\" v2=\"6\" v3=\"7\" v4=\"8\" />",
        "5, 6, 7, 8",
    ] {
        assert!(xml.contains(line), "{line} is not in\n{xml}");
    }
    let back = bounds_from_xml(&xml).unwrap();
    let want = full();
    assert_eq!(sorted(&back[0]), sorted(&want));
}

#[test]
fn the_bytes_are_as_in_the_games_files() {
    let res = written(&[full()]);
    let at = first_child(&res);
    // One colour per vertex; two materials in a list with room for four.
    assert_eq!((res.u16(at + 0x82).unwrap(), res.u8(at + 0x120).unwrap(), res.u8(at + 0x121).unwrap()), (1, 2, 2));
    assert!(res.bytes(res.u64(at + 0xF0).unwrap() + 16, 16).unwrap().iter().all(|&b| b == 0));
    let list = res.u64(at + 0x88).unwrap();
    let polygons: Vec<&[u8]> = (0..7).map(|i| res.bytes(list + i * 16, 16).unwrap()).collect();
    let of = |kind: u8| *polygons.iter().find(|p| p[0] & 7 == kind).unwrap();
    assert_eq!(of(1), [1, 0, 5, 0, 0, 0, 0, 0x3F, 0, 0, 255, 255, 255, 255, 255, 255]);
    assert_eq!(of(3), [3, 0, 0, 0, 5, 0, 6, 0, 7, 0, 8, 0, 255, 255, 255, 255]);
    assert_eq!(of(4)[2..10], [6, 0, 0, 0, 0x40, 0x3F, 7, 0]);
    // The box reaches the margin beyond the polygons (the cylinder's end is at 3 + 0.75).
    assert!((float(&res, at + 0x28).unwrap() - 3.755).abs() < 1e-4);
    assert!((float(&res, at + 0x38).unwrap() + 0.005).abs() < 1e-4);
    // The child's box in the composite: min, 1, max, margin.
    let child = res.u64(SYS + 0x88).unwrap();
    assert_eq!(vec3(&res, child).unwrap(), vec3(&res, at + 0x30).unwrap());
    assert_eq!((res.u32(child + 0x0C).unwrap(), float(&res, child + 0x1C).unwrap()), (1, 0.005));
}

#[test]
fn only_a_composite_of_more_than_five_bounds_has_a_hierarchy() {
    let five = written(&several(5));
    assert_eq!(five.u64(SYS + 0xA8).unwrap(), 0);
    let six = written(&several(6));
    let bvh = six.u64(SYS + 0xA8).unwrap();
    let (nodes, count) = (six.u64(bvh).unwrap(), six.u32(bvh + 8).unwrap());
    assert_eq!((count, float(&six, SYS + 0x6C).unwrap()), (11, 6.0));
    // Every leaf names one child, and its box is around that child's.
    let (centre, quantum) = (vec3(&six, bvh + 0x40).unwrap(), vec3(&six, bvh + 0x60).unwrap());
    let mut named = Vec::new();
    for node in (0..u64::from(count)).map(|i| nodes + i * 16).filter(|n| six.u16(n + 14).unwrap() == 1) {
        let child = u64::from(six.u16(node + 12).unwrap());
        let at = six.u64(six.u64(SYS + 0x70).unwrap() + child * 8).unwrap();
        let low = f32::from(six.u16(node).unwrap().cast_signed()) * quantum[0] + centre[0];
        assert!((low - float(&six, at + 0x30).unwrap()).abs() < 0.01, "child {child}");
        named.push(child);
    }
    named.sort_unstable();
    assert_eq!(named, [0, 1, 2, 3, 4, 5]);
    // The children stay in the order they were given.
    let flags: Vec<u32> = read_bounds(&six).unwrap().iter().map(|b| b.type_flags).collect();
    assert_eq!(flags, [0, 1, 2, 3, 4, 5]);
}

#[test]
fn what_cannot_be_written_is_refused() {
    let refused = |change: fn(&mut CollisionBound)| {
        let mut b = full();
        change(&mut b);
        err_text(replace_collision_bounds(&composite_with_bvh(1), &[b], None))
    };
    assert!(refused(|b| b.materials[0].colour = 3).contains("colour 3 but 2"));
    assert!(refused(|b| b.primitives[0].vertices[3] = 9).contains("vertices it does not have"));
    assert!(refused(|b| b.primitives[0].material = 2).contains("materials"));
    assert!(refused(|b| b.vertex_colours.truncate(8)).contains("8 vertex colours"));
    assert!(refused(|b| b.mesh.positions[0][0] = f32::NAN).contains("not numbers"));
    assert!(err_text(replace_collision_bounds(&composite_with_bvh(1), &[], None)).contains("not 0"));
    assert!(err_text(read_bounds(&composite_with_box())).contains("bound 0: it is of type 3"));
}

#[test]
fn xml_that_would_lose_something_is_refused() {
    let xml = bounds_xml(&written(&[full()])).unwrap();
    let refused = |from: &str, to: &str| {
        assert!(xml.contains(from), "{from}");
        err_text(bounds_from_xml(&xml.replacen(from, to, 1)))
    };
    assert!(refused("type=\"GeometryBVH\"", "type=\"Box\"").contains("it is a Box"));
    assert!(refused("1 0 0 0", "0 1 0 0").contains("CompositeTransform"));
    assert!(refused("MAP_WEAPON", "MAP_WEAPONS").contains("unknown flag MAP_WEAPONS"));
    assert!(refused("<Sphere m", "<Disc m").contains("Disc is not"));
    assert!(refused("radius=\"0.5\"", "radius=\"-1\"").contains("radius"));
    assert!(refused("RoomID value=\"31\"", "RoomID value=\"32\"").contains("room 32"));
    assert!(refused("BoundsFile", "Bounds").contains("does not parse"));
}

#[test]
fn a_new_mesh_takes_no_colours_from_the_template() {
    let template = written(&[full()]);
    let res = read(&replace_collision(&template, false, &triangle(), None).unwrap());
    let at = first_child(&res);
    assert_eq!((res.u16(at + 0x82).unwrap(), res.u64(at + 0xB8).unwrap(), res.u8(at + 0x121).unwrap()), (0, 0, 0));
    assert_eq!(res.u8(res.u64(at + 0xF0).unwrap() + 5).unwrap(), 0);
    // Its boxes have the margin of the template.
    assert!((float(&res, at + 0x38).unwrap() + 0.005).abs() < 1e-5);
}
