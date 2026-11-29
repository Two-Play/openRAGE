use std::cell::Cell;

use super::super::explain::*;

/// Knows `0x00000001` = `tree`, `0xABCDEF01` = `lodDist`, `0x0000BEEF` = `big_rock`.
fn names(hash: u32) -> Option<String> {
    match hash {
        1 => Some("tree".into()),
        0xABCD_EF01 => Some("lodDist".into()),
        0xBEEF => Some("big_rock".into()),
        _ => None,
    }
}

fn entity() -> Context<'static> {
    Context { tag: "Item", ty: Some("CEntityDef") }
}

#[test]
fn a_hash_needs_eight_hex_digits_after_the_prefix() {
    assert_eq!(hash_of("hash_0000BEEF"), Some(0xBEEF));
    assert_eq!(hash_of("hash_beef"), None);
    assert_eq!(hash_of("hash_0000BEEFF"), None);
    assert_eq!(hash_of("hash_ZZZZZZZZ"), None);
    assert_eq!(hash_of("0000BEEF"), None);
}

#[test]
fn hashes_in_a_label_get_their_name_in_front_and_unknown_ones_stay() {
    assert_eq!(resolve_text("CEntityDef #1 · hash_0000BEEF", &names), "CEntityDef #1 · big_rock (hash_0000BEEF)");
    assert_eq!(resolve_text("hash_00000001 and hash_12345678", &names), "tree (hash_00000001) and hash_12345678");
    assert_eq!(resolve_text("hash_0000BEEFX", &names), "hash_0000BEEFX");
    assert_eq!(resolve_text("hash_", &names), "hash_");
    assert_eq!(resolve_text("no hashes", &names), "no hashes");
}

#[test]
fn text_without_hashes_is_not_looked_up() {
    let calls = Cell::new(0);
    let counting = |_: u32| {
        calls.set(calls.get() + 1);
        None
    };
    resolve_text("CEntityDef #1 · prop_tree", &counting);
    assert_eq!(calls.get(), 0);
}

#[test]
fn a_resolved_value_keeps_its_hash_in_the_note() {
    let f = explain(entity(), "archetypeName", "Archetype name", "hash_0000BEEF", &names);
    assert_eq!(f.value, "big_rock");
    assert_eq!(f.note, "name of hash_0000BEEF · model");
    assert_eq!(f.link, Some(Link { kind: LinkKind::Model, name: "big_rock".into() }));
}

#[test]
fn an_unknown_hash_stays_and_is_searched_for_as_a_hash() {
    let f = explain(entity(), "archetypeName", "Archetype name", "hash_12345678", &names);
    assert_eq!(f.value, "hash_12345678");
    assert_eq!(f.link.map(|l| l.name), Some("0x12345678".to_owned()));
}

#[test]
fn a_field_named_by_a_hash_gets_its_readable_name() {
    let f = explain(entity(), "hash_ABCDEF01", "hash_ABCDEF01", "100", &names);
    assert_eq!(f.key, "Lod dist");
    assert_eq!(f.note, "field hash_ABCDEF01 · metres");
}

#[test]
fn numeric_flags_list_their_bits_in_hex() {
    let f = explain(entity(), "flags", "Flags", "1572864  (0x180000)", &names);
    assert_eq!(f.value, "1572864  (0x180000)");
    assert_eq!(f.note, "bits 0x80000 + 0x100000 (no names for them in this file)");
    assert_eq!(flags("flags", "16").map(|f| f.1), Some("bit 0x10 (no names for it in this file)".to_owned()));
    assert_eq!(flags("contentFlags", "0").map(|f| f.1), Some("no flags set".to_owned()));
    assert_eq!(flags("flags", "-1").map(|f| f.1.matches(" + ").count()), Some(31));
}

#[test]
fn flags_the_converter_named_are_shown_one_per_line() {
    let f = explain(entity(), "flags", "Flags", "FLAG_A, FLAG_B, FLAG_C", &names);
    assert_eq!(f.value, "FLAG_A\nFLAG_B\nFLAG_C");
    assert_eq!(f.note, "3 flags set");
    assert_eq!(flags("Flags", "ONLY_ONE").map(|f| f.1), Some("1 flag set".to_owned()));
    assert_eq!(flags("Flags", "—"), None);
    assert_eq!(flags("Flags", "a (b)"), None);
    assert_eq!(flags("name", "16"), None);
}

