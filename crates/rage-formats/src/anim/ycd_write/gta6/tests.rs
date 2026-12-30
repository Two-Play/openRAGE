use super::super::block::MOVER_HASHES;
use super::*;
use crate::clip6::tests::dictionary;

/// The dictionary `test@dictionary`: the clip `sit` plays the animations `hash_00000001` (5 frames) and
/// `hash_00000002` (2 frames), each the rotation of a bone.
fn made() -> Resource {
    let mut res = dictionary();
    // The keys of the animations.
    res.system[0x270] = 1;
    res.system[0x290] = 2;
    // And in the layers of the clip.
    res.system[0x2D8] = 1;
    res.system[0x310] = 2;
    res
}

/// [`made`] with its blocks as the game has them. (The made ones leave out what the reader does not need.)
fn sample() -> Resource {
    let res = made();
    let mut out = Appender { system: res.system.clone() };
    for target in animations(&res, Kind::Clips).unwrap() {
        let old = frames_of(&res, &target).unwrap();
        rewrite(&mut out, &res, &target, &old, &blocks_of(&res, target.at, 1).unwrap()).unwrap();
    }
    Resource { system: out.system, ..res }
}

fn empty() -> NewAnimation {
    NewAnimation { name: String::new(), duration: 0.0, tracks: Vec::new(), values: Vec::new(), single: Vec::new() }
}

fn xml(res: &Resource) -> String {
    to_xml(res, Kind::Clips).unwrap()
}

fn edited(res: &Resource, from: &str, to: &str) -> Result<Option<Resource>, ResourceError> {
    let text = xml(res);
    assert!(text.contains(from), "{from} is not in {text}");
    from_xml(&text.replacen(from, to, 1), res, Kind::Clips)
}

fn animation(res: &Resource, i: usize) -> NewAnimation {
    frames_of(res, &animations(res, Kind::Clips).unwrap()[i]).unwrap()
}

/// The XML of the values of the first animation: y goes up in steps of 0.1, w is made from it.
const FRAMES: &str = "<FrameCount value=\"5\" />";

#[test]
fn a_dictionary_as_xml_changes_nothing() {
    let res = sample();
    let text = xml(&res);
    for part in [
        "<GTA6ClipDictionary version=\"0\">\n<Name>test@dictionary</Name>",
        "<Name>pack:/sit.clip</Name>",
        "<Animation>pack:/hash_00000001.anim</Animation>\n<StartTime value=\"0.2\" />",
        "<TrackId value=\"0x98E1750C\" /><TypeId value=\"1\" />",
        FRAMES,
    ] {
        assert!(text.contains(part), "{part} is not in {text}");
    }
    assert!(from_xml(&text, &res, Kind::Clips).unwrap().is_none());
}

#[test]
fn a_changed_value_changes_its_block_only() {
    let res = sample();
    let before = animation(&res, 0);
    let mut edit = xml::parse(&xml(&res), ROOT).unwrap();
    edit.animations[0].values[0][3] = [0.0, 0.0, 0.6, 0.8];
    let new = write(&res, Kind::Clips, &edit).unwrap().unwrap();
    let after = animation(&new, 0);
    assert!(difference(&edit.animations[0], &clip6::read_animation(&new, SYS + 0x400).unwrap()).is_none());
    assert_eq!((after.tracks[0].bone_hash, after.duration), (before.tracks[0].bone_hash, before.duration));
    assert!(is_unchanged(&animation(&res, 1), &animation(&new, 1)));
    // Only the pointer to the block and the size of the largest one are others in what was there.
    let changed: Vec<usize> = (0..res.system.len()).filter(|&i| res.system[i] != new.system[i]).collect();
    assert!(changed.iter().all(|i| (0x480..0x488).contains(i) || (0x448..0x44C).contains(i)), "{changed:x?}");
    assert_eq!(new.u64(SYS + 0x480).unwrap(), SYS + res.system.len().next_multiple_of(16) as u64);
}

#[test]
fn an_animation_can_get_other_frames_and_another_duration() {
    let res = sample();
    let mut edit = xml::parse(&xml(&res), ROOT).unwrap();
    let last = *edit.animations[1].values[0].last().unwrap();
    edit.animations[1].values[0].resize(40, last);
    edit.animations[1].duration = 1.3;
    let new = write(&res, Kind::Clips, &edit).unwrap().unwrap();
    let after = animation(&new, 1);
    assert_eq!((after.values[0].len(), after.duration), (40, 1.3));
    assert_eq!(new.u16(SYS + 0x600 + 0x26).unwrap(), 47);
    assert!(from_xml(&xml(&new), &new, Kind::Clips).unwrap().is_none());
}

