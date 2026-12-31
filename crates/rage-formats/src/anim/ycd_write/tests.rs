use super::block::{MOVER_POSITION, QUANTIZE_FLOAT, STATIC_FLOAT, canonical};
use super::*;
use crate::clip::RDR2_VERSION;

const OLD: &str = "walk";

struct Memory(Vec<u8>);

impl Memory {
    fn put(&mut self, at: usize, bytes: &[u8]) {
        self.0[at..at + bytes.len()].copy_from_slice(bytes);
    }
    fn u16(&mut self, at: usize, v: u16) {
        self.put(at, &v.to_le_bytes());
    }
    fn u32(&mut self, at: usize, v: u32) {
        self.put(at, &v.to_le_bytes());
    }
    fn pointer(&mut self, at: usize, to: usize) {
        self.put(at, &(SYS + to as u64).to_le_bytes());
    }
}

fn track(bone: u16, format: u8, kind: u8) -> BoneTrack {
    BoneTrack { bone, format, track: kind, ..Default::default() }
}

/// The template's tracks: a bone's rotation and position, the mover's
/// position and a float.
fn tracks() -> Vec<BoneTrack> {
    vec![track(10, 1, 1), track(10, 0, 0), track(0, 0, MOVER_POSITION), track(20, 2, 33)]
}

/// A dictionary of one animation (`body`) and one clip (`move`) with one
/// part of one layer that has a time remapping.
pub(super) fn template() -> Resource {
    let mut m = Memory(vec![0; 0x800]);
    // Root: pages info, clip map (3 buckets), name hash, animation dictionaries.
    m.pointer(0x08, 0x90);
    m.pointer(0x48, 0x100);
    m.u16(0x50, 3);
    m.u32(0x68, joaat(OLD));
    m.pointer(0x70, 0x120);
    m.u16(0x78, 1);
    let key = u64::from(joaat(OLD)) << 32 | u64::from(joaat("move"));
    m.pointer(0x100 + (key % 3) as usize * 8, 0x140);
    m.put(0x140, &key.to_le_bytes());
    m.pointer(0x148, 0x200);
    // The dictionary: its map of one animation.
    m.pointer(0x120, 0x160);
    m.u32(0x128, joaat("walk-0"));
    m.pointer(0x160 + 0x48, 0x1D0);
    m.u16(0x160 + 0x50, 1);
    m.pointer(0x1D0, 0x1E0);
    m.u32(0x1E0, joaat("body"));
    m.pointer(0x1E8, 0x300);
    // The clip.
    m.u32(0x200 + 0x20, 2);
    m.pointer(0x200 + 0x28, 0x290);
    m.put(0x290, b"pack:/move.clip\0");
    m.pointer(0x200 + 0x68, 0x2A0);
    m.u16(0x200 + 0x70, 1);
    m.pointer(0x2A0, 0x2C0);
    m.u16(0x2A8, 1);
    m.pointer(0x2C0, 0x300);
    m.pointer(0x2C0 + 0x10, 0x290);
    m.u16(0x2C0 + 0x18, 3);
    // The animation: name, one sequence block, tracks.
    m.pointer(0x300 + 0x30, 0x3A0);
    m.put(0x3A0, b"pack:/body.anim\0");
    m.pointer(0x300 + 0x50, 0x3C0);
    m.u16(0x300 + 0x58, 1);
    m.pointer(0x300 + 0x60, 0x3D0);
    m.u16(0x300 + 0x68, 4);
    m.pointer(0x3C0, 0x400);
    for (i, t) in tracks().iter().enumerate() {
        m.u32(0x3D0 + i * 4, u32::from(t.bone) | u32::from(t.format) << 16 | u32::from(t.track) << 24);
    }
    // The old block: no channels, ten counts of zero.
    m.u32(0x404, 20);
    m.u32(0x400, 0x1234_5678);
    m.u16(0x414, 1);
    m.put(0x41E, &[KINDS as u8, 0]);
    Resource { version: RDR2_VERSION, system: m.0, graphics: Vec::new() }
}

