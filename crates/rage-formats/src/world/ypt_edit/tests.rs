use super::copy::fix_mod;
use super::keys::*;
use super::*;

use crate::world::ypt_model::tests::sample as sample_file;

fn edited() -> (Ypt, Resource) {
    let res = sample_file();
    (Ypt::new(&res).unwrap(), res)
}

#[test]
fn without_edits_the_pages_are_unchanged_but_padded() {
    let (y, res) = edited();
    let out = y.to_resource();
    assert_eq!(&out.system[..res.system.len()], &res.system[..]);
    assert!(
        out.system.len() % 0x1000 == 0
            && out.graphics.len() % 0x1000 == 0
            && out.system[res.system.len()..].iter().all(|&b| b == 0)
    );
}

#[test]
fn the_page_counts_follow_the_new_segments() {
    let (mut y, _) = edited();
    y.put_ptr(8, 0x1800);
    y.put(0x1808, &[2, 2]);
    assert_eq!(y.to_resource().system[0x1808..0x180A], [1, 0]);
    y.p = vec![0; 0x10001];
    let out = y.to_resource();
    assert_eq!((out.graphics.len(), &out.system[0x1808..0x180A]), (0x20000, &[1, 1][..]));
}

#[test]
fn a_colour_edit_changes_only_the_key_values() {
    let (mut y, res) = edited();
    let rule = y.find(Kind::Particles, "part").unwrap();
    let n = y.edit_keys(Kind::Particles, rule, &KeyEdit::parse("ptxu_Colour:m_rgbaMinKFP*=0,2,1,1").unwrap()).unwrap();
    assert_eq!(n, 2);
    let model = ypt_model::parse(&y.to_resource()).unwrap();
    let keys = &model.particles[0].behaviours[0].keyframes[0].keys;
    assert_eq!(keys[0].value, [0.0, 1.0, 0.25, 1.0]);
    assert_eq!(keys[1].value, [0.0, 1.0, 1.0, 1.0]);
    let out = y.to_resource();
    let changed: Vec<usize> = (0..res.system.len()).filter(|&i| out.system[i] != res.system[i]).collect();
    assert!(changed.iter().all(|&i| (0x1100..0x1140).contains(&i)), "{changed:x?}");
}

#[test]
fn a_longer_list_is_appended_and_the_property_follows_it() {
    let (mut y, res) = edited();
    let rule = y.find(Kind::Emitters, "emit").unwrap();
    let e = KeyEdit::parse("ptxEmitterRule:m_spawnRateOverTimeKFP=0:1,1;0.5:2,2;1:3,3").unwrap();
    assert_eq!(y.edit_keys(Kind::Emitters, rule, &e).unwrap(), 3);
    let model = ypt_model::parse(&y.to_resource()).unwrap();
    let list = &model.emitters[0].keyframes[0];
    assert_eq!(list.keys.len(), 3);
    assert_eq!(list.keys[1], Key { time: 0.5, value: [2.0, 2.0, 0.0, 0.0] });
    assert!(list.keys_ptr >= BASE + res.system.len() as u64, "new keys go to the end");
}

#[test]
fn a_rename_keeps_the_dictionary_sorted_and_findable() {
    let (mut y, _) = edited();
    let (s, h) = y.rename("emit", "emix").unwrap();
    assert_eq!((s, h), (1, 1));
    assert!(y.find(Kind::Emitters, "emix").is_ok() && y.find(Kind::Emitters, "emit").is_err());
    assert!(y.rename("emix", "much_longer").is_err());
}

#[test]
fn half_floats_round_trip_the_values_the_game_uses() {
    for v in [0.0f32, 1.0, 0.5, 0.25, 3.0, -2.0, 100.0, 0.001] {
        let back = f16_to_f32(f32_to_f16(v));
        assert!((back - v).abs() <= v.abs() * 0.001 + 1e-6, "{v} -> {back}");
    }
}

#[test]
fn key_edits_parse_values_curves_and_multipliers() {
    let e = KeyEdit::parse("ptxu_Size:m_whdMinKFP=3,3,3,0").unwrap();
    assert_eq!((e.property.as_str(), e.index, e.mul, e.keys.len()), ("ptxu_Size:m_whdMinKFP", None, false, 1));
    let e = KeyEdit::parse("a:m_bKFP#2*=1,1,-1,1").unwrap();
    assert_eq!((e.index, e.mul), (Some(2), true));
    let e = KeyEdit::parse("a:m_bKFP=0:1,0,0,1;0.5:0,1,0,1;1:0,0,1,1").unwrap();
    assert_eq!(e.keys.len(), 3);
    assert!(KeyEdit::parse("a:m_bKFP=1:1;0:1").is_err());
    assert!(KeyEdit::parse("a:m_bKFP=1,2,3,4,5").is_err());
    assert!(KeyEdit::parse("nothing").is_err());
}

#[test]
fn a_curve_is_sampled_between_its_keys() {
    let keys = [Key { time: 0.0, value: [0.0; 4] }, Key { time: 1.0, value: [1.0, 2.0, 0.0, 0.0] }];
    assert_eq!(sample(&keys, 0.5), vec![0.5, 1.0, 0.0, 0.0]);
    assert_eq!(sample(&keys, 2.0), vec![1.0, 2.0, 0.0, 0.0]);
}

#[test]
fn a_copy_keeps_the_alignment_of_the_original() {
    // original at 0x1008 (8 mod 16), copies start at 0x2000: position 8 keeps 8 mod 16
    assert_eq!(fix_mod(0, 0x1008, 0x2000), 8);
    assert_eq!(fix_mod(8, 0x1008, 0x2000), 8);
    assert_eq!(fix_mod(9, 0x1008, 0x2000), 24);
}
