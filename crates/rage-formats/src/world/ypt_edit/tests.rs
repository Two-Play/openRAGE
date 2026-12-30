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

/// The keys of the first list of the first particle rule, as bytes.
fn colour_key_bytes(y: &Ypt, count: usize) -> Vec<u8> {
    let out = y.to_resource();
    let at = (ypt_model::parse(&out).unwrap().particles[0].behaviours[0].keyframes[0].keys_ptr - BASE) as usize;
    out.system[at..at + 32 * count].to_vec()
}

#[test]
fn a_key_holds_the_inverse_of_the_step_from_the_previous_one() {
    let (mut y, _) = edited();
    let rule = y.find(Kind::Particles, "part").unwrap();
    let e = KeyEdit::parse("ptxu_Colour:m_rgbaMinKFP=0:1;0.5:1;0.5:0;0.75:0").unwrap();
    assert_eq!(y.edit_keys(Kind::Particles, rule, &e).unwrap(), 4);
    let inverses: Vec<f32> =
        colour_key_bytes(&y, 4).chunks(32).map(|k| f32::from_le_bytes(k[4..8].try_into().unwrap())).collect();
    assert_eq!(inverses, [0.0, 2.0, 0.0, 4.0]);
}

#[test]
fn applying_the_keys_a_file_has_leaves_their_bytes_alone() {
    let (mut y, _) = edited();
    let rule = y.find(Kind::Particles, "part").unwrap();
    let spec = "ptxu_Colour:m_rgbaMinKFP=0:1,0,0,1;0.4:0,1,0,1;0.4:0,0,1,1;1:1,1,1,1";
    y.edit_keys(Kind::Particles, rule, &KeyEdit::parse(spec).unwrap()).unwrap();
    // the game's own files round a step a little differently: that has to survive too
    let out = y.to_resource();
    let at = (ypt_model::parse(&out).unwrap().particles[0].behaviours[0].keyframes[0].keys_ptr - BASE) as usize;
    let step = f32::from_bits((1.0f32 / 0.4).to_bits() + 3);
    y.put(at + 32 + 4, &step.to_le_bytes());
    let before = colour_key_bytes(&y, 4);
    let keys = ypt_model::parse(&y.to_resource()).unwrap().particles[0].behaviours[0].keyframes[0].keys.clone();
    let text: Vec<String> = keys
        .iter()
        .map(|k| format!("{}:{}", k.time, k.value.iter().map(f32::to_string).collect::<Vec<_>>().join(",")))
        .collect();
    let again = KeyEdit::parse(&format!("ptxu_Colour:m_rgbaMinKFP={}", text.join(";"))).unwrap();
    y.edit_keys(Kind::Particles, rule, &again).unwrap();
    assert_eq!(colour_key_bytes(&y, 4), before);
}

#[test]
fn values_that_are_not_finite_are_refused() {
    for spec in ["a:m_bKFP=NaN", "a:m_bKFP=1,inf", "a:m_bKFP*=-inf", "a:m_bKFP=0:1;1:1e39", "a:m_bKFP=NaN:1"] {
        assert!(KeyEdit::parse(spec).is_err(), "{spec}");
    }
}

#[test]
fn the_baked_curve_fills_missing_values_as_the_key_list_does() {
    let (_, res) = edited();
    let list = ypt_model::parse(&res).unwrap().particles[0].behaviours[0].keyframes[0].clone();
    let edit = KeyEdit::parse("ptxu_Colour:m_rgbaMinKFP=0:1,0.5,0.25,1;1:0.5").unwrap();
    let new = edit.keys_for(&list);
    let (baked, given) = edit.baked_keys(&new);
    assert_eq!(given, 4);
    assert_eq!(sample(&baked, 1.0), new[1].value.to_vec());
}

#[test]
fn a_copy_keeps_the_alignment_of_the_original() {
    // original at 0x1008 (8 mod 16), copies start at 0x2000: position 8 keeps 8 mod 16
    assert_eq!(fix_mod(0, 0x1008, 0x2000), 8);
    assert_eq!(fix_mod(8, 0x1008, 0x2000), 8);
    assert_eq!(fix_mod(9, 0x1008, 0x2000), 24);
}

/// The sample with a second reference to every dictionary and rule, as the game's files have: without it the whole
/// synthetic file counts as one block.
fn separate_blocks() -> Ypt {
    let mut res = sample_file();
    for (i, to) in [0x100u64, 0x200, 0x300, 0x400, 0x600, 0x800].into_iter().enumerate() {
        let at = 0x1F80 + 8 * i;
        res.system[at..at + 8].copy_from_slice(&(0x5000_0000 + to).to_le_bytes());
    }
    Ypt::new(&res).unwrap()
}

#[test]
fn copies_are_independent_and_an_effect_can_point_at_them() {
    let mut y = separate_blocks();
    y.clone_rule(Kind::Emitters, "emit", "emit2").unwrap();
    y.clone_rule(Kind::Particles, "part", "part2").unwrap();
    y.clone_effect("fx", "fx2", &[(0, Some("emit2".into()), Some("part2".into()))]).unwrap();
    let copy = y.find(Kind::Particles, "part2").unwrap();
    let edit = KeyEdit::parse("ptxu_Colour:m_rgbaMinKFP=0:0;0.5:0").unwrap();
    y.edit_keys(Kind::Particles, copy, &edit).unwrap();

    let model = ypt_model::parse(&y.to_resource()).unwrap();
    let red = |name: &str| {
        let particle = model.particles.iter().find(|p| p.name == name).unwrap();
        particle.behaviours[0].keyframes[0].keys[0].value[0]
    };
    assert_eq!((red("part"), red("part2")), (1.0, 0.0));
    for (effect, emitter, particle) in [("fx", "emit", "part"), ("fx2", "emit2", "part2")] {
        let event = &model.effects.iter().find(|e| e.name == effect).unwrap().events[0];
        assert_eq!(model.emitters[event.emitter.unwrap()].name, emitter);
        assert_eq!(model.particles[event.particle.unwrap()].name, particle);
    }
}

