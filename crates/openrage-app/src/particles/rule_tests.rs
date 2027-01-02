use rage_formats::particles::{EffectRule, Key};

use super::*;

fn curve(v: [f32; 4]) -> Keyframes {
    Keyframes(vec![Key { time: 0.0, value: v }])
}

fn pair(a: f32, b: f32) -> Keyframes {
    curve([a, b, 0.0, 0.0])
}

fn white() -> Arc<Image> {
    Arc::new(Image { width: 1, height: 1, rgba: vec![255; 4] })
}

/// One effect with one emitter and one white sprite particle of half a metre.
fn parts(emitter: EmitterRule, extra: Vec<(u32, Keyframes)>) -> Library {
    let mut properties =
        vec![(prop::COLOUR_MIN, curve([1.0; 4])), (prop::COLOUR_MAX, curve([1.0; 4])), (prop::SIZE, curve([0.5; 4]))];
    properties.extend(extra);
    let list = EffectList {
        effects: vec![EffectRule {
            name: "Test_Fx".into(),
            events: vec![EffectEvent {
                emitter: 0,
                particle: 0,
                playback_rate: [1.0; 2],
                zoom: [1.0; 2],
                ..Default::default()
            }],
        }],
        emitters: vec![emitter],
        particles: vec![ParticleRule { texture: Some("Smoke".into()), properties, ..Default::default() }],
        ..Default::default()
    };
    let mut lib = Library::default();
    lib.textures.insert("smoke".into(), white());
    lib.lists.push(list);
    lib
}

fn steady(rate: f32, duration: f32) -> EmitterRule {
    EmitterRule {
        duration,
        spawn_rate: pair(rate, rate),
        life: pair(1.0, 1.0),
        size_scale: curve([100.0; 4]),
        ..Default::default()
    }
}

fn burst(count: f32) -> EmitterRule {
    EmitterRule { one_shot: true, duration: 0.01, spawn_rate: pair(count, count), ..steady(0.0, 0.01) }
}

fn at(start: f32, end: f32) -> Instance {
    Instance { list: 0, effect: 0, start, end, track: Vec::new(), seed: 3 }
}

fn count(lib: &Library, inst: &Instance, time: f32) -> usize {
    sprites_at(lib, std::slice::from_ref(inst), time).len()
}

#[test]
fn random_values_repeat_and_stay_in_range() {
    assert_eq!(random(1, 2, 3, 4), random(1, 2, 3, 4));
    assert_ne!(random(1, 2, 3, 4), random(1, 2, 3, 5));
    assert_ne!(random(1, 2, 3, 4), random(2, 2, 3, 4));
    assert_ne!(random(1, 2, 3, 4), random(1, 3, 3, 4));
    for k in 0..2000 {
        let r = random(7, k, k / 3, 7);
        assert!((0.0..1.0).contains(&r), "{r}");
    }
    let mean: f32 = (0..2000).map(|k| random(9, k, 0, 0)).sum::<f32>() / 2000.0;
    assert!((mean - 0.5).abs() < 0.05, "{mean}");
}

#[test]
fn a_range_picks_between_its_bounds() {
    let k = pair(2.0, 4.0);
    assert_eq!((range(&k, 0.0, 0.0), range(&k, 0.0, 0.5), range(&k, 0.0, 1.0)), (2.0, 3.0, 4.0));
    assert_eq!(range(&Keyframes::default(), 0.5, 0.5), 0.0, "a missing curve is zero");
    assert_eq!(lerp(1.0, 3.0, 0.25), 1.5);
}

