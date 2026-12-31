use super::super::tests::{moving, template};
use super::super::*;
use super::*;

const QUANTUM: f32 = 5e-5;

/// A component in steps of [`QUANTUM`] above `offset`, moving a little every frame.
fn steps(track: usize, component: usize, frames: usize, offset: f32) -> StoredChannel {
    let frames = (0..frames).map(|f| (f * 37 % 1000) as u32).collect();
    let params = [10u32.to_le_bytes(), QUANTUM.to_le_bytes(), offset.to_le_bytes()].concat();
    StoredChannel { track, component, kind: QUANTIZE_FLOAT, params, bits: 10, frames }
}

fn push_bits(out: &mut Vec<bool>, val: u32, n: usize) {
    out.extend((0..n).map(|i| (val >> i) & 1 != 0));
}

fn bits_to_words(bits: &[bool]) -> Vec<u32> {
    let mut words = vec![0u32; bits.len().div_ceil(32)];
    for (i, _) in bits.iter().enumerate().filter(|&(_, &b)| b) {
        words[i / 32] |= 1 << (i % 32);
    }
    words
}

/// A valid four-lane RDR2 packed channel (`kind 9`) that steps from `start` to `start + 1`
/// (in hundredths) at frame 1 and holds `start + 1` for the rest of the block.
fn packed_curve(track: usize, component: usize, frames: usize, start: u8) -> StoredChannel {
    let chunks = frames.div_ceil(64).max(1);
    let (c1, c2) = (4usize, 8usize);
    let mut header_bits = Vec::new();
    for ch in 0..chunks {
        push_bits(&mut header_bits, u32::from(ch > 0) * 2, c1);
    }
    for ch in 0..chunks {
        push_bits(&mut header_bits, u32::from(start) + u32::from(ch > 0), c2);
    }
    let total_groups: usize = (0..chunks).map(|ch| (frames - ch * 64).min(64).saturating_sub(1).div_ceil(4)).sum();
    // Group 0 has unary width 2 (`001`); every following group has unary width 0 (`1`).
    header_bits.extend([false, false, true]);
    header_bits.resize(header_bits.len() + total_groups.saturating_sub(1), true);
    let mut words = bits_to_words(&header_bits);
    // One 4-lane group: lane 0 delta +1 (zigzag 2), lane 1 delta -1 (zigzag 1), lanes 2..3 zero.
    words.extend([2u32, 1, 0, 0]);
    let num_ints = 4 + words.len() as u32;
    let counts = (c1 as u32) | ((c2 as u32) << 8) | (1u32 << 16);
    let mut params = [num_ints, counts].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
    params.extend([0.01f32, 0.0].iter().flat_map(|v| v.to_le_bytes()));
    params.extend(words.iter().flat_map(|w| w.to_le_bytes()));
    StoredChannel { track, component, kind: PACKED, params, bits: 0, frames: Vec::new() }
}

fn still(track: usize, kind: usize, values: &[f32]) -> StoredChannel {
    let params = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    StoredChannel { track, component: 0, kind, params, bits: 0, frames: Vec::new() }
}

/// The channels of the template's tracks: a rotation, a position with a curve in y, the mover and a float.
fn channels(frames: usize) -> Vec<StoredChannel> {
    let derived = StoredChannel { component: 1, ..still(0, CACHED_QUATERNION, &[]) };
    let mut out: Vec<StoredChannel> = (0..3).map(|c| steps(0, c, frames, 0.1 * c as f32)).collect();
    out.extend([derived, steps(1, 0, frames, -1.0), packed_curve(1, 1, frames, 10), steps(1, 2, frames, 3.0)]);
    out.extend([still(2, 1, &[1.0, 2.0, 3.0]), still(3, 2, &[0.5])]);
    out.sort_by_key(|c| c.kind);
    out
}

/// The template with sequence blocks of so many frames, which share a frame with their neighbours.
fn dictionary(blocks: &[usize]) -> Resource {
    dictionary_of(&blocks.iter().map(|&frames| (frames, channels(frames))).collect::<Vec<_>>())
}