#[test]
fn a_copy_cannot_take_the_name_of_another_rule() {
    let mut y = separate_blocks();
    y.clone_rule(Kind::Particles, "part", "part2").unwrap();
    let rules = y.rules(Kind::Particles).unwrap();
    for name in ["part2", "part"] {
        assert!(y.clone_rule(Kind::Particles, "part", name).is_err(), "{name}");
    }
    assert!(y.clone_effect("fx", "fx", &[]).is_err());
    assert_eq!(y.rules(Kind::Particles).unwrap(), rules);
}

#[test]
fn another_rule_for_one_event_leaves_its_neighbour_alone() {
    let mut res = sample_file();
    // A second event right behind the first (0x500, 0x90 bytes), with the same rules.
    let pointer = |to: u64| (0x5000_0000 + to).to_le_bytes();
    for (at, to) in [(0x488, 0x590), (0x5E0, 0x600), (0x5E8, 0x800)] {
        res.system[at..at + 8].copy_from_slice(&pointer(to));
    }
    res.system[0x440..0x444].copy_from_slice(&[2, 0, 2, 0]);
    for (i, to) in [0x100u64, 0x200, 0x300, 0x400, 0x600, 0x800].into_iter().enumerate() {
        let at = 0x1F80 + 8 * i;
        res.system[at..at + 8].copy_from_slice(&pointer(to));
    }
    let mut y = Ypt::new(&res).unwrap();
    y.clone_rule(Kind::Emitters, "emit", "emit2").unwrap();
    y.clone_rule(Kind::Particles, "part", "part2").unwrap();
    y.clone_effect("fx", "fx2", &[(0, Some("emit2".into()), Some("part2".into()))]).unwrap();
    let model = ypt_model::parse(&y.to_resource()).unwrap();
    let rules = |effect: &str| -> Vec<(String, String)> {
        let events = &model.effects.iter().find(|e| e.name == effect).unwrap().events;
        let names = |e: &ypt_model::Event| {
            (model.emitters[e.emitter.unwrap()].name.clone(), model.particles[e.particle.unwrap()].name.clone())
        };
        events.iter().map(names).collect()
    };
    let pair = |e: &str, p: &str| (e.to_owned(), p.to_owned());
    assert_eq!(rules("fx"), [pair("emit", "part"), pair("emit", "part")]);
    assert_eq!(rules("fx2"), [pair("emit2", "part2"), pair("emit", "part")]);
}

#[test]
fn what_a_member_nothing_points_to_leads_to_is_copied_too() {
    let mut y = separate_blocks();
    // A member of the emitter that only points at itself, so the root does not lead to it, and a list only it has.
    // The list is right behind the particle's block, which therefore ends there.
    y.put_ptr(0x698, 0x690);
    y.put_ptr(0x6A0, 0xE00);
    y.put(0xE00, &7.5f32.to_le_bytes());
    y.refresh();
    assert_eq!(y.block(0xE00).0, 0xE00);
    let copy = y.clone_rule(Kind::Emitters, "emit", "emit2").unwrap();
    let list = y.ptr_at(copy + 0xA0).unwrap();
    assert_ne!(list, 0xE00);
    assert_eq!(y.u32(list), 7.5f32.to_bits());
}

#[test]
fn a_pointer_into_a_rule_does_not_cut_it_short() {
    let mut y = separate_blocks();
    // As the copy of a neighbour has them: something outside of the emitter points at a property in it.
    y.put_ptr(0x1FC0, 0x640);
    y.refresh();
    let copy = y.clone_rule(Kind::Emitters, "emit", "emit2").unwrap();
    let rate = joaat("ptxEmitterRule:m_spawnRateOverTimeKFP");
    assert_eq!(y.u32(copy + 0x40), rate);
    let model = ypt_model::parse(&y.to_resource()).unwrap();
    let keys = |name: &str| {
        let emitter = model.emitters.iter().find(|e| e.name == name).unwrap();
        emitter.keyframes.iter().map(|k| k.keys.iter().map(|k| k.value).collect::<Vec<_>>()).collect::<Vec<_>>()
    };
    assert_eq!(keys("emit2"), keys("emit"));
}

#[test]
fn a_pointer_into_a_domain_does_not_cut_it_short() {
    let mut y = separate_blocks();
    // The emitter's creation domain, with its rotation at 0x40, and a pointer from outside to that property.
    y.put_ptr(0x630, 0xE00);
    y.put(0xE40, &7u32.to_le_bytes());
    y.put_ptr(0x1FC0, 0xE38);
    y.refresh();
    let copy = y.clone_rule(Kind::Emitters, "emit", "emit2").unwrap();
    let domain = y.ptr_at(copy + 0x30).unwrap();
    assert_ne!(domain, 0xE00);
    assert_eq!(y.u32(domain + 0x40), 7);
}
