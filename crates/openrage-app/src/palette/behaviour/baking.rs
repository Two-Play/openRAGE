use super::super::*;

#[test]
fn a_palette_pixel_is_interpolated_between_columns() {
    let pal = [0, 0, 0, 255, 100, 50, 0, 255, 200, 100, 20, 255];
    assert_eq!(palette_at(&pal, 3, 1, 0, 0.0), [0.0, 0.0, 0.0]);
    assert_eq!(palette_at(&pal, 3, 1, 0, 0.5), [50.0, 25.0, 0.0]);
    assert_eq!(palette_at(&pal, 3, 1, 0, 1.5), [150.0, 75.0, 10.0]);
    assert_eq!(palette_at(&pal, 3, 1, 0, 2.0), [200.0, 100.0, 20.0]);
}

#[test]
fn a_palette_pixel_outside_the_palette_is_clamped_to_its_edge() {
    let pal = [10, 0, 0, 255, 20, 0, 0, 255, 30, 0, 0, 255, 40, 0, 0, 255];
    assert_eq!(palette_at(&pal, 2, 2, 0, -5.0)[0], 10.0);
    assert_eq!(palette_at(&pal, 2, 2, 0, 99.0)[0], 20.0);
    assert_eq!(palette_at(&pal, 2, 2, 7, 0.0)[0], 30.0, "a row past the end is the last row");
    assert_eq!(palette_at(&pal, 1, 4, 0, 3.0)[0], 10.0);
}

#[test]
fn a_palette_shorter_than_it_says_reads_zeros() {
    assert_eq!(palette_at(&[5, 6, 7, 255], 2, 1, 0, 1.0), [0.0, 0.0, 0.0]);
}

#[test]
fn green_picks_the_paint_red_the_worn_colour_and_blue_how_much_of_it_shows() {
    let pal = super::support::vehicle_palette();
    let slot = VehicleSlot { paint: 0, worn: 1, ..Default::default() };
    assert_eq!(bake_vehicle(&[0, 255, 0, 7], &pal, 3, 2, slot), [200, 0, 0, 7]);
    assert_eq!(bake_vehicle(&[0, 0, 255, 255], &pal, 3, 2, slot), [0, 0, 90, 255]);
    assert_eq!(bake_vehicle(&[0, 255, 128, 255], &pal, 3, 2, slot), [100, 0, 45, 255]);
    let turned = VehicleSlot { paint: 1, worn: 0, ..Default::default() };
    assert_eq!(bake_vehicle(&[255, 0, 255, 255], &pal, 3, 2, turned), [200, 0, 0, 255], "the worn column is red's");
}

#[test]
fn every_vehicle_pixel_keeps_its_alpha_and_trailing_bytes_are_dropped() {
    let pal = super::support::vehicle_palette();
    let slot = VehicleSlot { paint: 0, worn: 0, ..Default::default() };
    let out = bake_vehicle(&[0, 0, 0, 1, 0, 255, 0, 2, 9, 9], &pal, 3, 2, slot);
    assert_eq!(out, [0, 0, 0, 1, 200, 0, 0, 2]);
}

#[test]
fn an_empty_palette_leaves_the_vehicle_shade_as_it_is() {
    let shade = [1, 2, 3, 4, 5, 6, 7, 8];
    assert_eq!(bake_vehicle(&shade, &[], 0, 0, VehicleSlot { paint: 0, worn: 0, ..Default::default() }), shade);
    assert_eq!(bake_vehicle(&shade, &[0; 8], 2, 0, VehicleSlot { paint: 0, worn: 0, ..Default::default() }), shade);
}

#[test]
fn a_livery_is_coloured_from_its_rows_and_as_opaque_as_its_red_says() {
    let pal = super::support::vehicle_palette();
    let bake = |pixel: [u8; 4]| coats::bake_livery(&pixel, &pal, 3, 2, &[0, 1]).unwrap();
    assert_eq!(bake([255, 255, 8, 0]), [200, 0, 0, 255], "the first of the livery's rows");
    assert_eq!(bake([255, 255, 24, 0]), [0, 0, 90, 255], "the second");
    assert_eq!(bake([255, 255, 200, 0]), [200, 0, 0, 255], "one it does not have is the palette's first");
    assert_eq!(bake([38, 255, 8, 255])[3], 0, "alpha says nothing");
    assert_eq!(bake([153, 255, 8, 0])[3], 255);
    assert!((100..160).contains(&bake([96, 255, 8, 0])[3]));
    assert!(coats::bake_livery(&[0; 4], &pal, 3, 2, &[]).is_none());
}

#[test]
fn a_picture_of_the_surface_goes_between_the_two_ends_of_its_finish() {
    let metal = Finish { metal: [0.5, 1.0], rough: [0.0, 1.0] };
    let paint = Finish { metal: [0.0; 2], rough: [0.2, 0.6] };
    let (own, bare) = ([255, 255, 40, 9, 0, 0, 80, 9], [255, 51, 200, 1]);
    // The worn part shows only at the second pixel; its picture and the control map have sizes of their own.
    let control = [0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 255, 255, 0, 0, 255, 255];
    let made = bake_finish((&own, 2), (&bare, 1), (&control, 4), [paint, metal]);
    assert_eq!(made, [0, 153, 40, 9, 255, 51, 200, 9]);
    assert_eq!(Finish::default().metal, [0.0; 2], "what is not known is no metal");
}