/// Frames that move the bone and the mover; the float stays.
pub(super) fn moving(frames: usize) -> NewAnimation {
    let at = |f: usize| f as f32 / frames as f32;
    let rotation = (0..frames).map(|f| canonical([at(f), 0.2, 0.0, 0.9])).collect();
    let position = (0..frames).map(|_| [1.0, 2.0, 3.0, 0.0]).collect();
    let mover = (0..frames).map(|f| [at(f) * 5.0, 0.0, -at(f), 0.0]).collect();
    let float = (0..frames).map(|_| [0.5, 0.0, 0.0, 0.0]).collect();
    NewAnimation {
        name: "body".into(),
        duration: (frames - 1) as f32 / 30.0,
        tracks: tracks(),
        values: vec![rotation, position, mover, float],
        single: Vec::new(),
    }
}

fn check_values(res: &Resource, new: &NewAnimation) {
    let dict = parse_ycd(res).unwrap();
    assert_eq!(difference(new, &dict.animations[0]), None);
}

#[test]
fn new_frames_and_names_read_back() {
    let new = moving(40);
    let edit = Edit {
        name: Some("my_dict".into()),
        animations: vec![new.clone()],
        clips: vec![NewClip {
            name: "wave".into(),
            parts: vec![NewPart {
                duration: new.duration,
                layers: vec![NewLayer { animation: None, start: 0.0, end: new.duration, rate: 1.0, keep_remap: false }],
            }],
        }],
    };
    let written = write_rdr2(&template(), &edit).unwrap();
    check_values(&written, &new);
    let dict = parse_ycd(&written).unwrap();
    assert_eq!((dict.clips[0].name.as_str(), dict.animations[0].frames), ("wave", 40));
    assert_eq!(dict.animations[0].frames_per_block, 47);
    assert!((dict.clips[0].duration() - 1.3).abs() < 1e-6);
    // The name hashes and the clip map follow the new names.
    assert_eq!(written.u32(SYS + 0x68).unwrap(), joaat("my_dict"));
    assert_eq!(written.u32(written.u64(SYS + 0x70).unwrap() + 8).unwrap(), joaat("my_dict-0"));
    let key = u64::from(joaat("my_dict")) << 32 | u64::from(joaat("wave"));
    let entry = written.u64(written.u64(SYS + 0x48).unwrap() + key % 3 * 8).unwrap();
    assert_eq!(written.u64(entry).unwrap(), key);
    // The time remapping of the layer is gone.
    assert_eq!(written.u64(SYS + 0x2C0 + 0x10).unwrap(), 0);
    // The block keeps the template's hash and refers to the mover's channels.
    let block = written.u64(written.u64(SYS + 0x300 + 0x50).unwrap()).unwrap();
    assert_eq!(written.u32(block).unwrap(), 0x1234_5678);
    assert_eq!(written.u8(block + 0x1F).unwrap(), 0x30);
}

#[test]
fn a_single_float_track_stays_one() {
    let mut new = moving(8);
    new.single = vec![0];
    new.values[0] = vec![[0.25, 0.0, 0.0, 0.0]; 8];
    let block =
        encode_block(&new.tracks, &new.values, &new.single, 8, &BlockId { hash: 0, unknown: 1, kinds: 10 }, KINDS)
            .unwrap();
    let frame_offset = u32::from_le_bytes(block[0x0C..0x10].try_into().unwrap()) as usize;
    let frame_len = usize::from(u16::from_le_bytes(block[0x18..0x1A].try_into().unwrap()));
    let counts = 32 + frame_offset + frame_len * 8;
    assert_eq!(block[counts], 0, "no static quaternion");
    assert_eq!(block[counts + 2 * STATIC_FLOAT], 2, "the single track and the float");
}

