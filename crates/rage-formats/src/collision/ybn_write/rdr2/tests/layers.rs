use super::*;

use crate::collision::ybn_write::{
    Layer, Primitive, PrimitiveKind, bounds_xml_rdr2, check_bvh_rdr2, layers::BoundMaterial, layers_from_xml,
};

fn layer(mesh: CollisionMesh, type_flags: u64, include_flags: u64) -> Layer {
    Layer { type_flags, include_flags, mesh, ..Default::default() }
}

/// A cube moved by `x`.
fn cube_at(x: f32) -> CollisionMesh {
    let mut c = cube();
    c.positions.iter_mut().for_each(|p| p[0] += x);
    c
}

fn children(res: &Resource) -> Vec<u64> {
    let list = res.u64(SYS + 0x70).unwrap();
    (0..res.u16(SYS + 0x9A).unwrap() as u64).map(|i| res.u64(list + i * 8).unwrap()).collect()
}

fn nodes_of_composite(res: &Resource) -> Vec<[u16; 8]> {
    let bvh = res.u64(SYS + 0xA0).unwrap();
    let (nodes, n) = (res.u64(bvh + 0x50).unwrap(), res.u32(bvh + 0x58).unwrap() as u64);
    (0..n).map(|i| std::array::from_fn(|k| res.u16(nodes + i * 16 + k as u64 * 2).unwrap())).collect()
}

fn two_layers() -> Vec<Layer> {
    vec![layer(cube(), 0x3C, 0x7D3_BEC0), layer(cube_at(10.0), 1 << 35, 0x40_0000)]
}

#[test]
fn every_layer_is_a_bound_with_its_flags() {
    let out = replace_collision_layers_rdr2(&template(0, true), &two_layers(), None).unwrap();
    let (_, stats) = ybn::parse_rdr2(&out).unwrap();
    assert_eq!((stats.bounds, stats.triangles), (3, 24));
    assert_eq!(out.u16(SYS + 0x98).unwrap(), 2);
    let mut flags = layer_flags_rdr2(&out);
    flags.sort_unstable();
    assert_eq!(flags, vec![(0x3C, 0x7D3_BEC0), (1 << 35, 0x40_0000)]);
    for b in bvh_bounds_rdr2(&out) {
        check_bvh_rdr2(&out, b).unwrap();
    }
}

#[test]
fn flags_follow_their_bound_in_the_hierarchys_order() {
    // The cube at x = 10·i has type i + 1 and include flags 10·(i + 1), whatever order they are listed in.
    let at = |i: u64| layer(cube_at(10.0 * i as f32), i + 1, 10 * (i + 1));
    let layers = vec![at(3), at(0), at(2), at(1)];
    let out = replace_collision_layers_rdr2(&template(0, true), &layers, None).unwrap();
    for (child, (type_flags, include)) in children(&out).into_iter().zip(layer_flags_rdr2(&out)) {
        let min_x = f32::from_bits(out.u32(child + 0x30).unwrap());
        let i = (min_x / 10.0).round() as u64;
        assert_eq!((type_flags, include), (i + 1, 10 * (i + 1)));
    }
}

#[test]
fn the_composite_has_a_hierarchy_over_its_children() {
    let layers: Vec<Layer> = (0..5).map(|i| layer(cube_at(i as f32 * 3.0), 0x3C, 0)).collect();
    let out = replace_collision_layers_rdr2(&template(0, true), &layers, None).unwrap();
    let nodes = nodes_of_composite(&out);
    assert_eq!(nodes.len(), 9, "two nodes less one per child");
    let mut leaves: Vec<u16> = nodes.iter().filter(|n| n[7] == 1).map(|n| n[6]).collect();
    leaves.sort_unstable();
    assert_eq!(leaves, vec![0, 1, 2, 3, 4]);
    assert_eq!((nodes[0][6], nodes[0][7]), (9, 0), "the root holds the whole tree");
    let bvh = out.u64(SYS + 0xA0).unwrap();
    assert_eq!(out.u32(bvh + 0x5C).unwrap(), 9);
}