#[test]
fn a_domain_places_and_turns_a_random_point() {
    assert_eq!(domain_point(None, 0.0, [1.0; 3]), [0.0; 3]);
    let domain = Domain {
        position: curve([1.0, 2.0, 3.0, 0.0]),
        size: curve([2.0, 4.0, 6.0, 0.0]),
        rotation: curve([0.0; 4]),
        ..Default::default()
    };
    assert_eq!(domain_point(Some(&domain), 0.0, [0.5; 3]), [1.0, 2.0, 3.0]);
    assert_eq!(domain_point(Some(&domain), 0.0, [1.0; 3]), [2.0, 4.0, 6.0]);
    assert_eq!(domain_point(Some(&domain), 0.0, [0.0; 3]), [0.0, 0.0, 0.0]);
    let turned = Domain { rotation: curve([0.0, 0.0, 90.0, 0.0]), ..domain };
    let p = domain_point(Some(&turned), 0.0, [1.0, 0.5, 0.5]);
    assert!((p[0] - 1.0).abs() < 1e-5 && (p[1] - 3.0).abs() < 1e-5 && (p[2] - 3.0).abs() < 1e-5, "{p:?}");
}

#[test]
fn no_angles_is_no_rotation() {
    let m = euler([0.0; 3]);
    assert!(m.iter().zip(math::IDENTITY.iter()).all(|(a, b)| (a - b).abs() < 1e-6), "{m:?}");
    let up = math::transform_dir(&euler([std::f32::consts::FRAC_PI_2, 0.0, 0.0]), [0.0, 1.0, 0.0]);
    assert!(up[1].abs() < 1e-6 && (up[2] - 1.0).abs() < 1e-6, "{up:?}");
}

#[test]
fn the_track_is_sampled_every_twentieth_of_a_second() {
    let moved = |x: f32| math::from_trs([x, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], [1.0; 3]);
    let inst = Instance { track: vec![moved(0.0), moved(1.0), moved(2.0)], ..at(10.0, 10.0) };
    assert_eq!(inst.at(10.0)[12], 0.0);
    assert_eq!(inst.at(10.06)[12], 1.0);
    assert_eq!(inst.at(10.11)[12], 2.0);
    assert_eq!(inst.at(99.0)[12], 2.0, "the last one holds");
    assert_eq!(inst.at(5.0)[12], 0.0, "before the start is the start");
    assert_eq!(at(0.0, 0.0).at(1.0), math::IDENTITY);
}

#[test]
fn an_instance_lasts_until_its_particles_are_gone() {
    let lib = parts(steady(10.0, 1.0), Vec::new());
    assert_eq!(at(5.0, 7.0).length(&lib), 4.0, "two seconds of running, a second of run, a second of life");
    assert_eq!(at(5.0, 3.0).length(&lib), 2.0, "an end before the start does not shorten it");
}

#[test]
fn a_steady_emitter_keeps_a_second_of_particles_alive() {
    let lib = parts(steady(10.0, 1.0), Vec::new());
    let inst = at(0.0, 2.0);
    assert_eq!(count(&lib, &inst, 2.55), 10);
    assert_eq!(count(&lib, &inst, 0.0), 1, "the first particle is born at the start");
    assert_eq!(count(&lib, &inst, 9.0), 0, "past the end of the effect");
}

#[test]
fn a_steady_emitter_without_a_rate_spawns_nothing() {
    let lib = parts(steady(0.0, 1.0), Vec::new());
    assert_eq!(count(&lib, &at(0.0, 2.0), 1.0), 0);
}

#[test]
fn an_emitter_keeps_at_most_four_hundred_particles() {
    let lib = parts(steady(1000.0, 1.0), Vec::new());
    assert_eq!(count(&lib, &at(0.0, 10.0), 5.0), 400);
}

#[test]
fn a_burst_spawns_its_number_in_every_run() {
    let lib = parts(burst(3.0), Vec::new());
    assert_eq!(count(&lib, &at(0.0, 0.0), 0.5), 3);
    // Three runs of 0.01 s fit into 0.02 s; those that have not run yet are not there.
    assert_eq!(count(&lib, &at(0.0, 0.02), 0.5), 9);
    assert_eq!(count(&lib, &at(0.0, 0.02), 0.005), 3);
}