#[test]
fn tracks_of_two_floats_keep_both() {
    let tracks = [track(1, 3, 25), track(2, 3, 25)];
    let still = vec![[0.25, 0.5, 0.0, 0.0]; 4];
    let moving = (0..4).map(|f| [f as f32, -(f as f32), 0.0, 0.0]).collect();
    let id = BlockId { hash: 0, unknown: 1, kinds: 10 };
    let block = encode_block(&tracks, &[still, moving], &[], 4, &id, KINDS).unwrap();
    let frame_offset = u32::from_le_bytes(block[0x0C..0x10].try_into().unwrap()) as usize;
    let frame_len = usize::from(u16::from_le_bytes(block[0x18..0x1A].try_into().unwrap()));
    let counts = 32 + frame_offset + frame_len * 4;
    assert_eq!((block[counts + 2 * STATIC_FLOAT], block[counts + 2 * QUANTIZE_FLOAT]), (2, 2));
    // Each kind is padded to four items with a track that is not there.
    let items: Vec<u16> =
        block[counts + 20..counts + 36].chunks(2).map(|b| u16::from_le_bytes(b.try_into().unwrap())).collect();
    assert_eq!(items, [0, 1, 8, 8, 4, 5, 8, 8]);
}

#[test]
fn what_does_not_fit_the_template_is_refused() {
    let edit = |animation: NewAnimation| Edit { animations: vec![animation], ..Default::default() };
    let other = NewAnimation { name: "other".into(), ..moving(4) };
    assert!(write_rdr2(&template(), &edit(other)).map(|_| ()).unwrap_err().to_string().contains("body"));
    let mut fewer = moving(4);
    fewer.tracks.pop();
    fewer.values.pop();
    assert!(write_rdr2(&template(), &edit(fewer)).is_err());
    let mut uneven = moving(4);
    uneven.values[1].pop();
    assert!(write_rdr2(&template(), &edit(uneven)).is_err());
    let mut broken = moving(4);
    broken.values[2][1][0] = f32::NAN;
    assert!(write_rdr2(&template(), &edit(broken)).is_err());
    let gta5 = Resource { version: 46, ..template() };
    assert!(write_rdr2(&gta5, &Edit::default()).map(|_| ()).is_err());
}

#[test]
fn a_rotation_of_nearly_unit_length_is_taken() {
    let write = |scale: f32| {
        let mut new = moving(4);
        new.values[0][1] = new.values[0][1].map(|c| c * scale);
        write_rdr2(&template(), &Edit { animations: vec![new], ..Default::default() })
    };
    // As far from unit length as rotations in the game's files are.
    for scale in [0.963, 0.9989, 1.03] {
        let written = write(scale).unwrap();
        check_values(&written, &moving(4));
    }
    for scale in [0.9, 1.1] {
        assert!(write(scale).map(|_| ()).unwrap_err().to_string().contains("add up to 1"));
    }
}

#[test]
fn rewriting_a_written_file_keeps_its_frames() {
    let new = moving(70);
    let written = write_rdr2(&template(), &Edit { animations: vec![new.clone()], ..Default::default() }).unwrap();
    assert_eq!(check_rewrite(&written).unwrap(), 1);
    let own = animations_of(&written).unwrap();
    assert_eq!((own[0].name.as_str(), own[0].values[0].len()), ("body", 70));
}

