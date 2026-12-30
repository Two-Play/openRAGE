use super::super::*;

fn item(model: &str, slots: &[(&str, &str)]) -> String {
    let slot = |(paint, worn): &(&str, &str)| {
        format!("<Item><hash_A2039C71 value=\"{paint}\"/><hash_41F13680 value=\"{worn}\"/></Item>")
    };
    let slots: String = slots.iter().map(slot).collect();
    format!(
        "<Item><modelName>{model}</modelName><hash_99C68B00><Item><hash_E0E9752E>{slots}</hash_E0E9752E></Item></hash_99C68B00></Item>"
    )
}

fn document(items: &[String]) -> String {
    format!("<Root><variationData>{}</variationData></Root>", items.concat())
}

#[test]
fn xml_that_cannot_be_read_gives_no_variations() {
    assert!(parse_carvariations("not xml at all").is_empty());
    assert!(parse_carvariations("").is_empty());
    assert!(parse_carvariations("<Root><a></Root>").is_empty());
    assert!(parse_carvariations("<!DOCTYPE a [<!ENTITY x \"y\">]><Root>&x;</Root>").is_empty());
}

#[test]
fn a_model_gets_its_slots_in_order_under_a_lowercase_trimmed_name() {
    let xml = document(&[item("  CART07 ", &[("1", "2"), ("3", "4")])]);
    let found = parse_carvariations(&xml);
    assert_eq!(found.len(), 1);
    assert_eq!(
        found["cart07"].coats[0].slots,
        [
            VehicleSlot { paint: 1, worn: 2, ..Default::default() },
            VehicleSlot { paint: 3, worn: 4, ..Default::default() }
        ]
    );
}

#[test]
fn a_vehicle_has_all_its_variations() {
    let xml = "<Root><Item><modelName>a</modelName><hash_99C68B00>\
        <Item><hash_E0E9752E><Item><hash_A2039C71 value=\"1\"/><hash_41F13680 value=\"1\"/></Item></hash_E0E9752E></Item>\
        <Item><hash_E0E9752E><Item><hash_A2039C71 value=\"9\"/><hash_41F13680 value=\"9\"/></Item></hash_E0E9752E></Item>\
        </hash_99C68B00></Item></Root>";
    assert_eq!(parse_carvariations(xml)["a"].coats[0].slots, [VehicleSlot { paint: 1, worn: 1, ..Default::default() }]);
    assert_eq!(parse_carvariations(xml)["a"].coats[1].slots, [VehicleSlot { paint: 9, worn: 9, ..Default::default() }]);
}

#[test]
fn the_first_entry_of_a_model_wins() {
    let xml = document(&[item("a", &[("1", "1")]), item("A", &[("2", "2")])]);
    assert_eq!(
        parse_carvariations(&xml)["a"].coats[0].slots,
        [VehicleSlot { paint: 1, worn: 1, ..Default::default() }]
    );
}

#[test]
fn missing_or_bad_numbers_are_zero_and_big_ones_stop_at_255() {
    let xml = document(&[item("a", &[("x", "300"), ("-1", "")])]);
    assert_eq!(
        parse_carvariations(&xml)["a"].coats[0].slots,
        [
            VehicleSlot { paint: 0, worn: 255, ..Default::default() },
            VehicleSlot { paint: 0, worn: 0, ..Default::default() }
        ]
    );
    let bare = "<Root><Item><modelName>b</modelName><hash_99C68B00><Item><hash_E0E9752E><Item/></hash_E0E9752E></Item></hash_99C68B00></Item></Root>";
    assert_eq!(
        parse_carvariations(bare)["b"].coats[0].slots,
        [VehicleSlot { paint: 0, worn: 0, ..Default::default() }]
    );
}

