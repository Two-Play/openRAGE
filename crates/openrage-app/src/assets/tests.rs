use std::collections::HashMap;

use super::paint::{Kinds, Paint, colour_for, parse_palette, parse_variations, pick};
use super::thumbs::{fit, opaque_bounds, relative_path};
use super::vehicles::{Found, model_name, parse_handling_meta, parse_vehicles_meta, stats, title};
use super::{Category, dlc_pack, enum_label, vehicles};

const VEHICLES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<CVehicleModelInfo__InitDataList>
  <residentTxd>vehshare</residentTxd>
  <InitDatas>
    <Item>
      <modelName>testcar</modelName>
      <txdName>testcar</txdName>
      <handlingId>TESTCAR</handlingId>
      <gameName>TESTCAR</gameName>
      <vehicleMakeName>TESTMAKE</vehicleMakeName>
      <type>VEHICLE_TYPE_CAR</type>
      <vehicleClass>VC_OFF_ROAD</vehicleClass>
      <wheelScale value="0.25" />
      <lodDistances content="float_array">
        10.0
        25.0
      </lodDistances>
      <txdRelationships><Item>x</Item></txdRelationships>
    </Item>
    <Item>
      <txdName>no model name</txdName>
    </Item>
  </InitDatas>
</CVehicleModelInfo__InitDataList>"#;

const HANDLING: &str = r#"<CHandlingData>
  <HandlingData>
    <Item type="CHandlingData">
      <handlingName>TestCar</handlingName>
      <fMass value="1800.000000" />
      <vecCentreOfMassOffset x="0.0" y="0.1" z="-0.2" />
      <nInitialDriveGears value="6" />
      <fInitialDriveMaxFlatVel value="160.6" />
      <SubHandlingData><Item type="NULL" /></SubHandlingData>
    </Item>
  </HandlingData>
</CHandlingData>"#;

fn found() -> Found {
    let mut texts = HashMap::new();
    texts.insert(rage_core::hash::joaat("testcar"), "Rover".to_owned());
    texts.insert(rage_core::hash::joaat("testmake"), "Acme".to_owned());
    let mut models = HashMap::new();
    models.insert("testcar".to_owned(), vec!["x64e.rpf/levels/gta5/vehicles.rpf/testcar.yft".to_owned()]);
    Found {
        metas: vec![("common.rpf/data/levels/gta5/vehicles.meta".into(), parse_vehicles_meta(VEHICLES))],
        handling: parse_handling_meta(HANDLING),
        models,
        texts,
        ..Found::default()
    }
}

#[test]
fn vehicles_meta_gives_simple_fields_of_entries_with_a_model_name() {
    let list = parse_vehicles_meta(VEHICLES);
    assert_eq!(list.len(), 1);
    let fields: HashMap<_, _> = list[0].iter().cloned().collect();
    assert_eq!(fields["modelName"], "testcar");
    assert_eq!(fields["wheelScale"], "0.25");
    assert_eq!(fields["lodDistances"], "10.0 25.0");
    assert!(!fields.contains_key("txdRelationships"));
}

#[test]
fn handling_is_found_by_its_name_in_upper_case() {
    let handling = parse_handling_meta(HANDLING);
    let fields: HashMap<_, _> = handling["TESTCAR"].iter().cloned().collect();
    assert_eq!(fields["fMass"], "1800.000000");
    assert_eq!(fields["vecCentreOfMassOffset"], "0.0, 0.1, -0.2");
    assert!(!fields.contains_key("SubHandlingData"));
}

#[test]
fn a_vehicle_brings_together_meta_handling_model_and_names() {
    let list = found().vehicles();
    assert_eq!(list.len(), 1);
    let v = &list[0];
    assert_eq!(v.name, "testcar");
    assert_eq!(v.title, "Acme Rover");
    assert_eq!(v.class, "off road");
    assert_eq!(v.kind, "car");
    assert_eq!(v.model_path.as_deref(), Some("x64e.rpf/levels/gta5/vehicles.rpf/testcar.yft"));
    assert_eq!(v.handling_value("nInitialDriveGears"), Some("6"));
    assert_eq!(v.field("txdName"), Some("testcar"));
    let s = stats(v);
    assert_eq!(s[0], ("speed", "161".to_owned(), "km/h"));
    assert_eq!(s[1], ("mass", "1800".to_owned(), "kg"));
}

#[test]
fn a_later_definition_replaces_an_earlier_one() {
    let mut f = found();
    let mut update = parse_vehicles_meta(VEHICLES);
    update[0].push(("plateType".into(), "VPT_FRONT_AND_BACK_PLATES".into()));
    f.metas.push(("update/update.rpf/vehicles.meta".into(), update));
    let list = f.vehicles();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].meta_path, "update/update.rpf/vehicles.meta");
    assert!(list[0].field("plateType").is_some());
}