#[test]
fn frames_are_cut_into_blocks_that_share_one() {
    assert_eq!(cut(5, 1), (vec![(0, 5)], 15));
    assert_eq!(cut(1, 3), (vec![(0, 1)], 15));
    assert_eq!(cut(40, 2), (vec![(0, 32), (31, 9)], 31));
    assert_eq!(spans(&[32, 9]), [(0, 32), (31, 9)]);
    for frames in 1..200 {
        for blocks in 1..5 {
            let (cut, _) = cut(frames, blocks);
            assert!(cut.len() <= blocks);
            assert_eq!(cut.last().map(|(start, count)| start + count), Some(frames));
        }
    }
}

#[test]
fn the_timing_of_a_clip_can_be_changed() {
    let res = sample();
    let new = edited(&res, "<EndTime value=\"0.4\" />", "<EndTime value=\"0.3\" />").unwrap().unwrap();
    let changed: Vec<usize> = (0..res.system.len()).filter(|&i| res.system[i] != new.system[i]).collect();
    assert!(changed.iter().all(|i| (0x2FC..0x300).contains(i)), "{changed:x?}");
    assert_eq!(new.system.len(), res.system.len());
    let new = edited(&res, "<Duration value=\"0.2\" />", "<Duration value=\"0.5\" />").unwrap().unwrap();
    assert_eq!(float(&new, SYS + 0x180 + 0x78).unwrap(), 0.5);
}

#[test]
fn what_cannot_be_written_is_refused() {
    let res = sample();
    let refused = |from: &str, to: &str| edited(&res, from, to).err().unwrap().to_string();
    assert!(refused("test@dictionary", "other").contains("name cannot be changed"));
    assert!(refused("pack:/sit.clip", "pack:/stand.clip").contains("no clip stand"));
    assert!(refused("<Name>pack:/hash_00000001", "<Name>pack:/hash_00000003").contains("no animation hash_00000003"));
    assert!(refused("<Animation>pack:/hash_00000001", "<Animation>pack:/hash_00000002").contains("only times"));
    assert!(refused("<StartTime value=\"0.2\"", "<StartTime value=\"-1\"").contains("not negative"));
    assert!(refused("0x98E1750C", "0x98E1750D").contains("must be the template's"));
    assert!(refused("GTA6ClipDictionary version", "RDR2ClipDictionary version").contains("XML"));
}

#[test]
fn a_block_goes_apart_and_together_with_the_references_of_the_mover() {
    let track = |kind_hash: u32, format: u8| BoneTrack { kind_hash, format, ..Default::default() };
    let tracks = [track(MOVER_HASHES[0], 0), track(MOVER_HASHES[1], 1), track(7, 1), track(8, 2)];
    let turn = |f: usize| [0.0, 0.0, (f as f32 * 0.1).sin(), (f as f32 * 0.1).cos()];
    let values: Vec<Vec<[f32; 4]>> = vec![
        (0..9).map(|f| [f as f32, 0.0, 1.0, 0.0]).collect(),
        (0..9).map(turn).collect(),
        (0..9).map(turn).collect(),
        vec![[0.5, 0.0, 0.0, 0.0]; 9],
    ];
    let new = NewAnimation { tracks: tracks.to_vec(), values, ..empty() };
    let first = Block6::read(&sample(), SYS + 0x490, 1).unwrap();
    let bytes = new_block(&first, &new, (0, 9)).unwrap().encode(&tracks).unwrap();
    let res = Resource { version: 0, system: bytes.clone(), graphics: Vec::new() };
    let block = Block6::read(&res, SYS, 4).unwrap();
    assert_eq!(block.encode(&tracks).unwrap(), bytes);
    // Three channels for the position, four for the rotation, the made one with them.
    assert_eq!((bytes[0x1E], bytes[0x1F]), (11, 0x34));
    let refs = res.u32(SYS + 0x10).unwrap() as usize;
    assert_eq!((bytes.len() - refs, bytes[refs + 6 * 6]), (7 * 6, 7));
    // The other tracks stay as they are when one is changed.
    let same = [true, true, true, false];
    let kept = edited_block(&block, &new, &new, (0, 9), &same).unwrap().encode(&tracks).unwrap();
    assert_eq!(kept, bytes);
}