#[test]
fn one_layer_needs_no_hierarchy_of_its_own() {
    let out = replace_collision_layers_rdr2(&template(0, true), &[layer(cube(), 0x3E, 0)], None).unwrap();
    assert_eq!(out.u64(SYS + 0xA0).unwrap(), 0);
    assert_eq!(layer_flags_rdr2(&out), vec![(0x3E, 0)]);
}

#[test]
fn the_composite_box_covers_the_layers_and_their_margin() {
    let out = replace_collision_layers_rdr2(&template(0, true), &two_layers(), None).unwrap();
    let v = |o: u64| [0, 4, 8].map(|k| f32::from_bits(out.u32(SYS + o + k).unwrap()));
    assert_eq!(v(0x30), [-MARGIN; 3]);
    assert_eq!(v(0x20), [11.0 + MARGIN, 1.0 + MARGIN, 1.0 + MARGIN]);
}

#[test]
fn a_layer_has_its_own_materials() {
    let rock = BoundMaterial { hash: 0x744B, room: 4, flags: 0x10, ..Default::default() };
    let wood = BoundMaterial { hash: 0x7E5E, room: 5, ped_density: 2, ..Default::default() };
    let mut mesh = quad();
    mesh.materials = vec![Some(1), Some(0)];
    let l = Layer { materials: vec![rock, wood], mesh, ..Default::default() };
    let out = replace_collision_layers_rdr2(&template(0, true), &[l], None).unwrap();
    let at = first_child(&out);
    let table = out.u64(at + 0xF0).unwrap();
    let entry = |i: u64| BoundMaterial::from_bytes(out.bytes(table + i * 8, 8).unwrap().try_into().unwrap());
    // Entries in the order the triangles first use them.
    assert_eq!((entry(0), entry(1)), (wood, rock));
    assert_eq!(out.u8(at + 0x120).unwrap(), 2);
}

#[test]
fn a_layer_without_materials_gets_the_default_one() {
    let out = replace_collision_layers_rdr2(&template(0, true), &[layer(quad(), 0x3C, 0)], None).unwrap();
    let table = out.u64(first_child(&out) + 0xF0).unwrap();
    let m = BoundMaterial::from_bytes(out.bytes(table, 8).unwrap().try_into().unwrap());
    assert_eq!(m, BoundMaterial::default());
}

#[test]
fn a_donor_lends_its_structure_to_layers() {
    let mut bare = template(0, true);
    bare.system[0x210] = 4;
    assert!(replace_collision_layers_rdr2(&bare, &two_layers(), None).is_err());
    let out = replace_collision_layers_rdr2(&bare, &two_layers(), Some(&template(8, true))).unwrap();
    assert_eq!(ybn::parse_rdr2(&out).unwrap().1.triangles, 24);
}

#[test]
fn unusable_layers_are_refused() {
    let t = template(0, true);
    assert!(replace_collision_layers_rdr2(&t, &[], None).is_err());
    let mut wrong_material = layer(quad(), 0, 0);
    wrong_material.mesh.materials = vec![Some(3), None];
    assert!(replace_collision_layers_rdr2(&t, &[wrong_material], None).err().unwrap().to_string().contains("material"));
    assert!(replace_collision_layers_rdr2(&template(0, false), &two_layers(), None).is_err());
    assert!(replace_collision_layers_rdr2(&t, &[layer(CollisionMesh::default(), 0, 0)], None).is_err());
}

#[test]
fn many_layers_fill_whole_pages() {
    let layers: Vec<Layer> =
        (0..12).map(|i| layer(CollisionMesh { materials: Vec::new(), ..grid(20) }, 0x3C, i)).collect();
    let out = replace_collision_layers_rdr2(&template(0, true), &layers, None).unwrap();
    assert!(out.system.len() > PAGE && out.system.len().is_multiple_of(PAGE));
    assert_eq!(out.system[0x468], 1);
    assert_eq!(ybn::parse_rdr2(&out).unwrap().1.triangles, 12 * 800);
}