#[test]
fn entries_without_a_name_or_without_slots_are_skipped() {
    let no_name = "<Root><Item><hash_99C68B00><Item><hash_E0E9752E/></Item></hash_99C68B00></Item></Root>";
    assert!(parse_carvariations(no_name).is_empty());
    let no_variation = "<Root><Item><modelName>a</modelName></Item></Root>";
    assert!(parse_carvariations(no_variation).is_empty());
    let no_slots = "<Root><Item><modelName>a</modelName><hash_99C68B00><Item/></hash_99C68B00></Item></Root>";
    assert!(parse_carvariations(no_slots).is_empty());
}

#[test]
fn a_model_with_an_empty_slot_list_has_no_slots() {
    let xml = document(&[item("a", &[])]);
    assert_eq!(parse_carvariations(&xml)["a"].coats[0].slots, []);
}

#[test]
fn a_variation_names_its_livery_and_that_its_picture_and_colours() {
    let coat = |livery: &str| {
        format!("<Item><hash_E0E9752E><Item/></hash_E0E9752E><hash_B8163A30>{livery}</hash_B8163A30></Item>")
    };
    let rows = "<Item><hash_EAD733FC value=\"5\"/></Item><Item><hash_EAD733FC value=\"99\"/></Item>";
    let livery = format!(
        "<Item><hash_4F09E17E>hash_0000002A</hash_4F09E17E><hash_7B05D3E5>signs</hash_7B05D3E5><hash_F0A1F490>{rows}</hash_F0A1F490></Item>"
    );
    let coats = [coat("0"), coat(""), coat("7")].concat();
    let xml = format!(
        "<R><Item><modelName>a</modelName><hash_99C68B00>{coats}</hash_99C68B00><liveries>{livery}</liveries></Item></R>"
    );
    let vehicle = &parse_carvariations(&xml)["a"];
    assert_eq!(vehicle.liveries, [Livery { texture: 42, dictionary: "signs".into(), rows: vec![5, 99] }]);
    let worn: Vec<Option<usize>> = vehicle.coats.iter().map(|c| c.livery).collect();
    assert_eq!(worn, [Some(0), None, None], "one there is not is none");
}

#[test]
fn a_vehicle_the_files_do_not_name_looks_like_the_one_named_most_alike() {
    let all =
        parse_carvariations(&document(&[item("stagecoach004x", &[("4", "4")]), item("stagecoach1", &[("1", "1")])]));
    let paint = |model: &str| variations::vehicle(&all, model).coats[0].slots[0].paint;
    assert_eq!(paint("Stagecoach1_hi"), 1, "the model seen from up close is the same vehicle");
    assert_eq!(paint("stagecoach004_2x"), 4);
    let other = variations::vehicle(&all, "rowboat");
    assert_eq!((other.coats.len(), other.coats[0].slots.len()), (1, 32), "every slot has a colour");
}

#[test]
fn a_slot_names_its_finishes_and_the_list_says_what_they_are() {
    let slot = "<hash_F07A20E3 value=\"3\"/><hash_CC116549 value=\"33\"/>";
    let xml = document(&[
        item("a", &[("1", "2")]).replace("</Item></hash_E0E9752E>", &format!("{slot}</Item></hash_E0E9752E>"))
    ]);
    let read = parse_carvariations(&xml)["a"].coats[0].slots[0];
    assert_eq!(read, VehicleSlot { paint: 1, worn: 2, paint_finish: 3, worn_finish: 33 });
    let list = "<Root><hash_C2FD2BA9><Item><hash_F763652D value=\"0.25\"/><hash_09DD33C1 value=\"1\"/>\
        <hash_E4BE3B70 value=\"0.5\"/><hash_26E5D460 value=\"7\"/></Item><Item/></hash_C2FD2BA9></Root>";
    let none = Finish { metal: [0.0; 2], rough: [0.0; 2] };
    assert_eq!(parse_finishes(list), [Finish { metal: [0.25, 1.0], rough: [0.5, 1.0] }, none]);
    assert!(parse_finishes("<Root/>").is_empty() && parse_finishes("no xml").is_empty());
}
