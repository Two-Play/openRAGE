use rage_resource::builder::{BlockId as Id, Builder, Segment};

use super::super::super::clip::stored::stored_channels;
use super::super::block::{CACHED_QUATERNION, assemble, canonical, normalize};
use super::*;

const LIMIT: usize = 16;

fn track(bone: u16, format: u8, track: u8) -> BoneTrack {
    BoneTrack { bone, format, track, ..Default::default() }
}

/// A turning and a moving bone, a mover and a float that stays.
fn animation(name: &str, frames: usize) -> NewAnimation {
    let at = |f: usize| f as f32 / frames as f32;
    let values = vec![
        (0..frames).map(|f| canonical([at(f), 0.2, 0.0, 0.9])).collect(),
        (0..frames).map(|f| [at(f), 2.0, -at(f), 0.0]).collect(),
        (0..frames).map(|f| [at(f) * 5.0, 0.0, 0.0, 0.0]).collect(),
        vec![[0.5, 0.0, 0.0, 0.0]; frames],
    ];
    let tracks = vec![track(10, 1, 1), track(10, 0, 0), track(0, 0, 5), track(20, 2, 33)];
    NewAnimation { name: name.into(), duration: 1.5, tracks, values, single: Vec::new() }
}

/// An animation with its blocks; gives its address in the builder.
fn add_animation(b: &mut Builder, a: &NewAnimation) -> Id {
    let frames = a.values[0].len();
    let mut head = vec![0u8; 0x60];
    head[0x14..0x16].copy_from_slice(&(frames as u16).to_le_bytes());
    head[0x16..0x18].copy_from_slice(&(LIMIT as u16).to_le_bytes());
    head[0x18..0x1C].copy_from_slice(&a.duration.to_le_bytes());
    let spans = spans(frames, LIMIT);
    head[0x48] = spans.len() as u8;
    head[0x4A] = spans.len() as u8;
    head[0x58] = a.tracks.len() as u8;
    let words = a.tracks.iter().flat_map(|t| [t.bone as u8, (t.bone >> 8) as u8, t.format, t.track]).collect();
    let (head, tracks) = (b.add(Segment::System, head), b.add(Segment::System, words));
    let list = b.add(Segment::System, vec![0; spans.len() * 8]);
    b.pointer(head, 0x40, list, 0);
    b.pointer(head, 0x50, tracks, 0);
    for (i, (start, len)) in spans.into_iter().enumerate() {
        let values: Vec<_> = a.values.iter().map(|v| v[start..start + len].to_vec()).collect();
        let id = BlockId { hash: 7, unknown: 0, kinds: 0xFF };
        let block = b.add(Segment::System, encode_block(&a.tracks, &values, &[], len, &id, KINDS_GTA5).unwrap());
        b.pointer(list, i * 8, block, 0);
    }
    head
}

/// A map with one bucket: its entries (hash and object) in a chain.
fn add_map(b: &mut Builder, from: Id, at: usize, entries: &[(u32, Id)]) {
    let bucket = b.add(Segment::System, vec![0; 8]);
    b.pointer(from, at, bucket, 0);
    let mut last = (bucket, 0);
    for (hash, object) in entries {
        let mut data = vec![0u8; 0x18];
        data[..4].copy_from_slice(&hash.to_le_bytes());
        let entry = b.add(Segment::System, data);
        b.pointer(entry, 8, *object, 0);
        b.pointer(last.0, last.1, entry, 0);
        last = (entry, 0x10);
    }
    b.data_mut(from)[at + 8] = 1;
}

fn add_clip(b: &mut Builder, kind: u8, name: &str) -> Id {
    let mut clip = vec![0u8; 0x70];
    clip[0x10] = kind;
    let clip = b.add(Segment::System, clip);
    let name = b.add(Segment::System, format!("pack:/{name}.clip\0").into_bytes());
    b.pointer(clip, 0x18, name, 0);
    clip
}