#[test]
fn a_burst_is_limited_to_two_hundred_particles() {
    assert_eq!(count(&parts(burst(1000.0), Vec::new()), &at(0.0, 0.0), 0.0), 200);
    assert_eq!(count(&parts(burst(-4.0), Vec::new()), &at(0.0, 0.0), 0.0), 0);
}

#[test]
fn particles_are_the_same_every_time_and_differ_between_seeds() {
    let spread = Domain { size: curve([1.0, 1.0, 1.0, 0.0]), ..Default::default() };
    let lib = parts(EmitterRule { creation: Some(spread), ..steady(10.0, 1.0) }, Vec::new());
    let (a, b) = (at(0.0, 2.0), Instance { seed: 4, ..at(0.0, 2.0) });
    let places = |inst: &Instance| -> Vec<[f32; 3]> {
        sprites_at(&lib, std::slice::from_ref(inst), 1.55).iter().map(|s| s.position).collect()
    };
    assert_eq!(places(&a).len(), 10);
    assert_eq!(places(&a), places(&a));
    assert_ne!(places(&a), places(&b));
    assert!(places(&a).iter().all(|p| p.iter().all(|c| c.abs() <= 0.5 + 1e-6)), "inside the domain");
    assert_eq!(sprites_at(&lib, &[a.clone(), b], 1.55).len(), 20);
}

#[test]
fn particles_that_cannot_be_drawn_are_left_out() {
    let invisible = parts(burst(2.0), vec![(prop::ALPHA, pair(0.0, 0.0))]);
    assert_eq!(count(&invisible, &at(0.0, 0.0), 0.1), 0);
    let mut flat = parts(burst(2.0), Vec::new());
    flat.lists[0].particles[0].properties[2] = (prop::SIZE, curve([0.0; 4]));
    assert_eq!(count(&flat, &at(0.0, 0.0), 0.1), 0);
    let mut model = parts(burst(2.0), Vec::new());
    model.lists[0].particles[0].kind = ParticleKind::Model;
    assert_eq!(count(&model, &at(0.0, 0.0), 0.1), 0);
    let mut untextured = parts(burst(2.0), Vec::new());
    untextured.textures.clear();
    assert_eq!(count(&untextured, &at(0.0, 0.0), 0.1), 0);
    untextured.lists[0].particles[0].texture = None;
    assert_eq!(count(&untextured, &at(0.0, 0.0), 0.1), 0);
}

#[test]
fn the_particle_rule_decides_the_blend_and_the_opacity() {
    let mut lib = parts(burst(1.0), vec![(prop::ALPHA, pair(0.5, 0.5))]);
    lib.lists[0].particles[0].additive = true;
    let sprites = sprites_at(&lib, &[at(0.0, 0.0)], 0.1);
    assert!(sprites[0].additive);
    assert_eq!(sprites[0].colour, [1.0, 1.0, 1.0, 0.5]);
    assert_eq!(sprites[0].uv, [0.0, 0.0, 1.0, 1.0]);
}

#[test]
fn the_size_scale_of_the_emitter_scales_the_sprite() {
    let mut em = burst(1.0);
    em.size_scale = curve([200.0, 200.0, 0.0, 0.0]);
    let doubled = sprites_at(&parts(em.clone(), Vec::new()), &[at(0.0, 0.0)], 0.1);
    assert_eq!(doubled[0].size, [1.0, 1.0]);
    em.size_scale = curve([0.0; 4]);
    let unscaled = sprites_at(&parts(em, Vec::new()), &[at(0.0, 0.0)], 0.1);
    assert_eq!(unscaled[0].size, [0.5, 0.5], "a scale of zero is no scale");
}