#[test]
fn written_layers_are_read_back_as_layers() {
    let rock = BoundMaterial { hash: 0x744B, room: 4, flags: 0x10, ..Default::default() };
    let mut with_material = layer(cube(), 0x3C, 0x7D3_BEC0);
    with_material.materials = vec![rock];
    let layers = vec![with_material, layer(cube_at(10.0), 1 << 35, 0x40_0000)];
    let out = replace_collision_layers_rdr2(&template(0, true), &layers, None).unwrap();
    let mut back = read_layers_rdr2(&out).unwrap();
    back.sort_by_key(|l| l.type_flags);
    assert_eq!(
        back.iter().map(|l| (l.type_flags, l.include_flags)).collect::<Vec<_>>(),
        [(0x3C, 0x7D3_BEC0), (1 << 35, 0x40_0000)]
    );
    assert_eq!(back[0].materials, vec![rock]);
    assert_eq!((back[0].mesh.indices.len(), back[1].mesh.indices.len()), (36, 36));
    // The positions are those written, to the precision of the bound's grid.
    let near = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-3);
    assert!(
        near(back[1].mesh.positions[0], [10.0, 0.0, 0.0])
            || back[1].mesh.positions.iter().any(|&p| near(p, [10.0, 0.0, 0.0]))
    );
    // Written again from what was read, the file has the same flags.
    let again = replace_collision_layers_rdr2(&template(0, true), &back, None).unwrap();
    let mut flags = layer_flags_rdr2(&again);
    flags.sort_unstable();
    assert_eq!(flags, vec![(0x3C, 0x7D3_BEC0), (1 << 35, 0x40_0000)]);
}

#[test]
fn a_file_that_is_no_composite_has_no_layers() {
    assert!(read_layers_rdr2(&template(0, false)).is_err());
}

#[test]
fn primitives_are_written_read_back_and_written_again_from_xml() {
    let mesh = quad();
    let primitive = |kind, vertices, radius| Primitive { kind, vertices, radius, material: 0 };
    let mixed = Layer {
        primitives: vec![
            primitive(PrimitiveKind::Sphere, [1, 0, 0, 0], 0.5),
            primitive(PrimitiveKind::Capsule, [0, 2, 0, 0], 0.25),
            primitive(PrimitiveKind::Box, [0, 1, 2, 3], 0.0),
            primitive(PrimitiveKind::Cylinder, [1, 3, 0, 0], 2.0),
        ],
        margin: 0.65,
        ..layer(mesh, 0x3C, 1 << 9)
    };
    let out = replace_collision_layers_rdr2(&template(0, true), &[mixed, two_layers().remove(0)], None).unwrap();
    for b in bvh_bounds_rdr2(&out) {
        check_bvh_rdr2(&out, b).unwrap();
    }
    let xml = bounds_xml_rdr2(&out, Resource::ROOT, "RDR2Bounds").unwrap();
    for word in ["Sph 0 ", "Cap 0 ", "Box 0 ", "Cyl 0 ", "<Margin value=\"0.65\" />", "<Name>DEFAULT</Name>"] {
        assert!(xml.contains(word), "{word}: {xml}");
    }
    let back = layers_from_xml(&xml).unwrap();
    let again = replace_collision_layers_rdr2(&template(0, true), &back, None).unwrap();
    let count = |ls: &[Layer]| {
        let mut n: Vec<_> = ls.iter().map(|l| (l.mesh.indices.len(), l.primitives.len(), l.margin.to_bits())).collect();
        n.sort_unstable();
        n
    };
    assert_eq!(count(&read_layers_rdr2(&again).unwrap()), count(&back));
    assert_eq!(count(&back)[0].1, 4);
}
