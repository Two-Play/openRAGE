use super::*;

/// A square panel (number 7) of one metre, facing along Y; its third UV set runs from 0 to 1.
fn panel() -> Mesh {
    let corners = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    Mesh {
        positions: corners.map(|[x, z]| [x, 0.0, z]).to_vec(),
        normals: vec![[0.0, 1.0, 0.0]; 4],
        uvs2: corners.to_vec(),
        panels: vec![7; 4],
        bone_indices: vec![[3, 0, 0, 0]; 4],
        bone_weights: vec![[1.0, 0.0, 0.0, 0.0]; 4],
        indices: vec![0, 1, 2, 0, 2, 3],
        ..Mesh::default()
    }
}

fn layout(scale: [f32; 2], offset: [f32; 2], turn: f32) -> Layout {
    Layout { set: 3, scale, offset, turn, panels: vec![7] }
}

fn sticker(picture: u64, layer: u8, layout: Layout) -> Sticker {
    Sticker { picture, colours: [0xFF00_00FF, 0, 0], layer, layout: Arc::new(layout) }
}

fn area(mesh: &Mesh) -> f32 {
    let of = |t: &[u32; 3]| {
        let [a, b, c] = t.map(|i| mesh.positions[i as usize]);
        ((b[0] - a[0]) * (c[2] - a[2]) - (c[0] - a[0]) * (b[2] - a[2])).abs() / 2.0
    };
    mesh.indices.as_chunks::<3>().0.iter().map(of).sum()
}

#[test]
fn a_sticker_is_cut_off_where_its_picture_ends() {
    // A quarter wide and half as high, its middle at 0.25, 0.5.
    let cut = cut(&panel(), &layout([4.0, 2.0], [0.25, 0.0], 0.0), 0.01).unwrap();
    assert!((area(&cut) - 0.125).abs() < 1e-4, "{}", area(&cut));
    for (p, uv) in cut.positions.iter().zip(&cut.uvs) {
        assert!((0.0..=1.0).contains(&uv[0]) && (0.0..=1.0).contains(&uv[1]), "{uv:?}");
        assert!((p[0] - (0.125 + uv[0] / 4.0)).abs() < 1e-4 && (p[2] - (0.25 + uv[1] / 2.0)).abs() < 1e-4);
        assert_eq!(p[1], 0.01, "above the panel");
    }
    assert_eq!(cut.bone_indices.len(), cut.positions.len());
}

#[test]
fn a_sticker_that_covers_the_panel_keeps_its_corners() {
    let cut = cut(&panel(), &layout([1.0, 1.0], [0.0, 0.0], 0.0), 0.0).unwrap();
    assert_eq!((cut.positions.len(), cut.indices.len()), (4, 6));
}

#[test]
fn stickers_are_turned_and_mirrored() {
    let near = |a: [f32; 2], b: [f32; 2]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5);
    assert!(near(layout([1.0, 1.0], [0.0, 0.0], 180.0).place([0.25, 0.0]), [0.75, 1.0]));
    assert!(near(layout([-1.0, 1.0], [0.0, 0.0], 0.0).place([0.25, 0.0]), [0.75, 0.0]));
    assert!(near(layout([2.0, 1.0], [0.0, 0.0], 90.0).place([0.5, 0.75]), [0.0, 0.5]), "turned before it is scaled");
}

#[test]
fn stickers_stay_on_their_panels() {
    let elsewhere = Layout { panels: vec![8], ..layout([1.0, 1.0], [0.0, 0.0], 0.0) };
    assert!(cut(&panel(), &elsewhere, 0.0).is_none());
    assert!(cut(&panel(), &Layout { set: 2, ..layout([1.0, 1.0], [0.0, 0.0], 0.0) }, 0.0).is_none(), "no such UV set");
    assert!(cut(&panel(), &layout([4.0, 4.0], [3.0, 0.0], 0.0), 0.0).is_none(), "off the panel");
}

#[test]
fn a_higher_layer_lies_over_a_lower() {
    let whole = || layout([1.0, 1.0], [0.0, 0.0], 0.0);
    let stickers = [sticker(1, 2, whole()), sticker(2, 0, whole()), sticker(3, 2, whole())];
    let drawable = lay(&[&panel()], &stickers, |s| s.picture != 3);
    let pictures: Vec<_> = drawable.shaders.iter().map(|s| s.base_texture().unwrap().to_owned()).collect();
    assert_eq!(pictures, [stickers[1].texture(), stickers[0].texture()]);
    let height = |k: usize| drawable.meshes[k].positions[0][1];
    assert!(0.0 < height(0) && height(0) < height(1));
    assert_eq!(lay(&[], &[], |_| true).shaders.len(), 1, "the material stays");
}

#[test]
fn a_picture_says_how_much_there_is_of_each_colour() {
    // Red (linear, half), then opaque white over it; the third colour is none.
    let colours = [0xFF00_0080, 0xFFFF_FFFF, 0];
    let mut data = [[255, 0, 0, 255], [255, 255, 0, 255], [0, 0, 255, 255], [128, 0, 0, 255]].concat();
    colour(&mut data, colours);
    assert_eq!(data[..4], [188, 0, 0, 255]);
    assert_eq!(data[4..8], [255; 4]);
    assert_eq!(data[8..12], [188, 0, 0, 0], "nothing there, in the colour next to it");
    assert_eq!(data[12..16], [188, 0, 0, 128]);
    let mut data = [200, 200, 200, 255];
    colour(&mut data, [0; 3]);
    assert_eq!(data, [0; 4], "no colours, nothing to see");
}