#[test]
fn without_text_the_title_is_the_model_name() {
    let fields = parse_vehicles_meta(VEHICLES).remove(0);
    assert_eq!(title(&fields, &HashMap::new()), "testcar");
}

#[test]
fn model_names_skip_high_detail_models_and_tuning_parts() {
    assert_eq!(model_name("a.rpf/vehicles.rpf/Baller2.yft").as_deref(), Some("baller2"));
    assert_eq!(model_name("a.rpf/vehicles.rpf/baller2_hi.yft"), None);
    assert_eq!(model_name("a.rpf/vehicles.rpf/sultan_mods.rpf/sultan_hood_1.yft"), None);
    assert_eq!(model_name("a.rpf/vehicles.rpf/baller2.ytd"), None);
}

#[test]
fn enum_labels_lose_their_prefix() {
    assert_eq!(enum_label("VC_SPORT_CLASSIC", "VC_"), "sport classic");
    assert_eq!(enum_label("custom", "VC_"), "custom");
}

#[test]
fn categories_round_trip_through_their_key() {
    for c in [Category::Vehicles, Category::Weapons, Category::Peds, Category::Props] {
        assert_eq!(Category::from_key(c.key()), Some(c));
    }
    assert_eq!(relative_path("gta5", Category::Vehicles, "Adder"), std::path::Path::new("gta5/vehicles/adder.webp"));
}

#[test]
fn opaque_bounds_find_the_visible_pixels() {
    let mut rgba = vec![0u8; 4 * 4 * 4];
    for (x, y) in [(1, 1), (2, 3)] {
        rgba[(y * 4 + x) * 4 + 3] = 255;
    }
    assert_eq!(opaque_bounds(&rgba, 4, 4), Some((1, 1, 2, 3)));
    assert_eq!(opaque_bounds(&[0u8; 16], 2, 2), None);
}

#[test]
fn fitting_centres_the_model_and_keeps_its_colour() {
    // A 2×1 red bar in a 4×4 picture becomes a bar across a 10×6 picture.
    let mut rgba = vec![0u8; 4 * 4 * 4];
    for x in 1..3 {
        rgba[(4 + x) * 4..(4 + x) * 4 + 4].copy_from_slice(&[200, 10, 10, 255]);
    }
    let out = fit(&rgba, (4, 4), (10, 6), 1);
    assert_eq!(out.len(), 10 * 6 * 4);
    let px = |x: usize, y: usize| &out[(y * 10 + x) * 4..(y * 10 + x) * 4 + 4];
    assert_eq!(px(0, 0), [0, 0, 0, 0]);
    assert_eq!(px(5, 3)[3], 255);
    assert_eq!(px(5, 3)[0], 200);
    assert_eq!(fit(&[0u8; 16], (2, 2), (3, 3), 0), vec![0; 36]);
}

const CARCOLS: &str = r#"<CVehicleModelInfoVarGlobal>
 <Colors itemType="CVehicleModelColor">
  <Item><color value="0xFF080808" /><colorName>black</colorName></Item>
  <Item><color value="0xFFC00E1A" /><colorName>red</colorName></Item>
  <Item><color value="0xFF7F7F7F" /><colorName>grey</colorName></Item>
 </Colors>
</CVehicleModelInfoVarGlobal>"#;

const VARIATIONS: &str = r#"<CVehicleModelInfoVariation>
 <variationData itemType="CVehicleVariationData">
  <Item>
   <modelName>TestCar</modelName>
   <colors itemType="CVehicleModelColorIndices">
    <Item><indices>0 2 0 156 0 0</indices></Item>
    <Item><indices>1 0 0 156 0 0</indices></Item>
   </colors>
  </Item>
 </variationData>
</CVehicleModelInfoVariation>"#;

#[test]
fn the_palette_is_read_in_order() {
    assert_eq!(parse_palette(CARCOLS), vec![[8, 8, 8], [0xC0, 0x0E, 0x1A], [127, 127, 127]]);
    assert!(parse_palette("<CVehicleModelInfoVarGlobal><Kits /></CVehicleModelInfoVarGlobal>").is_empty());
}