#[test]
fn units_come_only_from_names_that_make_them_certain() {
    assert_eq!(unit("lodDist", "150"), Some("metres"));
    assert_eq!(unit("position", "1, 2.5, -3"), Some("x, y, z in metres"));
    assert_eq!(unit("rotation", "0, 0, 0, 1"), Some("quaternion x, y, z, w"));
    assert_eq!(unit("rotation", "0, 0, 1"), None);
    assert_eq!(unit("position", "1, 2"), None);
    assert_eq!(unit("fadeTimeMs", "200"), Some("milliseconds"));
    assert_eq!(unit("Ms", "200"), None);
    assert_eq!(unit("durationInSeconds", "2"), Some("seconds"));
    assert_eq!(unit("lodDist", "far"), None);
    assert_eq!(unit("mass", "1200"), None);
    let f = explain(entity(), "lodDist", "Lod dist", "150", &names);
    assert_eq!(f.note, "metres");
}

#[test]
fn links_are_known_by_field_name_and_where_the_field_is() {
    let archetype = Context { tag: "Item", ty: Some("CBaseArchetypeDef") };
    let list = Context { tag: "physicsDictionaries", ty: None };
    let map = Context { tag: "CMapData", ty: None };
    assert_eq!(link_kind(entity(), "archetypeName"), Some(LinkKind::Model));
    assert_eq!(link_kind(archetype, "name"), Some(LinkKind::Model));
    assert_eq!(link_kind(entity(), "name"), None);
    assert_eq!(link_kind(archetype, "textureDictionary"), Some(LinkKind::TextureDictionary));
    assert_eq!(link_kind(archetype, "clipDictionary"), Some(LinkKind::ClipDictionary));
    assert_eq!(link_kind(archetype, "drawableDictionary"), Some(LinkKind::DrawableDictionary));
    assert_eq!(link_kind(archetype, "physicsDictionary"), Some(LinkKind::PhysicsDictionary));
    assert_eq!(link_kind(list, "Item"), Some(LinkKind::PhysicsDictionary));
    assert_eq!(link_kind(map, "parent"), Some(LinkKind::Map));
    assert_eq!(link_kind(entity(), "parent"), None);
    assert_eq!(link_kind(Context { tag: "Item", ty: None }, "txdName"), Some(LinkKind::TextureDictionary));
    assert_eq!(link_kind(Context::default(), "audioNameHash"), Some(LinkKind::Audio));
    assert_eq!(link_kind(Context::default(), "lodDist"), None);
}

#[test]
fn every_kind_but_sounds_has_file_extensions_and_a_label() {
    for kind in [
        LinkKind::Model,
        LinkKind::TextureDictionary,
        LinkKind::ClipDictionary,
        LinkKind::DrawableDictionary,
        LinkKind::PhysicsDictionary,
        LinkKind::Map,
        LinkKind::Archetypes,
    ] {
        assert!(kind.extensions().iter().all(|e| e.starts_with('.')), "{kind:?}");
        assert!(!kind.extensions().is_empty() && !kind.label().is_empty());
    }
    assert!(LinkKind::Audio.extensions().is_empty());
    assert_eq!(LinkKind::Map.extensions(), [".ymap", ".#map"]);
}

#[test]
fn empty_values_and_sentences_are_not_links() {
    for v in ["", "—", "two words"] {
        assert_eq!(explain(entity(), "archetypeName", "Archetype name", v, &names).link, None, "{v}");
    }
}

#[test]
fn a_plain_field_has_no_note() {
    let f = explain(entity(), "guid", "Guid", "12", &names);
    assert_eq!(f, Field { key: "Guid".into(), value: "12".into(), note: String::new(), link: None });
}

#[test]
fn the_matcher_finds_text_and_the_hash_of_a_name() {
    let m = Matcher::new("  Prop_Tree ");
    assert!(m.matches("a PROP_TREE b"));
    let hash = format!("hash_{:08X}", rage_core::hash::joaat("prop_tree"));
    assert!(m.matches(&hash));
    assert!(!m.matches("other"));
    assert!(Matcher::new(" ").is_empty());
    assert!(!Matcher::new("two words").matches("hash_00000000"));
}