fn timing(values: [f32; 3]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// A dictionary with two animations, a clip of the first and a clip of both, and its page flags.
fn dictionary() -> (Resource, (u32, u32)) {
    let mut b = Builder::new();
    let root = b.add(Segment::System, vec![0; 0x40]);
    b.add_pages_info(root, 8);
    let map = b.add(Segment::System, vec![0; 0x30]);
    b.pointer(root, 0x18, map, 0);
    let (one, two) = (add_animation(&mut b, &animation("", 40)), add_animation(&mut b, &animation("", 10)));
    add_map(&mut b, map, 0x18, &[(1, one), (2, two)]);

    let single = add_clip(&mut b, 1, "wave");
    b.pointer(single, 0x50, one, 0);
    b.data_mut(single)[0x58..0x64].copy_from_slice(&timing([0.0, 1.5, 1.0]));
    let both = add_clip(&mut b, 2, "both");
    let mut list = [timing([0.0, 1.5, 1.0]), vec![0; 12], timing([0.5, 1.5, 2.0]), vec![0; 12]].concat();
    list.resize(0x30, 0);
    let list = b.add(Segment::System, list);
    b.pointer(both, 0x50, list, 0);
    b.pointer(list, 0x10, one, 0);
    b.pointer(list, 0x28, two, 0);
    b.data_mut(both)[0x58] = 2;
    b.data_mut(both)[0x60..0x64].copy_from_slice(&1.5f32.to_le_bytes());
    add_map(&mut b, root, 0x28, &[(3, single), (4, both)]);
    read(&b.build(VERSION).unwrap())
}

fn read(file: &[u8]) -> (Resource, (u32, u32)) {
    let flag = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().unwrap());
    (Resource::from_rsc7(file).unwrap(), (flag(8), flag(12)))
}

#[test]
fn its_own_xml_changes_nothing() {
    let (res, flags) = dictionary();
    let xml = to_xml(&res).unwrap();
    assert!(
        xml.contains("<Name>pack:/hash_00000001.anim</Name>") && xml.contains("<Name>pack:/wave.clip</Name>"),
        "{xml}"
    );
    assert!(write(&res, flags, &parse_xml(&xml).unwrap()).unwrap().is_none());
    let checked = check(&res, flags).unwrap();
    assert_eq!((checked.animations, checked.all), (2, true));
}

#[test]
fn an_animation_takes_more_frames_and_the_other_stays() {
    let (res, flags) = dictionary();
    let new = animation("hash_00000002", 100);
    let edit = Edit { animations: vec![new.clone()], ..Default::default() };
    let (back, _) = read(&write(&res, flags, &edit).unwrap().unwrap());
    let (before, after) = (animations(&res).unwrap(), animations(&back).unwrap());
    assert_eq!(difference(&new, &read_animation(&back, after[1].at).unwrap()), None);
    assert_eq!(read_animation(&back, after[1].at).unwrap().block_frames(), [17, 17, 17, 17, 17, 17, 4]);
    assert!(is_unchanged(&frames(&res, &before[0]).unwrap(), &frames(&back, &after[0]).unwrap()));
    // And again with fewer, in the list that is there.
    let short = animation("hash_00000001", 5);
    let edit = Edit { animations: vec![short.clone()], ..Default::default() };
    let (res, flags) = read(&write(&res, flags, &edit).unwrap().unwrap());
    assert_eq!(difference(&short, &read_animation(&res, before[0].at).unwrap()), None);
    let checked = check(&res, flags).unwrap();
    assert_eq!((checked.animations, checked.all), (2, true));
}