/// [`dictionary`] with the frames and the channels of each block.
fn dictionary_of(blocks: &[(usize, Vec<StoredChannel>)]) -> Resource {
    let mut res = template();
    let at = SYS + 0x300;
    let id = |res: &Resource| block_id(res, at, "body").unwrap();
    let blocks: Vec<Vec<u8>> =
        blocks.iter().map(|(n, own)| assemble(&moving(2).tracks, own, *n, &id(&res), KINDS).unwrap()).collect();
    let frames = blocks.iter().map(|b| usize::from(b[0x16])).sum::<usize>() + 1 - blocks.len();
    let mut out = Appender { system: res.system };
    let pointers: Vec<u8> = blocks.iter().flat_map(|b| out.add(b).to_le_bytes()).collect();
    let list = out.add(&pointers);
    out.put_u64(at + 0x50, list);
    put(&mut out, at + 0x58, &(blocks.len() as u16).to_le_bytes()).unwrap();
    put(&mut out, at + 0x24, &(frames as u16).to_le_bytes()).unwrap();
    put(&mut out, at + 0x28, &2.0f32.to_le_bytes()).unwrap();
    finish_pages(&mut out.system).unwrap();
    res.system = out.system;
    res
}

fn body(res: &Resource) -> NewAnimation {
    animations_of(res).unwrap().remove(0)
}

/// Writes the animation after `edit`, through its XML as everything that changes one does.
fn edited(res: &Resource, edit: impl Fn(&mut NewAnimation)) -> Result<Resource, ResourceError> {
    let mut new = parse_xml(&to_xml(res, None).unwrap()).unwrap();
    edit(&mut new.animations[0]);
    write_rdr2(res, &new)
}

fn refusal(res: &Resource, edit: impl Fn(&mut NewAnimation)) -> String {
    edited(res, edit).err().expect("it should be refused").to_string()
}

/// Which values (track, frame, component) differ, whatever the difference.
fn differing(a: &NewAnimation, b: &NewAnimation) -> Vec<(usize, usize, usize)> {
    let mut out = Vec::new();
    for (k, (a, b)) in a.values.iter().zip(&b.values).enumerate() {
        for (f, (a, b)) in a.iter().zip(b).enumerate() {
            out.extend((0..4).filter(|&c| a[c].to_bits() != b[c].to_bits()).map(|c| (k, f, c)));
        }
    }
    out
}

fn blocks_of(res: &Resource) -> Vec<u64> {
    let list = res.u64(SYS + 0x350).unwrap();
    (0..u64::from(res.u16(SYS + 0x358).unwrap())).map(|i| res.u64(list + i * 8).unwrap()).collect()
}

#[test]
fn a_changed_value_is_the_only_one_that_reads_differently() {
    let res = dictionary(&[100]);
    let old = body(&res);
    let new = body(&edited(&res, |a| a.values[1][7][0] = -0.99).unwrap());
    assert_eq!(differing(&old, &new), [(1, 7, 0)]);
    assert!((new.values[1][7][0] + 0.99).abs() <= QUANTUM);
    // Beyond what the channel reaches, on both sides: the others keep their steps.
    for value in [-4.0, 9.0] {
        let new = body(&edited(&res, |a| a.values[1][7][0] = value).unwrap());
        assert!((new.values[1][7][0] - value).abs() <= QUANTUM);
        let moved = old.values[1].iter().zip(&new.values[1]).enumerate().filter(|(f, _)| *f != 7);
        assert!(moved.clone().all(|(_, (a, b))| (a[0] - b[0]).abs() < 1e-5));
        assert!(differing(&old, &new).iter().all(|&(k, _, c)| (k, c) == (1, 0)));
    }
}

#[test]
fn a_rotation_changes_in_its_frame_only() {
    let res = dictionary(&[100]);
    let turned = canonical([0.3, 0.1, 0.2, 0.9]);
    let new = body(&edited(&res, |a| a.values[0][5] = turned).unwrap());
    assert!(differing(&body(&res), &new).iter().all(|&(k, f, _)| (k, f) == (0, 5)));
    assert!((0..4).all(|c| (new.values[0][5][c] - turned[c]).abs() < 1e-3), "{:?}", new.values[0][5]);
    let text = refusal(&res, |a| a.values[0][5][0] = 0.9);
    assert!(text.contains("frame 5") && text.contains("must add up to 1"), "{text}");
}

/// A rotation that turns slowly, none of whose components gets close to zero.
fn turning(frame: usize) -> Value {
    let t = frame as f32 * 0.002;
    normalize([0.5 + t, 0.4 - t, 0.6, 0.45 + t])
}

