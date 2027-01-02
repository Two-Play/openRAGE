use super::*;

#[test]
fn the_same_values_have_the_same_names_in_every_game() {
    for (gta4, others) in [
        ("colour_min", "ptxu_Colour:m_rgbaMinKFP"),
        ("spawn_rate", "ptxEmitterRule:m_spawnRateOverTimeKFP"),
        ("spawn_per_metre", "ptxEmitterRule:m_spawnRateOverDistKFP"),
        ("life", "ptxEmitterRule:m_particleLifeKFP"),
        ("speed", "ptxEmitterRule:m_speedScalarKFP"),
        ("size_scale", "ptxEmitterRule:m_sizeScalarKFP"),
    ] {
        assert_eq!(describe(gta4), describe(others), "{gta4}");
    }
    assert!(describe("colour_max").2, "shown with its colour");
    assert!(!describe("life").2);
}

#[test]
fn values_without_a_known_name_are_named_after_the_property() {
    assert_eq!(describe("ptxu_Size:m_tblrScalarKFP").0, "Size — tblr scalar");
    assert_eq!(describe("start_position").0, "start position");
    assert_eq!(describe("ptxu_Colour:6dfba680").0, "Unnamed value (6dfba680)", "only its hash is known");
}

#[test]
fn numbers_take_a_comma_and_nothing_endless() {
    assert_eq!(number(" 1,5 "), Ok(1.5));
    assert!(number("inf").is_err());
    assert!(number("much").is_err());
}