#[test]
fn particles_accelerate_and_slow_down() {
    let acting = vec![
        (prop::ACCELERATION_MIN, curve([0.0, 0.0, 10.0, 0.0])),
        (prop::ACCELERATION_MAX, curve([0.0, 0.0, 10.0, 0.0])),
    ];
    let lib = parts(burst(1.0), acting);
    let up = sprites_at(&lib, &[at(0.0, 0.0)], 0.5)[0].position[2];
    assert!((1.2..1.4).contains(&up), "a little over 5 * 0.5^2 = 1.25 metres: {up}");
    let mut damped = parts(burst(1.0), Vec::new());
    damped.lists[0].emitters[0].speed = pair(1.0, 1.0);
    damped.lists[0].emitters[0].target = Some(Domain { position: curve([1.0, 0.0, 0.0, 0.0]), ..Default::default() });
    let free = sprites_at(&damped, &[at(0.0, 0.0)], 0.5)[0].position[0];
    damped.lists[0].particles[0].properties.push((prop::DAMPING_MIN, curve([10.0, 0.0, 0.0, 0.0])));
    damped.lists[0].particles[0].properties.push((prop::DAMPING_MAX, curve([10.0, 0.0, 0.0, 0.0])));
    let slowed = sprites_at(&damped, &[at(0.0, 0.0)], 0.5)[0].position[0];
    assert!((free - 0.5).abs() < 1e-4, "{free}");
    assert!((0.09..0.1).contains(&slowed), "a little under 0.1 metres: {slowed}");
    damped.lists[0].particles[0].properties.retain(|(id, _)| !matches!(*id, prop::DAMPING_MIN | prop::DAMPING_MAX));
    damped.lists[0].particles[0].properties.push((prop::DAMPING_MIN, curve([500.0, 0.0, 0.0, 0.0])));
    damped.lists[0].particles[0].properties.push((prop::DAMPING_MAX, curve([500.0, 0.0, 0.0, 0.0])));
    let held = sprites_at(&damped, &[at(0.0, 0.0)], 0.5)[0].position[0];
    assert!((0.0..slowed).contains(&held), "a strong damping holds it where it is: {held}");
}

#[test]
fn a_sheet_without_animation_shows_one_frame() {
    let rate = pair(2.0, 2.0);
    let one = Frames { start_min: 0, start_max: 0, last: 0, columns: 2, rows: 2 };
    assert_eq!(frame_uv(&one, &rate, 5.0, 0.5, 0.9, 0.0), [0.0, 0.0, 0.5, 0.5]);
    let none = Frames { start_min: 0, start_max: 0, last: 0, columns: 0, rows: 0 };
    assert_eq!(frame_uv(&none, &rate, 0.0, 0.0, 0.0, 0.0), [0.0, 0.0, 1.0, 1.0]);
    let random = Frames { start_min: 0, start_max: 3, last: 0, columns: 2, rows: 2 };
    assert_eq!(frame_uv(&random, &rate, 0.0, 0.0, 0.99, 0.0), [0.5, 0.5, 1.0, 1.0], "starts on frame 3");
    assert_eq!(frame_uv(&random, &rate, 0.0, 0.0, 0.0, 0.0), [0.0, 0.0, 0.5, 0.5]);
}

#[test]
fn an_animated_sheet_runs_to_its_last_frame() {
    let sheet = Frames { start_min: 0, start_max: 0, last: 3, columns: 2, rows: 2 };
    let uv = |age: f32, rate: Keyframes| frame_uv(&sheet, &rate, age, 0.0, 0.0, 0.0);
    assert_eq!(uv(1.0, pair(2.0, 2.0)), [0.0, 0.5, 0.5, 1.0], "frame 2 after a second at two frames a second");
    assert_eq!(uv(100.0, pair(2.0, 2.0)), [0.5, 0.5, 1.0, 1.0], "holds on the last frame");
    assert_eq!(uv(100.0, pair(-5.0, -5.0)), [0.0, 0.0, 0.5, 0.5], "a negative rate does not run backwards");
    let long = Frames { last: 10, ..sheet };
    assert_eq!(frame_uv(&long, &pair(2.0, 2.0), 100.0, 0.0, 0.0, 0.0), [0.5, 0.5, 1.0, 1.0], "not past the sheet");
}