#[test]
fn xml_channels_become_frames() {
    let xml = r#"<?xml version="1.0"?>
<RDR2ClipDictionary>
 <Name>my_dict</Name>
 <Clips><Item type="Multi"><Name>pack:/wave.clip</Name><Parts><Item>
  <Duration value="0.1" />
  <Clips><Item><Animation>body</Animation><EndTime value="0.1" /><Speed value="1" /></Item></Clips>
 </Item></Parts></Item></Clips>
 <AnimDict><Animations><Item>
  <Name>body</Name><FrameCount value="2" /><Duration value="0.1" />
  <BoneIds>
   <Item><BoneId value="10" /><TrackId value="1" /><TypeId value="1" /></Item>
   <Item><BoneId value="20" /><TrackId value="33" /><TypeId value="2" /></Item>
  </BoneIds>
  <Sequences><Item><FrameCount value="2" /><Tracks>
   <Item><Channels>
    <Item type="QuantizeFloat"><Values>0 0.6</Values></Item>
    <Item type="StaticFloat"><Value value="0" /></Item>
    <Item type="StaticFloat"><Value value="0" /></Item>
    <Item type="CachedQuaternion1"><QuatIndex value="3" /></Item>
   </Channels></Item>
   <Item><Channels><Item type="StaticFloat"><Value value="7" /></Item></Channels></Item>
  </Tracks></Item></Sequences>
 </Item></Animations></AnimDict>
</RDR2ClipDictionary>"#;
    let edit = parse_xml(xml).unwrap();
    assert_eq!(edit.name.as_deref(), Some("my_dict"));
    let layer = &edit.clips[0].parts[0].layers[0];
    assert_eq!(layer.animation.as_deref(), Some("body"));
    assert_eq!((edit.clips[0].name.as_str(), layer.end, layer.keep_remap), ("wave", 0.1, false));
    let body = &edit.animations[0];
    assert_eq!(body.values[0][1], [0.6, 0.0, 0.0, 0.8]);
    assert_eq!((body.values[1].len(), body.single.clone()), (2, vec![1]));
    assert!(parse_xml("<Other />").is_err());
    assert!(parse_xml(&xml.replace("QuantizeFloat", "Unheard")).is_err());
}

/// An animation of one float track in sequences with the given frames.
fn float_xml(total: &str, sequences: &[&str]) -> String {
    let sequences: String = sequences
        .iter()
        .map(|values| {
            let frames = values.split(' ').count();
            format!(
                r#"<Item><FrameCount value="{frames}" /><Tracks><Item><Channels>
<Item type="QuantizeFloat"><Values>{values}</Values></Item></Channels></Item></Tracks></Item>"#
            )
        })
        .collect();
    format!(
        r#"<RDR2ClipDictionary><AnimDict><Animations><Item>
<Name>body</Name><FrameCount value="{total}" /><Duration value="1" />
<BoneIds><Item><BoneId value="20" /><TrackId value="33" /><TypeId value="2" /></Item></BoneIds>
<Sequences>{sequences}</Sequences></Item></Animations></AnimDict></RDR2ClipDictionary>"#
    )
}

fn floats_of(xml: &str) -> Vec<f32> {
    parse_xml(xml).unwrap().animations[0].values[0].iter().map(|v| v[0]).collect()
}

#[test]
fn a_frame_shared_by_two_sequences_is_read_once() {
    assert_eq!(floats_of(&float_xml("5", &["0 1 2", "2 3 4"])), [0.0, 1.0, 2.0, 3.0, 4.0]);
    assert_eq!(floats_of(&float_xml("4", &["0 1", "2 3"])), [0.0, 1.0, 2.0, 3.0]);
    assert!(parse_xml(&float_xml("7", &["0 1 2", "2 3 4"])).is_err());
}

