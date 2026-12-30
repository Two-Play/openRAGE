use super::*;

fn blue(row: f32) -> [f32; 4] {
    [0.5, 1.0, row / 255.0, 0.25]
}

fn at(x: f32, row: f32, u: f32) -> ([f32; 3], Look) {
    ([x, 0.0, 0.0], Look { colour: blue(row), normal: [0.0, 0.0, 1.0], uv: [u, 0.0] })
}

/// One triangle along x.
fn mesh() -> ObjMesh {
    let positions = vec![[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]];
    ObjMesh { positions, indices: vec![0, 1, 2], ..Default::default() }
}

fn rows_of(m: &ObjMesh) -> Vec<u8> {
    m.colors.iter().map(palette::slot_in).collect()
}

#[test]
fn a_triangle_starts_with_its_row_and_goes_on_with_the_nearest() {
    let original = [at(0.1, 3.0, 0.0), at(0.4, 7.0, 0.0), at(0.9, 3.0, 0.0), at(2.0, 9.0, 0.0)];
    let mut bare = mesh();
    colour(&mut bare, &[7, 9], original.into_iter());
    assert_eq!(rows_of(&bare), [7, 3, 9]);
    assert_eq!(bare.colors[0], blue(7.0));
    // The alpha of the file stays.
    let mut faded = ObjMesh { colors: vec![[1.0, 1.0, 1.0, 0.0]; 3], ..mesh() };
    colour(&mut faded, &[7, 9], original.into_iter());
    assert_eq!((rows_of(&faded), faded.colors[1][3]), (vec![7, 3, 9], 0.0));
    // An original without colours.
    let mut new = mesh();
    colour(&mut new, &[7], std::iter::empty());
    assert_eq!(rows_of(&new), [7, 7, 7]);
}

#[test]
fn only_the_alpha_comes_from_the_original() {
    let mut m = ObjMesh { colors: vec![[0.5, 0.25, 1.0, 1.0]; 3], no_alpha: true, ..mesh() };
    let faded = |x: f32, a: f32| {
        let (p, look) = at(x, 0.0, 0.0);
        (p, Look { colour: [0.0, 0.0, 0.0, a], ..look })
    };
    take_alpha(&mut m, &Near::new([faded(0.0, 0.0), faded(1.1, 0.5), faded(5.0, 0.75)]).unwrap());
    assert_eq!(m.colors, [[0.5, 0.25, 1.0, 0.0], [0.5, 0.25, 1.0, 0.5], [0.5, 0.25, 1.0, 0.5]]);
}

#[test]
fn vertices_at_one_place_are_told_apart_by_their_texture() {
    let mut m = ObjMesh { uvs: vec![[0.5, 0.0]; 3], ..mesh() };
    colour(&mut m, &[7, 9], [at(0.0, 7.0, 0.0), at(0.0, 9.0, 0.5), at(0.0, 3.0, 0.5)].into_iter());
    assert_eq!(rows_of(&m)[0], 9);
}
