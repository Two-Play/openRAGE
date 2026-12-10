use super::*;

fn vehicle(name: &str, title: &str, class: &str) -> Vehicle {
    Vehicle { name: name.into(), title: title.into(), class: class.into(), ..Vehicle::default() }
}

#[test]
fn classes_are_counted_most_common_first() {
    let list = [vehicle("a", "", "suv"), vehicle("b", "", "boat"), vehicle("c", "", "suv")];
    assert_eq!(class_counts(&list), vec![("suv".to_owned(), 2), ("boat".to_owned(), 1)]);
}

#[test]
fn search_finds_names_titles_and_hashes() {
    let v = vehicle("adder", "Truffade Adder", "super");
    let hash = rage_core::hash::joaat("adder");
    assert!(matches(&v, ""));
    assert!(matches(&v, "ADD"));
    assert!(matches(&v, "truffade"));
    assert!(matches(&v, &format!("0x{hash:08x}")));
    assert!(matches(&v, &hash.to_string()));
    assert!(matches(&v, &(hash as i32).to_string()));
    assert!(!matches(&v, "zentorno"));
}

#[test]
fn the_detail_rows_name_hash_and_files() {
    let mut v = vehicle("adder", "", "super");
    v.handling_id = "ADDER".into();
    v.meta_path = "update/update.rpf/vehicles.meta".into();
    let rows = id_rows(&v);
    let hash = rage_core::hash::joaat("adder");
    assert_eq!(rows[0], ("hash".to_owned(), format!("0x{hash:08X}")));
    assert_eq!(rows[3], ("handling".to_owned(), "ADDER".to_owned()));
    // No model found: no model row.
    assert_eq!(rows.last().unwrap(), &("meta".to_owned(), v.meta_path.clone()));
    assert_eq!(rows.len(), 5);
}

#[test]
fn the_card_model_shows_the_filtered_vehicles() {
    let list = Arc::new(vec![vehicle("a", "Alpha", "suv"), vehicle("b", "Beta", "boat")]);
    let model = CardModel::new(list, Rc::new(vec![1]));
    assert_eq!(model.row_count(), 1);
    let card = model.row_data(0).unwrap();
    assert_eq!(card.name, "b");
    assert_eq!(card.title, "Beta");
    assert!(model.row_data(1).is_none());
}

#[test]
fn tags_are_not_repeated() {
    let mut v = vehicle("alkonost", "", "plane");
    v.kind = "plane".into();
    assert_eq!(tags(&v), ["plane"]);
    v.kind = "heli".into();
    assert_eq!(tags(&v), ["plane", "heli"]);
}

#[test]
fn dlcs_are_counted_base_game_first() {
    let mut list = [vehicle("a", "", "suv"), vehicle("b", "", "suv"), vehicle("c", "", "suv")];
    list[0].meta_path = "update/x64/dlcpacks/mpbiker/dlc.rpf/vehicles.meta".into();
    list[1].meta_path = "common.rpf/data/levels/gta5/vehicles.meta".into();
    list[2].meta_path = "update/x64/dlcpacks/mpBeach/dlc.rpf/vehicles.meta".into();
    assert_eq!(dlc_counts(&list), vec![(None, 1), (Some("mpBeach".to_owned()), 1), (Some("mpbiker".to_owned()), 1)]);
}