fn coarse() -> Channel {
    // Steps of 0.5 from 1 on, in three bits.
    let params = [3u32.to_le_bytes(), 0.5f32.to_le_bytes(), 1f32.to_le_bytes()].concat();
    Channel { track: 0, component: 0, kind: 4, params, bits: 3, frames: vec![0, 1, 2, 3] }
}

fn float_animation(values: [f32; 4]) -> NewAnimation {
    let tracks = vec![BoneTrack { format: 2, ..Default::default() }];
    NewAnimation { tracks, values: vec![values.map(|v| [v, 0.0, 0.0, 0.0]).to_vec()], ..empty() }
}

#[test]
fn a_changed_track_keeps_the_numbers_of_its_other_frames() {
    let block = Block6::read(&sample(), SYS + 0x490, 1).unwrap().with(4, vec![coarse()]);
    let old = float_animation([1.0, 1.5, 2.0, 2.5]);
    let edited = |values| edited_block(&block, &old, &float_animation(values), (0, 4), &[false]).unwrap().channels;
    // A value the steps have: only its number is another one.
    let fits = edited([1.0, 4.0, 2.0, 2.5]);
    assert_eq!((fits[0].frames.clone(), &fits[0].params), (vec![0, 6, 2, 3], &block.channels[0].params));
    // One between them halves them, and one below them moves their start: the others stay to the bit.
    for value in [1.51, -3.0, 9.0] {
        let finer = edited([1.0, value, 2.0, 2.5]);
        let read = finer[0].values(4).unwrap();
        assert_eq!([read[0], read[2], read[3]], [1.0, 2.0, 2.5]);
        assert!((read[1] - value).abs() <= 6e-5, "{value} is {}", read[1]);
        assert!(finer[0].bits <= 18, "{} bits", finer[0].bits);
    }
}

#[test]
fn a_still_channel_with_one_new_value_needs_one_bit() {
    let mut still = coarse();
    (still.kind, still.params, still.bits, still.frames) = (2, 1.3f32.to_le_bytes().to_vec(), 0, Vec::new());
    let block = Block6::read(&sample(), SYS + 0x490, 1).unwrap().with(4, vec![still]);
    let (old, new) = (float_animation([1.3; 4]), float_animation([1.3, 1.3, 1.7, 1.3]));
    let channels = edited_block(&block, &old, &new, (0, 4), &[false]).unwrap().channels;
    assert_eq!((channels[0].bits, channels[0].values(4).unwrap()), (1, vec![1.3, 1.3, 1.7, 1.3]));
}

#[test]
fn a_small_change_of_a_large_value_is_kept() {
    // (Numbers of this size are 0.004 apart.)
    let old = [53_134.18, 54_375.44, 56_487.47, 54_375.44];
    let block = Block6::read(&sample(), SYS + 0x490, 1).unwrap();
    let block = new_block(&block, &float_animation(old), (0, 4)).unwrap();
    let new = float_animation([old[0], old[1] + 0.013, old[2], old[3]]);
    let channels = edited_block(&block, &float_animation(old), &new, (0, 4), &[false]).unwrap().channels;
    let read = channels[0].values(4).unwrap();
    assert!((read[1] - new.values[0][1][0]).abs() < 0.0066, "{read:?}");
    assert!(read[1] > block.channels[0].values(4).unwrap()[1]);
}

#[test]
fn a_channel_with_a_table_keeps_its_values_when_one_changes() {
    // The table has the values 1 and 2 (steps of 0.5 from 0.5 on) in one word of eight bits each.
    let words = [2, 8, 1, 0.5f32.to_bits(), 0.5f32.to_bits(), 0x0301];
    let params: Vec<u8> = words.into_iter().flat_map(u32::to_le_bytes).collect();
    let table = Channel { track: 0, component: 0, kind: 5, params, bits: 2, frames: vec![0, 1, 1, 0] };
    assert_eq!(table.values(4).unwrap(), [1.0, 2.0, 2.0, 1.0]);
    let block = Block6::read(&sample(), SYS + 0x490, 1).unwrap().with(4, vec![table]);
    let (old, new) = (float_animation([1.0, 2.0, 2.0, 1.0]), float_animation([1.0, 2.0, 4.0, 1.0]));
    let channels = edited_block(&block, &old, &new, (0, 4), &[false]).unwrap().channels;
    assert_eq!((channels[0].kind, channels[0].bits), (4, 3));
    assert_eq!(channels[0].values(4).unwrap(), [1.0, 2.0, 4.0, 1.0]);
}