#[test]
fn a_combination_that_is_not_black_is_picked() {
    let combos = &parse_variations(VARIATIONS)["testcar"];
    assert_eq!(combos[0], vec![0, 2, 0, 156, 0, 0]);
    let palette = parse_palette(CARCOLS);
    // Only the second has a primary colour that is not near black.
    for seed in [0, 1, 7] {
        let paint = pick(combos, &palette, seed).unwrap();
        assert_eq!((paint.primary, paint.secondary), ([0xC0, 0x0E, 0x1A], [8, 8, 8]));
        assert_eq!((paint.interior, paint.dashboard), (Some([8, 8, 8]), Some([8, 8, 8])));
    }
    // Grey before black, colour before grey.
    let grey_or_red = [vec![2, 0], vec![1, 0]];
    for seed in [0, 1] {
        assert_eq!(pick(&grey_or_red, &palette, seed).map(|p| p.primary), Some([0xC0, 0x0E, 0x1A]));
    }
    assert_eq!(pick(&[vec![0, 0], vec![2, 0]], &palette, 0).map(|p| p.primary), Some([127, 127, 127]));
    // All black: black it is.
    assert_eq!(pick(&[vec![0, 0]], &palette, 3).map(|p| p.primary), Some([8, 8, 8]));
    // Indices beyond the palette do not count.
    assert_eq!(pick(&[vec![9, 9]], &palette, 0), None);
}

#[test]
fn the_vehicle_gets_its_paint() {
    let mut f = found();
    f.palette = parse_palette(CARCOLS);
    f.variations = parse_variations(VARIATIONS);
    assert_eq!(f.vehicles()[0].paint.map(|p| p.primary), Some([0xC0, 0x0E, 0x1A]));
    let _ = Kinds { paint: 5.0, glass: 6.0 };
}

#[test]
fn shaders_take_the_colours_of_the_combination() {
    let paint =
        Paint { primary: [1, 1, 1], secondary: [2, 2, 2], wheels: None, interior: Some([3, 3, 3]), dashboard: None };
    assert_eq!(colour_for("vehicle_paint1_enveff", &paint), Some([1, 1, 1]));
    assert_eq!(colour_for("vehicle_paint3", &paint), Some([1, 1, 1]));
    assert_eq!(colour_for("vehicle_paint2", &paint), Some([2, 2, 2]));
    assert_eq!(colour_for("vehicle_interior2", &paint), Some([3, 3, 3]));
    assert_eq!(colour_for("vehicle_dash_emissive", &paint), None);
    assert_eq!(colour_for("vehicle_tire", &paint), None);
}

#[test]
fn vehicle_dictionaries_are_found_in_vehicle_archives() {
    let base = "x64e.rpf/levels/gta5/vehicles.rpf/vehshare_worn.ytd";
    assert_eq!(vehicles::vehicle_dictionary(base).as_deref(), Some("vehshare_worn"));
    let dlc = "update/x64/dlcpacks/mpsecurity/dlc1.rpf/x64/levels/gta5/vehicles/mpsecurity.rpf/Reever.ytd";
    assert_eq!(vehicles::vehicle_dictionary(dlc).as_deref(), Some("reever"));
    assert_eq!(vehicles::vehicle_dictionary("x64e.rpf/levels/gta5/vehicles.rpf/reever+hi.ytd"), None);
    assert_eq!(vehicles::vehicle_dictionary("x64c.rpf/levels/gta5/props/prop.ytd"), None);
}

#[test]
fn txd_relationships_are_read_and_older_models_kept() {
    let xml = r#"<CVehicleModelInfo__InitDataList><txdRelationships>
        <Item><parent>vehicles_biker_shared</parent><child>Reever</child></Item>
        <Item><parent>vehshare</parent><child>vehicles_biker_shared</child></Item>
    </txdRelationships></CVehicleModelInfo__InitDataList>"#;
    let parents = vehicles::parse_txd_parents(xml);
    assert_eq!(parents.get("reever").map(String::as_str), Some("vehicles_biker_shared"));
    assert_eq!(parents.get("vehicles_biker_shared").map(String::as_str), Some("vehshare"));
    let mut f = found();
    f.models.get_mut("testcar").unwrap().insert(0, "old.rpf/testcar.yft".into());
    let v = &f.vehicles()[0];
    assert_eq!(v.model_path.as_deref(), Some("x64e.rpf/levels/gta5/vehicles.rpf/testcar.yft"));
    assert_eq!(v.older_models, ["old.rpf/testcar.yft"]);
}

#[test]
fn the_dlc_pack_is_the_folder_after_dlcpacks() {
    assert_eq!(
        dlc_pack("update/x64/dlcpacks/mpchristmas2017/dlc.rpf/common/data/levels/gta5/vehicles.meta"),
        Some("mpchristmas2017")
    );
    assert_eq!(dlc_pack("x64/DLCPacks/mpBiker/dlc.rpf/vehicles.meta"), Some("mpBiker"));
    assert_eq!(dlc_pack("common.rpf/data/levels/gta5/vehicles.meta"), None);
    assert_eq!(dlc_pack("update/update.rpf/common/data/levels/gta5/vehicles.meta"), None);
    assert_eq!(dlc_pack("x64/dlcpacks/"), None);
}
