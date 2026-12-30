use super::*;

const WEAPONS: &str = r#"<CWeaponInfoBlob><Infos>
 <Item type="CWeaponInfo"><Name>weapon_zz_long</Name><AttachPoints>
  <Item><AttachBone>WAPGrip</AttachBone><Components>
   <Item><Name>zz_grip_a</Name><Default value="false" /></Item>
   <Item><Name>zz_grip_b</Name><Default value="true" /></Item></Components></Item>
  <Item><AttachBone>WAPBarrel</AttachBone><Components>
   <Item><Name>zz_barrel</Name><Default value="true" /></Item>
   <Item><Name /><Default value="true" /></Item></Components></Item></AttachPoints></Item>
 <Item type="CWeaponInfo"><Name>weapon_zz_short</Name><AttachPoints>
  <Item><AttachBone>WAPGrip</AttachBone><Components>
   <Item><Name>zz_grip_a</Name><Default value="true" /></Item></Components></Item></AttachPoints></Item>
</Infos></CWeaponInfoBlob>"#;

/// An item of the catalogue as the XML of the file has it.
fn item(key: &str, group: &str, model: &str) -> String {
    let model = if model.is_empty() {
        "<hash_6C42F444 />".to_owned()
    } else {
        format!("<hash_6C42F444>{model}</hash_6C42F444>")
    };
    format!("   {ITEM}>\n    <key>{key}</key>\n    <group>{group}</group>\n    {model}\n   </Item>\n")
}

fn known() -> Weapons {
    let mut known = Weapons::default();
    let catalogue = [
        item("weapon_zz_long", "weapon", "w_zz01"),
        item("weapon_zz_fist", "weapon", ""),
        item("weapon_zz_short", "weapon", "w_zz01"),
        item("weapon_zz_online", "weapon", "w_yy01"),
        item("zz_grip_a", "component", "w_zz01_grip1"),
        item("zz_grip_b", "component", "w_zz01_grip2"),
        item("zz_barrel", "component", "w_zz01_barrel1"),
    ];
    known.add_items(&format!("<R>\n{}</R>", catalogue.concat()));
    known.add_defaults(WEAPONS);
    for name in [
        "w_zz01",
        "w_zz01_grip1",
        "w_zz01_grip2",
        "w_zz01_barrel1",
        "w_yy01",
        "w_yy01_grip2",
        "w_yy01_grip1",
        "w_yy01_wrap1",
        "w_yy012_grip1",
    ] {
        known.models.insert(joaat(name), vec![format!("old/{name}.ydr"), format!("new/{name}.ydr")]);
    }
    known
}

fn names(files: Vec<(&String, u32)>) -> Vec<&str> {
    files.into_iter().map(|(path, _)| path.as_str()).collect()
}

#[test]
fn a_weapon_has_the_parts_it_comes_with() {
    let known = known();
    let parts = |weapon: Option<&str>| names(known.part_files(joaat("w_zz01"), weapon.map(joaat)));
    assert_eq!(parts(Some("weapon_zz_long")), ["new/w_zz01_grip2.ydr", "new/w_zz01_barrel1.ydr"]);
    assert_eq!(parts(Some("weapon_zz_short")), ["new/w_zz01_grip1.ydr"], "the same model, other parts");
    assert_eq!(parts(None), parts(Some("weapon_zz_long")), "the model alone: the weapon with the most parts");
}

#[test]
fn a_weapon_without_a_definition_has_the_first_part_of_each_place() {
    let known = known();
    let parts = names(known.part_files(joaat("w_yy01"), Some(joaat("weapon_zz_online"))));
    assert_eq!(parts, ["new/w_yy01_grip1.ydr"]);
}

#[test]
fn an_item_without_a_model_does_not_take_the_next_one_s() {
    let known = known();
    assert_eq!(known.weapons.len(), 4);
    assert_eq!(known.items.get(&joaat("weapon_zz_fist")), None);
}

#[test]
fn the_field_with_the_model_may_be_spelled() {
    for tag in ["hash_6C42F444", "MODEL", "Model"] {
        let mut known = Weapons::default();
        known.add_items(&item("weapon_zz", "weapon", "w_zz01").replace("hash_6C42F444", tag));
        assert_eq!(known.items.get(&joaat("weapon_zz")), Some(&joaat("w_zz01")), "{tag}");
    }
}

#[test]
fn only_the_full_models_of_the_weapon_archives_count() {
    assert!(is_model("packs_0.rpf/packs/base/models/weapons.rpf/w_zz01.ydr"));
    assert!(!is_model("packs_0.rpf/packs/base/models/weapons.rpf/w_zz01_hi.ydr"));
    assert!(!is_model("packs_0.rpf/packs/base/models/other.rpf/w_zz01.ydr"));
}

#[test]
fn a_part_sits_where_the_definition_says_if_its_bone_does_not() {
    use rage_formats::drawable::Bone;
    let skeleton = |names: &[&str]| Skeleton {
        bones: names.iter().map(|name| Bone { name: (*name).to_owned(), ..Bone::default() }).collect(),
    };
    let named = |bone: &str, place: &str| {
        let mut part = Drawable { skeleton: Some(skeleton(&[bone])), ..Drawable::default() };
        name_place(&mut part, &skeleton(&["root", "WAPGrip", "WAPBarrel"]), joaat(place));
        part.skeleton.unwrap().bones.remove(0).name
    };
    assert_eq!(named("w_zz01_grip1", "WAPGrip"), "AAPGrip");
    assert_eq!(named("AAPBarrel", "WAPGrip"), "AAPBarrel", "the part knows better");
    assert_eq!(named("w_zz01_grip1", "WAPScope"), "w_zz01_grip1", "the gun has no such bone");
}

#[test]
fn a_file_without_a_name_is_called_by_its_hash() {
    assert_eq!(hash_of("a.rpf/hash/00C0FFE1.yft"), 0x00C0_FFE1);
    assert_eq!(hash_of("a.rpf/hash/00C0FFE1.rpf/zz.yft"), joaat("zz"));
}