#[test]
fn a_rotation_derives_the_component_that_is_furthest_from_zero() {
    let turn = |f: usize| [(f as f32 * 0.1).cos(), 0.0, 0.0, (f as f32 * 0.1).sin()];
    let values: Vec<[f32; 4]> = (0..5).map(turn).collect();
    let channels = track::whole(0, 1, &values).unwrap();
    assert_eq!(channels.last().map(|c| (c.kind, c.component)), Some((7, 0)));
}

#[test]
fn a_rotation_of_another_length_does_not_turn_with_a_change() {
    // Four floats, a little too long: z is a table of steps, w a raw float; both give the rotation of 90 degrees.
    let raw = |component: usize, v: f32| {
        let frames = vec![v.to_bits(); 4];
        Channel { track: 0, component, kind: 3, params: Vec::new(), bits: 32, frames }
    };
    let mut channels = vec![raw(0, 0.0), raw(1, 0.0), Channel { component: 2, ..coarse() }, raw(3, 1.0)];
    channels[2].frames = vec![0; 4];
    channels.push(Channel { track: 0, component: 3, kind: 8, params: Vec::new(), bits: 0, frames: Vec::new() });
    let before = [canonical([0.0, 0.0, 1.0, 1.0]); 4];
    let mut after = before;
    after[1] = canonical([0.1, 0.0, 1.0, 1.0]);
    let change = Change { track: 0, format: 1, before: &before, after: &after };
    let new = track::changed(&channels, &change).unwrap();
    let values: Vec<Vec<f32>> = new[..4].iter().map(|c| c.values(4).unwrap()).collect();
    for f in [0, 2, 3] {
        assert_eq!((values[2][f], values[3][f]), (1.0, 1.0), "{values:?}");
    }
    assert!((0..4).all(|c| (values[c][1] - after[1][c]).abs() <= 5.1e-5), "{values:?}");
}

#[test]
fn a_rotation_with_a_derived_component_near_zero_reads_back_as_typed() {
    // Steps of 0.0001 for x, y and z; w comes from them.
    let steps = |component: usize, numbers: [u32; 4]| {
        let params = [14u32.to_le_bytes(), 1e-4f32.to_le_bytes(), 0f32.to_le_bytes()].concat();
        Channel { track: 0, component, kind: 4, params, bits: 14, frames: numbers.to_vec() }
    };
    let mark = Channel { track: 0, component: 3, kind: 7, params: Vec::new(), bits: 0, frames: Vec::new() };
    let channels = [steps(0, [6000, 6000, 6001, 6000]), steps(1, [0; 4]), steps(2, [7000; 4]), mark];
    let read = |channels: &[Channel], f: usize| {
        let v: Vec<f32> = channels[..3].iter().map(|c| c.values(4).unwrap()[f]).collect();
        [v[0], v[1], v[2], (1.0 - v.iter().map(|c| c * c).sum::<f32>()).max(0.0).sqrt()]
    };
    let before: Vec<[f32; 4]> = (0..4).map(|f| read(&channels, f)).collect();
    for w in [0.0, 1e-4, 0.002, 0.01, 0.1, 0.4] {
        let mut after = before.clone();
        after[1] = canonical([0.61234, 0.1, 0.77, w]);
        let change = Change { track: 0, format: 1, before: &before, after: &after };
        let new = track::changed(&channels, &change).unwrap();
        let (typed, back) = (after[1], read(&new, 1));
        assert!((0..3).all(|c| (typed[c] - back[c]).abs() <= 5e-5), "{typed:?} {back:?}");
        let near = if w < 0.005 { 9e-4 } else { 1e-4 };
        assert!((typed[3] - back[3]).abs() <= near, "{typed:?} {back:?}");
        assert!([0, 2, 3].iter().all(|&f| read(&new, f) == before[f]));
    }
    // Nor does the check let a rotation pass that is a degree off.
    let (typed, off) = (canonical([0.6, 0.0, 0.8, 0.0]), canonical([0.6, 0.0, 0.8, 0.0087]));
    assert!(!track::is_as_given(1, Some([0.0, 0.0, 0.0, 1.0]), typed, off, 1.0));
}