#[test]
fn a_huge_frame_count_is_refused() {
    let xml = float_xml("4", &["0 1", "2 3"]).replace(r#"<FrameCount value="2" />"#, r#"<FrameCount value="1e30" />"#);
    assert!(parse_xml(&xml).is_err());
}

#[test]
fn channels_must_fit_the_type() {
    let float = float_xml("2", &["0 1"]);
    for format in ["0", "1", "3"] {
        let xml = float.replace(r#"<TypeId value="2" />"#, &format!(r#"<TypeId value="{format}" />"#));
        let error = parse_xml(&xml).unwrap_err().to_string();
        assert!(error.contains("do not fit"), "{error}");
    }
    let cached = float.replace("</Channels>", r#"<Item type="CachedQuaternion1" /></Channels>"#);
    assert!(parse_xml(&cached).is_err(), "a cached channel without QuatIndex");
}

#[test]
fn clip_timing_and_layer_names_are_checked() {
    let layer = NewLayer { animation: None, start: 0.0, end: 1.0, rate: 1.0, keep_remap: false };
    let write = |layer: NewLayer, duration: f32| {
        let parts = vec![NewPart { duration, layers: vec![layer] }];
        let edit = Edit { clips: vec![NewClip { name: OLD.into(), parts }], ..Default::default() };
        write_rdr2(&template(), &edit).map(|_| ())
    };
    assert!(write(layer.clone(), 1.0).is_ok());
    assert!(write(NewLayer { animation: Some("body".into()), ..layer.clone() }, 1.0).is_ok());
    assert!(write(NewLayer { animation: Some("other".into()), ..layer.clone() }, 1.0).is_err());
    assert!(write(NewLayer { start: f32::NAN, ..layer.clone() }, 1.0).is_err());
    assert!(write(NewLayer { end: f32::INFINITY, ..layer.clone() }, 1.0).is_err());
    assert!(write(NewLayer { rate: -1.0, ..layer.clone() }, 1.0).is_err());
    assert!(write(layer, -1.0).is_err());
}

#[test]
fn a_quaternion_with_four_floats_ignores_the_cached_channel() {
    let float = |v: &str| format!(r#"<Item type="StaticFloat"><Value value="{v}" /></Item>"#);
    let channels = ["0", "0", "0.6", "0.8"].map(float).concat()
        + r#"<Item type="CachedQuaternion2"><QuatIndex value="0" /></Item>"#;
    let xml = float_xml("1", &["0"])
        .replace(r#"<TypeId value="2" />"#, r#"<TypeId value="1" />"#)
        .replace(r#"<Item type="QuantizeFloat"><Values>0</Values></Item>"#, &channels);
    assert_eq!(parse_xml(&xml).unwrap().animations[0].values[0], [[0.0, 0.0, 0.6, 0.8]]);
}

/// A dictionary with frames in it.
fn moving_dictionary() -> Resource {
    let edit = Edit { animations: vec![moving(40)], ..Default::default() };
    write_rdr2(&template(), &edit).unwrap()
}

#[test]
fn the_xml_written_is_read_again_and_changes_nothing() {
    let res = moving_dictionary();
    let xml = to_xml(&res, None).unwrap();
    assert!(xml.contains("<Name>pack:/body.anim</Name>") && xml.contains("<Name>pack:/move.clip</Name>"), "{xml}");
    assert!(xml.contains("<Item type=\"StaticVector3\">") && xml.contains("<Item type=\"QuantizeFloat\">"));
    let same = write_rdr2(&res, &parse_xml(&xml).unwrap()).unwrap();
    assert!(same.system == res.system);
    assert_eq!(check_rewrite(&res).unwrap(), 1);
}

#[test]
fn changed_xml_changes_the_frames() {
    let res = moving_dictionary();
    let position = animations_of(&res).unwrap()[0].values[1][0];
    let value = |x: f32| format!("<Value x=\"{x}\" y=\"{}\" z=\"{}\" />", position[1], position[2]);
    let xml = to_xml(&res, None).unwrap();
    assert!(xml.contains(&value(position[0])), "{xml}");
    let changed = xml.replacen(&value(position[0]), &value(7.5), 1);
    let new = write_rdr2(&res, &parse_xml(&changed).unwrap()).unwrap();
    let values = &animations_of(&new).unwrap()[0].values;
    assert!(values[1].iter().all(|v| (v[0] - 7.5).abs() < 1e-3), "{:?}", values[1][0]);
}

#[test]
fn a_dictionary_as_xml_reads_back_into_itself() {
    let mut new = moving(20);
    new.values[1] = vec![[1.5, 0.0, 0.0, 0.0]; 20];
    new.single = vec![1];
    let layer = NewLayer { animation: None, start: 0.0, end: new.duration, rate: 1.0, keep_remap: true };
    let parts = vec![NewPart { duration: new.duration, layers: vec![layer] }];
    let edit = Edit { animations: vec![new], clips: vec![NewClip { name: OLD.into(), parts }], name: None };
    let written = write_rdr2(&template(), &edit).unwrap();

    let read = parse_xml(&to_xml(&written, Some("a<b")).unwrap()).unwrap();
    assert_eq!(read.name.as_deref(), Some("a<b"));
    assert_eq!((read.clips[0].name.as_str(), read.animations[0].name.as_str()), (OLD, "body"));
    assert!(read.clips[0].parts[0].layers[0].keep_remap, "the template's time remapping stays");
    assert_eq!(read.animations[0].single, [1, 3]);
    assert_eq!(read.animations[0].values[0].len(), 20);
    let again = write_rdr2(&written, &Edit { name: None, ..read }).unwrap();
    assert_eq!(parse_ycd(&again).unwrap().clips[0].parts.len(), 1);
    assert_eq!(check_rewrite(&again).unwrap(), 1);
}

#[test]
fn a_rotation_stored_as_one_float_is_unchanged_by_its_xml() {
    let mut new = moving(8);
    new.single = vec![0];
    new.values[0] = vec![[0.25, 0.0, 0.0, 0.0]; 8];
    let res = write_rdr2(&template(), &Edit { animations: vec![new], ..Default::default() }).unwrap();
    let edit = parse_xml(&to_xml(&res, None).unwrap()).unwrap();
    assert!(edit.animations[0].single.contains(&0));
    assert!(write_rdr2(&res, &edit).unwrap().system == res.system);
    assert_eq!(check_rewrite(&res).unwrap(), 1);
}

#[test]
fn a_zero_that_changes_its_sign_is_kept() {
    let mut new = moving(4);
    new.values[1].iter_mut().for_each(|v| v[0] = 0.0);
    new.values[1][2][0] = -0.0;
    let xml = export::dictionary(RDR2_ROOT, None, &[], std::slice::from_ref(&new)).unwrap();
    assert!(is_unchanged(&new, &parse_xml(&xml).unwrap().animations[0]));
}

/// The animation dictionary inside [`template`] as a file of its own.
fn animations_only() -> Resource {
    let mut res = template();
    res.version = RDR2_ANIMATIONS;
    let map: [u8; 0x0A] = res.system[0x160 + 0x48..][..0x0A].try_into().unwrap();
    res.system[0x48..0x52].copy_from_slice(&map);
    res
}

#[test]
fn an_animation_dictionary_takes_frames_but_no_clips_or_name() {
    let res = animations_only();
    let new = moving(40);
    let edit = Edit { animations: vec![new.clone()], ..Default::default() };
    let written = write_rdr2(&res, &edit).unwrap();
    check_values(&written, &new);
    let dict = parse_ycd(&written).unwrap();
    assert_eq!((dict.clips.len(), dict.clips[0].name.as_str()), (1, "body"));
    let xml = to_xml(&written, None).unwrap();
    assert!(!xml.contains("<Clips>\n<Item"), "{xml}");
    assert_eq!(write_rdr2(&written, &parse_xml(&xml).unwrap()).unwrap().system, written.system);
    assert_eq!(check_rewrite(&written).unwrap(), 1);
    let named = Edit { name: Some("other".into()), ..Default::default() };
    assert!(write_rdr2(&res, &named).is_err());
    let clip = NewClip { name: "a".into(), parts: Vec::new() };
    assert!(write_rdr2(&res, &Edit { clips: vec![clip], ..Default::default() }).is_err());
}
