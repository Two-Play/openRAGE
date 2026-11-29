use super::super::summary::*;
use super::super::*;

fn names(hash: u32) -> Option<String> {
    (hash == 0xBEEF).then(|| "dt1_parent".to_owned())
}

fn summary(xml: &str) -> Summary {
    summarize(&parse(xml).expect("parses"), &names)
}

fn fact<'a>(s: &'a Summary, label: &str) -> Option<&'a str> {
    s.facts.iter().find(|(l, _)| l == label).map(|(_, v)| v.as_str())
}

pub(super) const MAP: &str = r#"<CMapData>
 <name>dt1_01</name>
 <parent>hash_0000BEEF</parent>
 <flags value="2" />
 <physicsDictionaries>
  <Item>dt1_01_col</Item>
  <Item>dt1_02_col</Item>
 </physicsDictionaries>
 <entities>
  <Item type="CEntityDef"><archetypeName>a</archetypeName><lodLevel>LODTYPES_DEPTH_HD</lodLevel></Item>
  <Item type="CEntityDef"><archetypeName>b</archetypeName><lodLevel>LODTYPES_DEPTH_HD</lodLevel></Item>
  <Item type="CEntityDef"><archetypeName>c</archetypeName><lodLevel>LODTYPES_DEPTH_LOD</lodLevel></Item>
  <Item type="CEntityDef"><archetypeName>d</archetypeName><lodLevel>LODTYPES_DEPTH_SLOD1</lodLevel></Item>
  <Item type="CMloInstanceDef"><archetypeName>shop</archetypeName><lodLevel>LODTYPES_DEPTH_ORPHANHD</lodLevel></Item>
 </entities>
 <entitiesExtentsMin x="-10" y="20" z="0" />
 <entitiesExtentsMax x="110" y="100.25" z="30" />
 <carGenerators>
  <Item type="CCarGen"><carModel>adder</carModel></Item>
 </carGenerators>
 <timeCycleModifiers />
</CMapData>"#;

pub(super) const TYPES: &str = r#"<CMapTypes>
 <name>dt1_types</name>
 <archetypes>
  <Item type="CBaseArchetypeDef"><name>a</name><textureDictionary>dt1_txd</textureDictionary><clipDictionary /></Item>
  <Item type="CBaseArchetypeDef"><name>b</name><textureDictionary>dt1_txd</textureDictionary></Item>
  <Item type="CTimeArchetypeDef"><name>c</name><textureDictionary>hash_0000BEEF</textureDictionary></Item>
  <Item type="CMloArchetypeDef"><name>shop</name><textureDictionary>shop_txd</textureDictionary><clipDictionary>shop_anims</clipDictionary></Item>
 </archetypes>
 <compositeEntityTypes />
</CMapTypes>"#;

#[test]
fn a_map_counts_its_entities_by_detail_and_names_its_parent_and_collisions() {
    let s = summary(MAP);
    assert_eq!(s.title, "Map · dt1_01");
    assert_eq!(fact(&s, "Entities"), Some("5 (2 high detail, 1 high detail without LOD, 1 LOD, 1 SLOD)"));
    assert_eq!(fact(&s, "Interiors"), Some("1"));
    assert_eq!(fact(&s, "Extents"), Some("120 × 80.3 × 30 m, from -10, 20, 0 to 110, 100.3, 30"));
    assert_eq!(fact(&s, "Parent map"), Some("dt1_parent (hash_0000BEEF)"));
    assert_eq!(fact(&s, "Physics dictionaries"), Some("dt1_01_col, dt1_02_col"));
    assert_eq!(fact(&s, "Car generators"), Some("1"));
    assert_eq!(fact(&s, "Time cycle modifiers"), None);
}

#[test]
fn an_empty_map_says_so_and_claims_nothing_else() {
    let s = summary("<CMapData><entities /></CMapData>");
    assert_eq!(s.title, "Map");
    assert_eq!(s.facts, [("Entities".to_owned(), "0".to_owned())]);
}