#[test]
fn a_rotation_of_four_floats_keeps_the_sign_of_its_curve() {
    let steps = |component: usize, number: u32| {
        let params = [14u32.to_le_bytes(), 1e-4f32.to_le_bytes(), (-1f32).to_le_bytes()].concat();
        Channel { track: 0, component, kind: 4, params, bits: 14, frames: vec![number, number, number + 1, number] }
    };
    // About (0, 0, 0.6, -0.8): the XML may give the same rotation as (0, 0, -0.6, 0.8).
    let channels = [steps(0, 10_000), steps(1, 10_000), steps(2, 16_000), steps(3, 2_000)];
    let read = |channels: &[Channel], f: usize| [0, 1, 2, 3].map(|c| channels[c].values(4).unwrap()[f]);
    let before: Vec<[f32; 4]> = (0..4).map(|f| read(&channels, f)).collect();
    let mut after = before.clone();
    after[1] = canonical([0.002, 0.0, 0.6, -0.8]);
    let new = track::changed(&channels, &Change { track: 0, format: 1, before: &before, after: &after }).unwrap();
    let back = read(&new, 1);
    assert!((0..4).all(|c| (back[c] + after[1][c]).abs() <= 2.2e-5), "{:?} {back:?}", after[1]);
}

#[test]
fn a_rotation_has_to_read_back_within_its_steps() {
    let turned = |a: f32| [0.0, 0.0, a.sin(), a.cos()];
    assert!(track::is_as_given(1, None, turned(0.5), turned(0.5).map(|c| -c), 1.0));
    // A tenth of a degree is no rounding.
    assert!(!track::is_as_given(1, None, turned(0.5), turned(0.5009), 1.0));
}

#[test]
fn values_that_would_be_stored_as_others_are_refused() {
    let res = sample();
    let changed = |change: &dyn Fn(&mut NewAnimation)| {
        let mut edit = xml::parse(&xml(&res), ROOT).unwrap();
        change(&mut edit.animations[0]);
        write(&res, Kind::Clips, &edit).err().unwrap().to_string()
    };
    assert!(changed(&|a| a.values[0][3] = [0.0, 0.0, 0.6, 0.9]).contains("must add up to 1"));
    assert!(changed(&|a| a.values[0][3][1] += 6e-8).contains("would be lost"));
    let one = |a: &mut NewAnimation| {
        a.single.push(0);
        a.values[0][0] = [0.5, 0.0, 0.0, 0.0];
    };
    assert!(changed(&one).contains("each of its components"));
    let more = xml(&res).replacen("</Values>", " 0.5</Values>", 1);
    assert!(from_xml(&more, &res, Kind::Clips).err().unwrap().to_string().contains("more values than 5 frames"));
}

#[test]
fn a_channel_must_not_point_outside_its_table() {
    // Two values in one word of eight bits each, and frames of two bits.
    let words = [2, 8, 1, 1f32.to_bits(), 0, 0x0201];
    let params: Vec<u8> = words.into_iter().flat_map(u32::to_le_bytes).collect();
    let channel = |frames| Channel { track: 0, component: 0, kind: 5, params: params.clone(), bits: 2, frames };
    let read = |frames| {
        let block = Block6::read(&sample(), SYS + 0x490, 1).unwrap().with(2, vec![channel(frames)]);
        let system = block.encode(&[BoneTrack { format: 2, ..Default::default() }]).unwrap();
        Block6::read(&Resource { version: 0, system, graphics: Vec::new() }, SYS, 1).map(|_| ())
    };
    assert!(read(vec![0, 1]).is_ok());
    assert!(read(vec![0, 3]).unwrap_err().to_string().contains("outside its table"));
}

#[test]
fn blocks_that_are_laid_out_otherwise_are_not_changed() {
    let mut edit = xml::parse(&xml(&made()), ROOT).unwrap();
    assert!(check(&made(), Kind::Clips).unwrap_err().to_string().contains("not fully known"));
    // Its duration can be changed.
    edit.animations[0].duration = 1.5;
    assert_eq!(animation(&write(&made(), Kind::Clips, &edit).unwrap().unwrap(), 0).duration, 1.5);
    edit.animations[0].values[0][3] = [0.0, 0.0, 0.6, 0.8];
    assert!(write(&made(), Kind::Clips, &edit).err().unwrap().to_string().contains("not fully known"));
}

#[test]
fn the_check_changes_a_value_of_each_animation() {
    let found = check(&sample(), Kind::Clips).unwrap();
    assert_eq!((found.animations, found.blocks, found.moved), (2, 2, 0));
}