#[test]
fn the_mover_rotation_names_its_derived_component_too() {
    let turning = vec![(0..4).map(|f| canonical([f as f32 * 0.1, 0.0, 0.0, 1.0])).collect::<Vec<_>>()];
    let id = BlockId { hash: 7, unknown: 0, kinds: 0xFF };
    let tracks = [track(0, 1, super::super::block::MOVER_ROTATION)];
    let block = encode_block(&tracks, &turning, &[], 4, &id, KINDS_GTA5).unwrap();
    assert_eq!(block[0x1F], 4, "three floats and the derived one");
    let half = |at: usize| u16::from_le_bytes([block[at], block[at + 1]]);
    let last = block.len() - 6;
    assert_eq!(block[last..last + 2], [7, 3]);
    // Behind all parameters and all bits of a frame.
    assert_eq!(half(last + 2) * 4, half(0x0C));
    assert_eq!(half(last + 4), half(0x1C));
}

#[test]
fn a_last_frame_does_not_get_a_block_of_its_own() {
    assert_eq!(spans(33, 16), [(0, 17), (16, 17)]);
    assert_eq!(spans(34, 16), [(0, 17), (16, 17), (32, 2)]);
    assert_eq!((spans(1, 16), spans(20, 0)), (vec![(0, 1)], vec![(0, 20)]));
}

#[test]
fn the_timing_of_clips_is_written_in_place() {
    let (res, flags) = dictionary();
    let xml = to_xml(&res).unwrap();
    let edit = parse_xml(&xml.replace("<StartTime value=\"0.5\" />", "<StartTime value=\"0.75\" />")).unwrap();
    let (back, new_flags) = read(&write(&res, flags, &edit).unwrap().unwrap());
    assert_eq!(new_flags, flags);
    let differing = res.system.iter().zip(&back.system).filter(|(a, b)| a != b).count();
    assert!((1..=4).contains(&differing), "one number: {differing}");
    let both = parse_ycd(&back).unwrap().clips.into_iter().find(|c| c.name == "both").unwrap();
    assert_eq!(both.parts[1].start, 0.75);
}

#[test]
fn what_does_not_fit_the_file_is_refused() {
    let (res, flags) = dictionary();
    let refused = |xml: &str| write(&res, flags, &parse_xml(xml).unwrap()).unwrap_err().to_string();
    let xml = to_xml(&res).unwrap();
    assert!(refused(&xml.replace("wave.clip", "other.clip")).contains("no clip named other"));
    assert!(refused(&xml.replace("hash_00000002", "hash_00000005")).contains("hash_00000005"));
    assert!(refused(&xml.replacen("<TrackId value=\"33\" />", "<TrackId value=\"34\" />", 1)).contains("tracks"));
    assert!(parse_xml("<RDR2ClipDictionary />").is_err());
}

#[test]
fn values_that_would_be_stored_differently_are_refused() {
    let (res, flags) = dictionary();
    let refused = |change: fn(&mut NewAnimation)| {
        let mut edit = parse_xml(&to_xml(&res).unwrap()).unwrap();
        change(&mut edit.animations[0]);
        write(&res, flags, &edit).unwrap_err().to_string()
    };
    assert!(refused(|a| a.values[0][1][0] = 0.9).contains("must add up to 1"));
    assert!(refused(|a| a.values[1][1][0] += 1e-7).contains("smaller than the steps"));
}

/// The first animation after `change`, through the XML, with the page flags of the written file.
fn edited(res: &Resource, flags: (u32, u32), change: impl Fn(&mut NewAnimation)) -> Resource {
    let mut edit = parse_xml(&to_xml(res).unwrap()).unwrap();
    change(&mut edit.animations[0]);
    read(&write(res, flags, &edit).unwrap().unwrap()).0
}

/// The frames of the first animation and the addresses of its blocks.
fn first(res: &Resource) -> (NewAnimation, Vec<u64>) {
    let target = &animations(res).unwrap()[0];
    let (list, count) = (res.u64(target.at + 0x40).unwrap(), u64::from(res.u16(target.at + 0x48).unwrap()));
    (frames(res, target).unwrap(), (0..count).map(|i| res.u64(list + i * 8).unwrap()).collect())
}

