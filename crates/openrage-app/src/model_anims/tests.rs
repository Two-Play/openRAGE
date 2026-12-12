use super::*;

const PEDS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<CPedModelInfo__InitDataList>
 <InitDatas itemType="CPedModelInfo__InitData">
  <Item>
   <Name>A_M_Y_Hipster_01</Name>
   <ClipDictionaryName>move_m@generic</ClipDictionaryName>
   <MovementClipSet>move_m@hipster@a</MovementClipSet>
   <MovementClipSets>
    <Item>move_m@hipster@a</Item>
    <Item>move_m@confident</Item>
   </MovementClipSets>
   <StrafeClipSet>move_ped_strafing</StrafeClipSet>
   <DefaultGestureClipSet>ANIM_GROUP_GESTURE_M_GENERIC</DefaultGestureClipSet>
   <FullBodyDamageClipSet>CLIP_SET_ID_INVALID</FullBodyDamageClipSet>
  </Item>
  <Item>
   <Name>A_C_Chop</Name>
   <ClipDictionaryName>NULL</ClipDictionaryName>
   <MovementClipSet />
  </Item>
 </InitDatas>
</CPedModelInfo__InitDataList>"#;

const SETS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<fwClipSetManager>
 <clipSets>
  <Item type="fwClipSet" key="move_m@hipster@a">
   <fallbackId>move_m@generic</fallbackId>
   <clipDictionaryName>move_m@hipster@a</clipDictionaryName>
  </Item>
  <Item type="fwClipSet" key="hash_07E333C8">
   <fallbackId />
   <clipDictionaryName>move_m@generic</clipDictionaryName>
  </Item>
  <Item type="fwClipSet" key="move_ped_strafing">
   <fallbackId />
   <clipDictionaryName>move_strafing</clipDictionaryName>
  </Item>
 </clipSets>
</fwClipSetManager>"#;

fn sets() -> ClipSets {
    let mut sets = ClipSets::default();
    sets.add_xml(SETS);
    sets
}

#[test]
fn reads_the_animation_fields_of_peds() {
    let peds = parse_peds(PEDS);
    let hipster = &peds["a_m_y_hipster_01"];
    let fields: Vec<(&str, &str)> = hipster.iter().map(|(f, v)| (f.as_str(), v.as_str())).collect();
    assert_eq!(
        fields,
        [
            ("ClipDictionaryName", "move_m@generic"),
            ("MovementClipSet", "move_m@hipster@a"),
            ("MovementClipSets", "move_m@hipster@a"),
            ("MovementClipSets", "move_m@confident"),
            ("StrafeClipSet", "move_ped_strafing"),
            ("DefaultGestureClipSet", "ANIM_GROUP_GESTURE_M_GENERIC"),
        ]
    );
    assert!(peds["a_c_chop"].is_empty(), "NULL and empty values name nothing");
}

#[test]
fn clip_sets_follow_their_fallbacks_and_hashed_names() {
    let sets = sets();
    assert_eq!(sets.len(), 3);
    assert_eq!(
        sets.dictionaries("move_m@hipster@a").unwrap(),
        [
            ("move_m@hipster@a".to_owned(), "move_m@hipster@a".to_owned()),
            ("move_m@generic".to_owned(), "move_m@generic".to_owned()),
        ]
    );
    // A set the file names by hash only is found by its name.
    assert_eq!(sets.dictionaries("MOVE_M@GENERIC").unwrap().len(), 1);
    assert_eq!(sets.dictionaries("move_m@unknown"), None);
}

#[test]
fn a_fallback_loop_ends() {
    let mut sets = ClipSets::default();
    sets.add_xml(
        r#"<fwClipSetManager><clipSets>
        <Item key="a"><fallbackId>b</fallbackId><clipDictionaryName>da</clipDictionaryName></Item>
        <Item key="b"><fallbackId>a</fallbackId><clipDictionaryName>db</clipDictionaryName></Item>
        </clipSets></fwClipSetManager>"#,
    );
    assert_eq!(sets.dictionaries("a").unwrap().len(), 2);
}

#[test]
fn rdr2_clip_sets_list_their_dictionaries_by_hash() {
    let mut sets = ClipSets::default();
    sets.add_xml(
        r#"<fwClipSetManager><ClipSets>
        <Item type="fwClipSetWithGetup" key="hash_BB22CDED">
         <Groups />
         <hash_AEB86663><Item>hash_322DBB3B</Item></hash_AEB86663>
        </Item></ClipSets></fwClipSetManager>"#,
    );
    let found = sets.dictionaries("hash_BB22CDED").unwrap();
    assert_eq!(found, [("hash_322DBB3B".to_owned(), "hash_BB22CDED".to_owned())]);
}

#[test]
fn a_ped_links_its_own_dictionary_first_then_its_clip_sets() {
    let peds = parse_peds(PEDS);
    let (links, unknown) = ped_links(&peds["a_m_y_hipster_01"], &sets(), "peds.ymt");
    let names: Vec<&str> = links.iter().map(|l| l.dictionary.as_str()).collect();
    assert_eq!(names, ["move_m@generic", "move_m@hipster@a", "move_strafing"], "each dictionary once");
    assert_eq!(links[0].source, "peds.ymt · ClipDictionaryName");
    assert_eq!(links[1].source, "peds.ymt · MovementClipSet move_m@hipster@a");
    assert_eq!(links[2].source, "peds.ymt · StrafeClipSet move_ped_strafing");
    assert!(links.iter().all(|l| l.clip.is_none() && l.vpath.is_none()));
    assert_eq!(unknown, ["move_m@confident", "ANIM_GROUP_GESTURE_M_GENERIC"]);
}