#[test]
fn a_map_without_entity_extents_uses_the_streaming_extents() {
    let s = summary(
        r#"<CMapData><streamingExtentsMin x="0" y="0" z="0" /><streamingExtentsMax x="1.5" y="2" z="3" /></CMapData>"#,
    );
    assert_eq!(fact(&s, "Extents"), Some("1.5 × 2 × 3 m, from 0, 0, 0 to 1.5, 2, 3"));
    let broken = summary(r#"<CMapData><entitiesExtentsMin x="a" y="0" z="0" /></CMapData>"#);
    assert_eq!(fact(&broken, "Extents"), None);
}

#[test]
fn an_archetype_file_counts_interiors_and_time_dependent_ones_and_lists_dictionaries() {
    let s = summary(TYPES);
    assert_eq!(s.title, "Archetype file · dt1_types");
    assert_eq!(fact(&s, "Archetypes"), Some("4 (1 interiors (MLO), 1 time-dependent)"));
    assert_eq!(fact(&s, "Texture dictionaries (3)"), Some("dt1_txd, dt1_parent (hash_0000BEEF), shop_txd"));
    assert_eq!(fact(&s, "Clip dictionaries (1)"), Some("shop_anims"));
    assert_eq!(fact(&s, "Composite entity types"), None);
}

#[test]
fn vehicle_ped_handling_and_weapon_lists_count_and_name_their_entries() {
    let v = summary(
        "<CVehicleModelInfo__InitDataList><InitDatas><Item><modelName>adder</modelName></Item>\
         <Item><modelName>zentorno</modelName></Item></InitDatas></CVehicleModelInfo__InitDataList>",
    );
    assert_eq!(v.title, "Vehicle metadata");
    assert_eq!(v.facts, [("Vehicles".into(), "2".into()), ("Names".into(), "adder, zentorno".into())]);
    let p = summary(
        "<CPedModelInfo__InitDataList><InitDatas><Item><Name>a_m_y_one</Name></Item></InitDatas></CPedModelInfo__InitDataList>",
    );
    assert_eq!(fact(&p, "Peds"), Some("1"));
    let h = summary(
        "<CHandlingDataMgr><HandlingData><Item type=\"CHandlingData\"><handlingName>ADDER</handlingName></Item></HandlingData></CHandlingDataMgr>",
    );
    assert_eq!((h.title.as_str(), fact(&h, "Names")), ("Handling data", Some("ADDER")));
    let w = summary(
        "<CWeaponInfoBlob><Infos><Item><Infos><Item type=\"CWeaponInfo\"><Name>WEAPON_PISTOL</Name></Item>\
         <Item type=\"CAmmoInfo\"><Name>AMMO_PISTOL</Name></Item></Infos></Item></Infos></CWeaponInfoBlob>",
    );
    assert_eq!(w.facts, [("Weapons".into(), "1".into()), ("Names".into(), "WEAPON_PISTOL".into())]);
}

#[test]
fn long_name_lists_are_cut_short() {
    let items: String = (0..20).map(|i| format!("<Item><modelName>car{i}</modelName></Item>")).collect();
    let s = summary(&format!(
        "<CVehicleModelInfo__InitDataList><InitDatas>{items}</InitDatas></CVehicleModelInfo__InitDataList>"
    ));
    let names = fact(&s, "Names").expect("names");
    assert!(names.starts_with("car0, car1, "), "{names}");
    assert!(names.ends_with("car11 and 8 more"), "{names}");
}

#[test]
fn unknown_root_types_count_structures_per_type_and_name_the_largest_lists() {
    let s = summary(
        r#"<rage__Thing><parts><Item type="Part"><v>1</v></Item><Item type="Part"><v>2</v></Item><Item type="Bolt"><v>3</v></Item></parts>
           <names><Item>a</Item><Item>b</Item></names><single><Item type="Part"><v>4</v></Item></single></rage__Thing>"#,
    );
    assert_eq!(s.title, "rage::Thing");
    assert_eq!(fact(&s, "Structures"), Some("8: 3 Part, 1 Bolt, 1 names, 1 parts, 1 rage::Thing, 1 single"));
    assert_eq!(fact(&s, "Largest lists"), Some("Parts (3), Names (2)"));
}

#[test]
fn a_large_map_is_summed_up_in_one_pass() {
    let items: String = (0..20_000)
        .map(|i| format!("<Item type=\"CEntityDef\"><archetypeName>e{i}</archetypeName><lodLevel>LODTYPES_DEPTH_HD</lodLevel></Item>"))
        .collect();
    let started = std::time::Instant::now();
    let s = summary(&format!("<CMapData><entities>{items}</entities></CMapData>"));
    assert_eq!(fact(&s, "Entities"), Some("20000 (20000 high detail)"));
    assert!(started.elapsed().as_secs() < 10);
}