/// The channels of a block whose rotation starts at `start` of [`turning`] and derives the component `derived`.
fn deriving(derived: usize, start: usize, frames: usize) -> Vec<StoredChannel> {
    let values: Vec<Value> = (start..start + frames).map(turning).collect();
    let mut out = channels(frames);
    out.retain(|c| c.track != 0);
    let stored = (0..4).filter(|&c| c != derived).enumerate();
    out.extend(stored.map(|(i, c)| quantized_in(0, i, &column(&values, c), FINE_ROTATION)));
    out.push(StoredChannel { component: derived, ..still(0, CACHED_QUATERNION, &[]) });
    out.sort_by_key(|c| c.kind);
    out
}

#[test]
fn blocks_that_derive_other_components_agree_in_the_frame_they_share() {
    for first in 0..4 {
        for second in 0..4 {
            let res = dictionary_of(&[(60, deriving(first, 0, 60)), (50, deriving(second, 59, 50))]);
            // (Of the frame both have, the whole animation gives the second block's.)
            let alone = body(&dictionary_of(&[(60, deriving(first, 0, 60))]));
            let (end, start) = (alone.values[0][59], body(&res).values[0][59]);
            assert!(rotation_error(end, start).1 < 1e-5, "{first} and {second}: {end:?} {start:?}");
            let read = body(&res);
            let far = (0..109).map(|f| rotation_error(read.values[0][f], turning(f)).1).fold(0.0, f64::max);
            assert!(far < 1e-5, "{first} and {second}: {far}");
        }
    }
}

#[test]
fn a_changed_rotation_reads_back_whichever_component_is_derived() {
    for derived in 0..4 {
        let res = dictionary_of(&[(60, deriving(derived, 0, 60)), (50, deriving(derived, 59, 50))]);
        let (old, given) = (body(&res), normalize([0.3, -0.5, 0.2, 0.7]));
        let written = edited(&res, |a| a.values[0][5] = given).unwrap();
        let new = body(&written);
        assert!(rotation_error(new.values[0][5], given).1 < 1e-5, "{derived}: {:?}", new.values[0][5]);
        // The other frames keep their values, and the other block all its bytes.
        let others = (0..109).filter(|&f| f != 5);
        let far = others.map(|f| rotation_error(new.values[0][f], old.values[0][f]).1).fold(0.0, f64::max);
        assert!(far < 1e-6, "{derived}: {far}");
        assert!(differing(&old, &new).iter().all(|&(k, ..)| k == 0));
        assert_eq!(blocks_of(&res)[1], blocks_of(&written)[1]);
        let marks = stored_channels(&written, blocks_of(&written)[0], Layout::Rdr2).unwrap();
        let mark = marks.iter().find(|c| c.kind == CACHED_QUATERNION).unwrap();
        assert_eq!(mark.component, derived);
    }
}

#[test]
fn a_block_is_rebuilt_to_the_byte_whichever_component_is_derived() {
    for derived in 0..4 {
        let res = dictionary_of(&[(60, deriving(derived, 0, 60))]);
        let at = SYS + 0x300;
        assert!(old_blocks(&res, at, &body(&res), Layout::Rdr2).unwrap().iter().all(|b| b.known));
    }
}

#[test]
fn a_rotation_stored_as_four_floats_keeps_its_signs() {
    let mut res = dictionary(&[100]);
    let mut own = channels(100);
    own.push(steps(0, 3, 100, -0.9));
    own.iter_mut().filter(|c| c.kind == CACHED_QUATERNION).for_each(|c| c.kind = 8);
    own.sort_by_key(|c| c.kind);
    let id = block_id(&res, SYS + 0x300, "body").unwrap();
    let block = assemble(&moving(2).tracks, &own, 100, &id, KINDS).unwrap();
    let mut out = Appender { system: res.system };
    let address = out.add(&block);
    let list = u64::from_le_bytes(out.system[0x350..0x358].try_into().unwrap());
    out.put_u64(list, address);
    finish_pages(&mut out.system).unwrap();
    res.system = out.system;

    let old = body(&res);
    assert!(old.values[0].iter().all(|v| v[3] < 0.0));
    let mut turned = old.values[0][5];
    turned[0] += 0.01;
    let turned = normalize(turned);
    let new = body(&edited(&res, |a| a.values[0][5] = turned).unwrap());
    // (The new w is below what the channel reaches, so the others get another start and may be rounded.)
    let others = old.values[0].iter().zip(&new.values[0]).enumerate().filter(|(f, _)| *f != 5);
    assert!(others.clone().all(|(_, (a, b))| (0..4).all(|c| (a[c] - b[c]).abs() < 1e-5)));
    assert!(differing(&old, &new).iter().all(|&(k, ..)| k == 0));
    assert!((0..4).all(|c| (new.values[0][5][c] - turned[c]).abs() < 1e-3), "{:?}", new.values[0][5]);
}

