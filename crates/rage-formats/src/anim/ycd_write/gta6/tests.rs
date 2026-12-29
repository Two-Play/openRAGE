use super::super::block::MOVER_HASHES;
use super::*;
use crate::clip6::tests::dictionary;

/// The dictionary `test@dictionary`: the clip `sit` plays the animations `hash_00000001` (5 frames) and
/// `hash_00000002` (2 frames), each the rotation of a bone.
fn sample() -> Resource {
    let mut res = dictionary();
    // The keys of the animations.
    res.system[0x270] = 1;
    res.system[0x290] = 2;
    // And in the layers of the clip.
    res.system[0x2D8] = 1;
    res.system[0x310] = 2;
    res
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
    assert_eq!(new.u64(SYS + 0x480).unwrap(), SYS + res.system.len() as u64);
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
    let bytes = new_block(&first, &new, (0, 9), |_| false).unwrap().encode(&tracks).unwrap();
    let res = Resource { version: 0, system: bytes.clone(), graphics: Vec::new() };
    let block = Block6::read(&res, SYS, 4).unwrap();
    assert_eq!(block.encode(&tracks).unwrap(), bytes);
    // Three channels for the position, four for the rotation, the made one with them.
    assert_eq!((bytes[0x1E], bytes[0x1F]), (11, 0x34));
    let refs = res.u32(SYS + 0x10).unwrap() as usize;
    assert_eq!((bytes.len() - refs, bytes[refs + 6 * 6]), (7 * 6, 7));
    // The other tracks stay as they are when one is changed.
    let kept = new_block(&block, &new, (0, 9), |k| k != 3).unwrap().encode(&tracks).unwrap();
    assert_eq!(kept, bytes);
}

#[test]
fn the_check_finds_blocks_that_are_laid_out_otherwise() {
    // (The made blocks leave out what the reader does not need.)
    let res = sample();
    assert!(check(&res, Kind::Clips).unwrap_err().to_string().contains("block 0 is another one"));
    let mut out = Appender { system: res.system.clone() };
    for target in animations(&res, Kind::Clips).unwrap() {
        let old = frames_of(&res, &target).unwrap();
        rewrite(&mut out, &res, &target, &old, &blocks_of(&res, target.at, 1).unwrap()).unwrap();
    }
    let whole = Resource { system: out.system, ..res };
    let found = check(&whole, Kind::Clips).unwrap();
    assert_eq!((found.animations, found.blocks), (2, 2));
}
