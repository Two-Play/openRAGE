use super::super::tests::{pointer, put as write, resource};
use super::*;

const MODEL: usize = 0x1B0;
const BOX: usize = 0x700;
const FORMAT: usize = 0x380;
/// The only cluster of the index buffer, in the graphics part.
const CLUSTER: usize = 0x100 + 12;

/// The square of the reader's tests, with a box, and culling bits in its cluster.
fn square() -> (Vec<u8>, Vec<u8>) {
    let (mut s, mut g) = resource();
    pointer(&mut s, MODEL + 24, SYSTEM, BOX);
    for (i, v) in [0.0f32, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0].iter().enumerate() {
        write(&mut s, BOX + i * 4, &v.to_le_bytes());
    }
    g[CLUSTER + 11] = 0x7F;
    write(&mut g, CLUSTER + 12, &0xABCD_E123u32.to_le_bytes());
    (s, g)
}

/// The same square with positions in fixed-point numbers.
fn fixed_square() -> (Vec<u8>, Vec<u8>) {
    let (mut s, mut g) = square();
    s[FORMAT + 0xD0] = 8;
    s[FORMAT + 0x104] = 16;
    write(&mut g, 108, &2u32.to_le_bytes());
    for (k, most) in [(1u32 << 24) as f32, (1u32 << 24) as f32, 65535.0].iter().enumerate() {
        write(&mut g, 112 + k * 4, &(1.0 / most).to_le_bytes());
    }
    let last = (1u64 << 24) - 1;
    for (i, parts) in [[0, 0, 0], [last, 0, 0], [last, last, 0], [0, last, 0]].into_iter().enumerate() {
        write(&mut g, 0x80 + i * 8, &packed(parts).to_le_bytes());
    }
    (s, g)
}

fn float(d: &[u8], at: usize) -> f32 {
    f32::from_bits(d.u32_at(at).unwrap())
}

#[test]
fn unchanged_vertices_leave_every_byte() {
    for (s, g) in [square(), fixed_square()] {
        let (mut s2, mut g2) = (s.clone(), g.clone());
        let read = geometries(&s, &g).unwrap();
        assert_eq!((read[0].positions.len(), read[0].uvs.len(), read[0].indices.len()), (4, 4, 6));
        assert_eq!(put(&mut s2, &mut g2, &read).unwrap(), 0);
        assert!(s2 == s && g2 == g);
    }
}

#[test]
fn a_moved_vertex_is_stored_and_what_encloses_it_grows() {
    let (mut s, mut g) = square();
    let mut new = geometries(&s, &g).unwrap();
    new[0].positions[2] = [1.0, 1.0, 3.0];
    new[0].uvs[1] = [0.5, 0.25];
    assert_eq!(put(&mut s, &mut g, &new).unwrap(), 2);
    assert_eq!(geometries(&s, &g).unwrap(), new);
    // The drawable's sphere and box, the geometry's box and the cluster's sphere.
    assert_eq!((float(&s, 44), float(&s, 48), float(&s, 72)), (5.0, -3.0, 3.0));
    assert_eq!((float(&s, BOX), float(&s, BOX + 16)), (-3.0, 4.0));
    assert!(f16_to_f32(g.u16_at(CLUSTER + 2).unwrap()) >= 3.0);
    // No culling by direction any more; the third part of the centre stays.
    assert_eq!((g[CLUSTER + 11], g.u32_at(CLUSTER + 12)), (0, Some(0x123)));
}

#[test]
fn fixed_point_positions_get_another_scale_when_they_must() {
    let (mut s, mut g) = fixed_square();
    let old = geometries(&s, &g).unwrap();
    let mut new = old.clone();
    new[0].positions[1][0] = 0.5;
    put(&mut s, &mut g, &new).unwrap();
    assert_eq!(float(&g, 112), 1.0 / (1u32 << 24) as f32);
    new[0].positions[2] = [-4.0, 1.0, 9.0];
    put(&mut s, &mut g, &new).unwrap();
    let now = geometries(&s, &g).unwrap();
    for (a, b) in now[0].positions.as_flattened().iter().zip(new[0].positions.as_flattened()) {
        assert!((a - b).abs() < 1e-3, "{a} {b}");
    }
}

#[test]
fn a_very_wide_geometry_is_as_exact_as_its_numbers_can_be() {
    let (mut s, mut g) = fixed_square();
    let mut new = geometries(&s, &g).unwrap();
    // Steps of 0.3 in the 16 bits of the height.
    new[0].positions[1][2] = 20_000.0;
    new[0].positions[2][2] = 0.1;
    put(&mut s, &mut g, &new).unwrap();
    let now = geometries(&s, &g).unwrap();
    assert!((now[0].positions[2][2] - 0.1).abs() <= 0.31, "{:?}", now[0].positions);
}

#[test]
fn packing_is_the_reverse_of_reading() {
    for q in [0, u64::MAX, 0x0123_4567_89AB_CDEF] {
        assert_eq!(packed(fixed(q)), q);
    }
}

#[test]
fn other_shapes_are_refused() {
    let (mut s, mut g) = square();
    let old = geometries(&s, &g).unwrap();
    let mut refused = |change: fn(&mut Geometry)| {
        let mut new = old.clone();
        change(&mut new[0]);
        put(&mut s, &mut g, &new).unwrap_err()
    };
    refused(|g| g.positions.truncate(3));
    refused(|g| g.indices.swap(0, 1));
    refused(|g| g.number = 4);
    refused(|g| g.positions[0][0] = f32::NAN);
    refused(|g| g.positions[0][0] = 1e6);
}