#[test]
fn a_changed_duration_leaves_the_blocks_alone() {
    let res = dictionary(&[60, 50]);
    let new = edited(&res, |a| a.duration = 3.5).unwrap();
    assert_eq!((body(&new).duration, blocks_of(&new)), (3.5, blocks_of(&res)));
    assert_eq!(new.system.len(), res.system.len());
}

#[test]
fn only_the_blocks_with_the_changed_frame_are_new() {
    let res = dictionary(&[60, 50]);
    let old = blocks_of(&res);
    // (Frame 59 is the last of the first block and the first of the second.)
    for (frame, same) in [(3, [false, true]), (80, [true, false]), (59, [false, false])] {
        let new = edited(&res, |a| a.values[1][frame][2] = 3.03).unwrap();
        let kept: Vec<bool> = blocks_of(&new).iter().zip(&old).map(|(a, b)| a == b).collect();
        assert_eq!(kept, same, "frame {frame}");
        assert_eq!(differing(&body(&res), &body(&new)), [(1, frame, 2)]);
    }
}

#[test]
fn a_packed_curve_stays_verbatim_when_untouched_and_supports_single_frame_and_length_edits() {
    let res = dictionary(&[100]);
    let packed = |res: &Resource| {
        let all = stored_channels(res, blocks_of(res)[0], Layout::Rdr2).unwrap();
        all.into_iter().filter(|c| c.kind == PACKED).collect::<Vec<_>>()
    };
    // Editing another component keeps the kind-9 channel byte-for-byte intact.
    let new = edited(&res, |a| a.values[1][7][0] = -0.99).unwrap();
    assert_eq!((packed(&new).len(), packed(&new)), (1, packed(&res)));
    // Editing a single frame of the kind-9 channel succeeds without disturbing neighbours.
    let new = edited(&res, |a| a.values[1][7][1] = 0.9).unwrap();
    assert!(packed(&new).is_empty());
    assert!(differing(&body(&res), &body(&new)).iter().all(|&(t, _, c)| (t, c) == (1, 1)));
    assert!((body(&new).values[1][7][1] - 0.9).abs() < 1e-5);
    for (f, (a, b)) in body(&res).values[1].iter().zip(&body(&new).values[1]).enumerate() {
        if f != 7 {
            assert!((a[1] - b[1]).abs() < 1e-5, "frame {f}: {} vs {}", a[1], b[1]);
        }
    }
    // Changing the number of frames succeeds and preserves the decoded values.
    let new = edited(&res, |a| a.values.iter_mut().for_each(|v| v.push(v[0]))).unwrap();
    assert_eq!(body(&new).values[1].len(), 101);
    assert!((body(&new).values[1][0][1] - 0.10).abs() < 1e-4);
    assert!((body(&new).values[1][50][1] - 0.11).abs() < 1e-4);
}

#[test]
fn a_block_that_cannot_be_rebuilt_is_not_changed() {
    let mut res = dictionary(&[60, 50]);
    // (The bits of a frame in the header of the first block, which the reader does not use.)
    let first = (blocks_of(&res)[0] - SYS) as usize;
    res.system[first + 0x1C] ^= 1;
    let text = refusal(&res, |a| a.values[1][3][2] = 3.03);
    assert!(text.contains("not fully known"), "{text}");
    // Its duration and the other block can be changed.
    assert_eq!(body(&edited(&res, |a| a.duration = 3.5).unwrap()).duration, 3.5);
    assert!(edited(&res, |a| a.values[1][80][2] = 3.03).is_ok());
}

#[test]
fn a_change_too_small_to_store_is_refused() {
    let text = refusal(&dictionary(&[100]), |a| a.values[1][7][0] += 2e-7);
    assert!(text.contains("smaller than the steps"), "{text}");
}