/// The tracks and frames whose values differ, whatever the difference.
fn differing(a: &NewAnimation, b: &NewAnimation) -> Vec<(usize, usize)> {
    let bits = |v: &[f32; 4]| v.map(f32::to_bits);
    let places = (0..a.values.len()).flat_map(|k| (0..a.values[k].len()).map(move |f| (k, f)));
    places.filter(|&(k, f)| bits(&a.values[k][f]) != bits(&b.values[k][f])).collect()
}

#[test]
fn a_changed_value_leaves_all_others_as_they_are() {
    let (res, flags) = dictionary();
    let (old, blocks) = first(&res);
    let (new, new_blocks) = first(&edited(&res, flags, |a| a.values[1][20][0] = 0.55));
    assert_eq!(differing(&old, &new), [(1, 20)]);
    assert!((new.values[1][20][0] - 0.55).abs() < 1e-4);
    // Frame 20 is in the second of three blocks.
    let kept: Vec<bool> = blocks.iter().zip(&new_blocks).map(|(a, b)| a == b).collect();
    assert_eq!(kept, [true, false, true]);
}

#[test]
fn a_changed_duration_leaves_the_blocks_alone() {
    let (res, flags) = dictionary();
    let written = edited(&res, flags, |a| a.duration = 3.5);
    let (new, blocks) = first(&written);
    assert_eq!((new.duration, blocks), (3.5, first(&res).1));
    assert_eq!(written.system.len(), res.system.len());
}

#[test]
fn a_rotation_changes_in_its_frame_whichever_component_is_derived() {
    for derived in 0..4 {
        let (mut res, flags) = dictionary();
        let (animation, blocks) = first(&res);
        for &at in &blocks {
            let mut channels = stored_channels(&res, at, Layout::GtaV).unwrap();
            channels.iter_mut().filter(|c| c.kind == CACHED_QUATERNION).for_each(|c| c.component = derived);
            let id = block_at(&res, at, Layout::GtaV).unwrap();
            let frames = res.u16(at + 0x16).unwrap().into();
            let block = assemble(&animation.tracks, &channels, frames, &id, KINDS_GTA5).unwrap();
            put_at(&mut res, at, &block).unwrap();
        }
        let old = first(&res).0;
        // (With the sign the file does not store.)
        let mut turned = old.values[0][5];
        turned[(derived + 1) % 4] += 0.01;
        let turned = normalize(turned);
        let new = first(&edited(&res, flags, |a| a.values[0][5] = turned.map(|c| -c))).0;
        let far = |a: &[f32; 4], b: &[f32; 4]| (0..4).map(|c| (a[c] - b[c]).abs()).fold(0.0, f32::max);
        assert!(far(&new.values[0][5], &turned) < 1e-3, "{derived}: {:?} for {turned:?}", new.values[0][5]);
        assert!(differing(&old, &new).iter().all(|&(k, _)| k == 0));
        let others = (0..40).filter(|&f| f != 5);
        assert!(others.clone().all(|f| far(&old.values[0][f], &new.values[0][f]) < 1e-5), "{derived}");
    }
}

#[test]
fn a_rotation_whose_derived_component_is_near_zero_reads_back_as_given() {
    let (res, flags) = dictionary();
    let old = first(&res).0;
    for w in [0.0, 0.001, -0.001, 0.004, 0.02, -0.02, -0.3, -0.9] {
        let turned = normalize([0.6, 0.79, 0.05, w]);
        let new = first(&edited(&res, flags, |a| a.values[0][5] = turned)).0;
        let (angle, component) = rotation_error(new.values[0][5], turned);
        assert!(angle <= MAX_ANGLE && component <= MAX_COMPONENT, "w {w}: {angle} degrees, {component}");
        let others = (0..40).filter(|&f| f != 5);
        let far = others.map(|f| rotation_error(new.values[0][f], old.values[0][f]).1).fold(0.0, f64::max);
        assert!(far < 1e-6, "w {w}: {far}");
    }
}
