use super::*;

mod declarations;
mod fragments;
mod geometry;
mod rdr2;
mod shaders;
mod skeleton;
mod support;

#[test]
fn the_level_a_reader_took_is_given_back() {
    // Nothing read: the asked level (capped at 3).
    assert_eq!(with_first_lod(2, || ()).1, 2);
    assert_eq!(with_first_lod(9, || ()).1, 3);
    // The first level noted wins, and levels do not leak into the next read.
    let ((), used) = with_first_lod(1, || {
        note_lod(2);
        note_lod(0);
    });
    assert_eq!(used, 2);
    assert_eq!(with_first_lod(0, || ()).1, 0);
}