#[test]
fn a_rotation_stored_as_one_float_reads_back_as_given() {
    let mut new = moving(8);
    new.single = vec![0];
    new.values[0] = vec![[0.25, 0.0, 0.0, 0.0]; 8];
    let res = write_rdr2(&template(), &Edit { animations: vec![new], ..Default::default() }).unwrap();
    assert!((body(&res).values[0][0][0] - 0.25).abs() < 1e-6);
    let changed = edited(&res, |a| a.values[0].iter_mut().for_each(|v| v[0] = 0.4)).unwrap();
    assert!((body(&changed).values[0][3][0] - 0.4).abs() < 1e-6);
}

#[test]
fn more_values_than_frames_are_refused() {
    let xml = to_xml(&dictionary(&[100]), None).unwrap();
    let shorter = xml.replace("<FrameCount value=\"100\" />", "<FrameCount value=\"99\" />");
    assert!(shorter != xml);
    let text = parse_xml(&shorter).unwrap_err().to_string();
    assert!(text.contains("more values than 99 frames"), "{text}");
}

#[test]
fn a_block_with_a_table_of_values_is_rebuilt() {
    let words = [2u32, 16, 1, 0.5f32.to_bits(), 1.0f32.to_bits(), 3 << 16 | 1];
    let params = words.iter().flat_map(|v| v.to_le_bytes()).collect();
    let frames = (0..10).map(|f| f % 2).collect();
    let indirect = StoredChannel { track: 3, component: 0, kind: 5, params, bits: 2, frames };
    let id = block_id(&template(), SYS + 0x300, "body").unwrap();
    let block = assemble(&moving(2).tracks, std::slice::from_ref(&indirect), 10, &id, KINDS).unwrap();
    // (Its parameters, all six words, are counted in the header.)
    assert_eq!((block[0x1A], block[0x1C]), (6, 0));
    let mut out = Appender { system: template().system };
    let at = out.add(&block);
    let res = Resource { version: 58, system: out.system, graphics: Vec::new() };
    assert_eq!(stored_channels(&res, at, Layout::Rdr2).unwrap(), [indirect]);
}

#[test]
fn the_mover_rotation_names_its_derived_component() {
    let mut new = moving(40);
    new.tracks[2] = BoneTrack { bone: 0, format: 1, track: 6, ..Default::default() };
    new.values[2] = new.values[0].clone();
    let id = block_id(&template(), SYS + 0x300, "body").unwrap();
    let block = encode_block(&new.tracks, &new.values, &[], 40, &id, KINDS).unwrap();
    // (No position, four references: x, y, z and the derived one, whose data would start behind theirs.)
    assert_eq!(block[0x1F], 4);
    let last = &block[block.len() - 6..];
    assert_eq!(last[..2], [CACHED_QUATERNION as u8, 3]);
    assert!(u16::from_le_bytes([last[4], last[5]]) > 0);
}

#[test]
fn a_channel_encoded_anew_keeps_the_proportions_of_a_rotation() {
    // Four floats that are longer than 1, one of them in steps too coarse to keep.
    let coarse = StoredChannel {
        params: [10u32.to_le_bytes(), 1e-3f32.to_le_bytes(), 0f32.to_le_bytes()].concat(),
        ..steps(0, 0, 100, 0.0)
    };
    let mut own = vec![coarse, steps(0, 1, 100, 0.5), steps(0, 2, 100, 0.5), steps(0, 3, 100, 0.9)];
    own.push(StoredChannel { kind: 8, ..still(0, 2, &[]) });
    let id = block_id(&template(), SYS + 0x300, "body").unwrap();
    let block = OldBlock { layout: Layout::Rdr2, slot: 0, start: 0, frames: 100, channels: own, id, known: true };
    let read = |channels: &[StoredChannel], f: usize| {
        let of = |c: usize| channels.iter().find(|s| s.component == c && s.kind != 8).unwrap().values(100).unwrap()[f];
        normalize([of(0), of(1), of(2), of(3)])
    };
    let mut old = moving(100);
    old.values[0] = (0..100).map(|f| read(&block.channels, f)).collect();
    let mut new = old.clone();
    new.values[0][5] = normalize([0.31, 0.5, 0.5, 0.9]);
    let written = track(0, &new, &block, &change(&old, &new, 0, &block)).unwrap();
    for f in (0..100).filter(|f| *f != 5) {
        let (a, b) = (read(&written, f), old.values[0][f]);
        assert!((0..4).all(|c| (a[c] - b[c]).abs() < 3e-6), "frame {f}: {a:?} {b:?}");
    }
}