#[test]
fn effects_are_found_with_or_without_the_fx_prefix() {
    let mut lib = parts(burst(1.0), Vec::new());
    let mut second = lib.lists[0].clone();
    second.effects[0].name = "other".into();
    lib.add(second);
    assert_eq!(lib.find("FX_test_fx"), Some((0, 0)));
    assert_eq!(lib.find("fx_OTHER"), Some((1, 0)));
    assert_eq!(lib.find("other"), Some((1, 0)));
    assert_eq!(lib.find("nothing"), None);
    assert_eq!(lib.lists.len(), 2);
    assert!(lib.texture("SMOKE").is_some());
    assert!(lib.texture("fire").is_none());
}

#[test]
fn a_rate_that_changes_spawns_as_many_as_it_says() {
    // From none to twenty a second: ten in the first second, most of them late.
    let mut em = steady(0.0, 1.0);
    em.spawn_rate.0.push(Key { time: 1.0, value: [20.0, 20.0, 0.0, 0.0] });
    let lib = parts(em, Vec::new());
    let (early, late) = (count(&lib, &at(0.0, 0.0), 0.5), count(&lib, &at(0.0, 0.0), 0.999));
    assert!((2..=4).contains(&early) && (9..=11).contains(&late), "{early} {late}");
}

#[test]
fn an_event_starts_later_and_repeats_with_its_effect() {
    let mut lib = parts(steady(10.0, 0.5), Vec::new());
    let event = &mut lib.lists[0].effects[0].events[0];
    (event.start, event.period) = (1.0, 4.0);
    lib.lists[0].emitters[0].life = pair(0.2, 0.2);
    let inst = at(0.0, 60.0);
    let alive = |t: f32| count(&lib, &inst, t) > 0;
    assert!(!alive(0.9) && alive(1.3) && !alive(2.0) && !alive(4.5) && alive(5.3));
}

#[test]
fn shapes_hold_their_points() {
    let size = [2.0, 4.0, 2.0, 0.0];
    let length = |p: [f32; 3]| p.iter().map(|c| c * c).sum::<f32>().sqrt();
    for k in 0..200 {
        let r = [0, 1, 2].map(|c| random(5, k, c, 0));
        let ball = length(shape_point(Shape::Sphere, size, [1.0; 4], r));
        assert!((0.999..2.001).contains(&ball), "{ball}");
        let [x, y, z] = shape_point(Shape::Cylinder, size, [0.0; 4], r);
        assert!(length([x, 0.0, z]) < 2.001 && y.abs() <= 2.0);
    }
}

#[test]
fn what_has_no_texture_of_its_own_is_drawn_with_the_stand_in() {
    let mut lib = parts(burst(2.0), Vec::new());
    lib.lists[0].particles[0].kind = ParticleKind::Trail;
    lib.stand_in = Some(Arc::new(Image::spot()));
    let sprites = sprites_at(&lib, &[at(0.0, 0.0)], 0.1);
    assert_eq!((sprites.len(), sprites[0].texture.width, sprites[0].uv), (2, 64, [0.0, 0.0, 1.0, 1.0]));
}

#[test]
fn a_speed_can_be_a_part_of_the_way() {
    let mut em = burst(1.0);
    (em.speed, em.speed_of_way) = (pair(0.5, 0.5), true);
    em.target = Some(Domain { position: curve([0.0, 0.0, 4.0, 0.0]), ..Default::default() });
    let lib = parts(em, Vec::new());
    let up = sprites_at(&lib, &[at(0.0, 0.0)], 0.5)[0].position[2];
    assert!((up - 1.0).abs() < 1e-4, "{up}");
}