#[test]
fn a_fallback_dictionary_says_which_set_it_comes_from() {
    let fields = vec![("MovementClipSet".to_owned(), "move_m@hipster@a".to_owned())];
    let (links, _) = ped_links(&fields, &sets(), "peds.meta");
    assert_eq!(links[1].dictionary, "move_m@generic");
    assert_eq!(links[1].source, "peds.meta · MovementClipSet move_m@hipster@a → fallback move_m@generic");
}

const VEHICLES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<CVehicleModelInfo__InitDataList>
 <InitDatas>
  <Item>
   <modelName>issi2</modelName>
   <animConvRoofDictName>va_issi2</animConvRoofDictName>
   <animConvRoofName>roof</animConvRoofName>
   <layout>LAYOUT_LOW</layout>
  </Item>
  <Item>
   <modelName>Adder</modelName>
   <animConvRoofDictName>null</animConvRoofDictName>
   <animConvRoofName>null</animConvRoofName>
  </Item>
 </InitDatas>
</CVehicleModelInfo__InitDataList>"#;

#[test]
fn vehicles_link_their_convertible_roof() {
    let vehicles = parse_vehicles(VEHICLES);
    let link = roof_link(&vehicles["issi2"], "vehicles.meta").unwrap();
    assert_eq!(link.dictionary, "va_issi2");
    assert_eq!(link.clip.as_deref(), Some("roof"));
    assert_eq!(link.source, "vehicles.meta · animConvRoofDictName");
    assert_eq!(vehicles["adder"], None, "a vehicle without a roof is still known");
    assert!(roof_link(&vehicles["adder"], "vehicles.meta").is_none());
}

const YTYP: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<CMapTypes>
 <archetypes>
  <Item type="CBaseArchetypeDef">
   <name>prop_windmill_01</name>
   <clipDictionary>v_industrial</clipDictionary>
  </Item>
  <Item type="CBaseArchetypeDef">
   <name>hash_745F3384</name>
   <clipDictionary />
  </Item>
 </archetypes>
</CMapTypes>"#;

#[test]
fn props_link_the_clip_dictionary_of_their_archetype() {
    let link = archetype_link(YTYP, "prop_windmill_01", "v_industrial.ytyp").unwrap();
    assert_eq!(link.dictionary, "v_industrial");
    assert_eq!(link.clip.as_deref(), Some("prop_windmill_01"), "the clip is named after the archetype");
    assert_eq!(link.source, "v_industrial.ytyp · clipDictionary");
    assert!(archetype_link(YTYP, "prop_other", "v_industrial.ytyp").is_none());
}

#[test]
fn archetypes_named_by_hash_are_found_and_may_have_no_dictionary() {
    let named = format!("hash_{:08X}", joaat("prop_windmill_02"));
    let xml = YTYP.replace("hash_745F3384", &named);
    assert!(archetype_link(&xml, "prop_windmill_02", "x.ytyp").is_none());
    let xml = xml.replace("<clipDictionary />", "<clipDictionary>v_x</clipDictionary>");
    assert_eq!(archetype_link(&xml, "prop_windmill_02", "x.ytyp").unwrap().dictionary, "v_x");
}

#[test]
fn the_copy_beside_the_model_wins_then_the_newest() {
    let copies = vec![
        "x64c.rpf/anim/ingame/clip_move_.rpf/move_m@generic.ycd".to_owned(),
        "update/x64/dlcpacks/patchday3ng/dlc.rpf/x64/anim/ingame/clip_move_.rpf/move_m@generic.ycd".to_owned(),
        "update/x64/dlcpacks/patchday13ng/dlc.rpf/x64/anim/ingame/clip_move_.rpf/move_m@generic.ycd".to_owned(),
    ];
    assert_eq!(pick_copy(&copies, "x64v.rpf/models/cdimages/streamedpeds.rpf/a.ydd"), Some(&copies[2]));
    let beside = vec![copies[0].clone(), "x64c.rpf/levels/props.rpf/v_industrial.ycd".to_owned()];
    assert_eq!(pick_copy(&beside, "x64c.rpf/levels/props.rpf/prop_windmill_01.yft"), Some(&beside[1]));
    assert_eq!(pick_copy(&[], "a.yft"), None);
}

#[test]
fn model_names_drop_folder_extension_and_high_detail() {
    assert_eq!(model_name("x64e.rpf/levels/gta5/vehicles.rpf/Issi2_hi.yft"), "issi2");
    assert_eq!(model_name("a_m_y_hipster_01.ydd"), "a_m_y_hipster_01");
}

#[test]
fn hashed_and_plain_names_hash_alike() {
    assert_eq!(name_hash("move_m@generic"), 0x07E3_33C8);
    assert_eq!(name_hash("hash_07E333C8"), 0x07E3_33C8);
    assert!(is_none(" NULL ") && is_none("clip_set_id_invalid") && !is_none("dam_ko"));
}