/// Writes a rotation stored as four floats with the frames `changed` a little off and all their signs turned, and
/// checks that no two neighbours have other signs.
fn check_signs(layout: Layout, changed: &[usize]) {
    let own: Vec<StoredChannel> = [0.1, 0.5, 0.5, 0.7].iter().enumerate().map(|(c, &v)| steps(0, c, 100, v)).collect();
    let id = block_id(&template(), SYS + 0x300, "body").unwrap();
    let block = OldBlock { layout, slot: 0, start: 0, frames: 100, channels: own, id, known: true };
    let read = |channels: &[StoredChannel], f: usize| {
        normalize([0, 1, 2, 3].map(|c| channels.iter().find(|s| s.component == c).unwrap().values(100).unwrap()[f]))
    };
    let mut old = moving(100);
    old.values[0] = (0..100).map(|f| read(&block.channels, f)).collect();
    let mut new = old.clone();
    for &f in changed {
        let [x, y, z, w] = old.values[0][f];
        new.values[0][f] = normalize([-x - 0.02, -y, -z, -w]);
    }
    let written = track(0, &new, &block, &change(&old, &new, 0, &block)).unwrap();
    assert_eq!(written.len(), 4);
    for f in 0..100 {
        let (back, given) = (read(&written, f), new.values[0][f]);
        assert!(rotation_error(back, given).1 < 1e-5, "frame {f}: {back:?} for {given:?}");
        let along: f32 = back.iter().zip(old.values[0][f]).map(|(a, b)| a * b).sum();
        assert!(along > 0.9, "{changed:?}, frame {f}: {back:?} has another sign than its neighbours");
    }
}

#[test]
fn changed_rotations_of_four_floats_take_the_sign_of_their_neighbours_in_rdr2() {
    [vec![5], vec![5, 6, 7], vec![0, 1], vec![99], (0..100).collect()]
        .iter()
        .for_each(|c| check_signs(Layout::Rdr2, c));
}

#[test]
fn changed_rotations_of_four_floats_take_the_sign_of_their_neighbours_in_gta5() {
    [vec![5], vec![5, 6, 7], vec![0, 1], vec![99], (0..100).collect()]
        .iter()
        .for_each(|c| check_signs(Layout::GtaV, c));
}

#[test]
fn a_rotation_whose_derived_component_is_near_zero_reads_back_as_given() {
    let res = dictionary(&[100]);
    let old = body(&res);
    for w in [0.0, 0.001, -0.001, 0.004, 0.02, -0.02, -0.3, -0.9] {
        let turned = normalize([0.6, 0.79, 0.05, w]);
        let new = body(&edited(&res, |a| a.values[0][5] = turned).unwrap());
        let (angle, component) = rotation_error(new.values[0][5], turned);
        assert!(angle <= MAX_ANGLE && component <= MAX_COMPONENT, "w {w}: {angle} degrees, {component}");
        let others = (0..100).filter(|&f| f != 5);
        let far = others.map(|f| rotation_error(new.values[0][f], old.values[0][f]).1).fold(0.0, f64::max);
        assert!(far < 1e-6, "w {w}: {far}");
    }
    // Written as a whole too.
    let mut turning = moving(8);
    turning.values[0] = (0..8).map(|f| normalize([0.6, 0.79, 0.05, f as f32 * 1e-3 - 4e-3])).collect();
    assert!(write_rdr2(&template(), &Edit { animations: vec![turning], ..Default::default() }).is_ok());
}

#[test]
fn a_rotation_is_as_far_off_as_its_angle() {
    let half = 0.05f32.to_radians();
    let (still, turned) = ([0.0, 0.0, 0.0, 1.0], [half.sin(), 0.0, 0.0, half.cos()]);
    assert!((rotation_error(still, turned).0 - 0.1).abs() < 1e-4);
    assert_eq!(rotation_error(turned, turned.map(|c| -c)), (0.0, 0.0));
}

#[test]
fn a_changed_channel_keeps_its_other_values_to_the_bit() {
    let stored = steps(1, 0, 100, 0.3);
    let mut values = stored.values(100).unwrap();
    values[7] = 0.312_345_6;
    let changed: Vec<bool> = (0..100).map(|f| f == 7).collect();
    let new = in_its_steps(&stored, &values, &changed, FINE).unwrap().values(100).unwrap();
    assert!((new[7] - values[7]).abs() <= 1e-6);
    assert!((0..100).filter(|&f| f != 7).all(|f| new[f].to_bits() == values[f].to_bits()));
}
