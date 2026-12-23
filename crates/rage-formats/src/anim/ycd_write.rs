//! Writing clip dictionaries (`.ycd`) of Red Dead Redemption 2: new frames for
//! the animations of an existing dictionary.
//!
//! The template's memory stays as it is, at the same addresses; each replaced
//! animation gets one new sequence block, appended to the system segment (the
//! old blocks stay in the file, unused). Track lists, signatures, tags and
//! every other field stay the template's.
//!
//! A sequence block (layout measured on the game's files):
//!
//! * header: `0x00` hash, `0x04` data length, `0x0C` offset of the frames in
//!   the data, `0x10` offset of the root motion references from the header,
//!   `0x16` frames, `0x18` bytes per frame, `0x1A` indirect table words,
//!   `0x1C` bits of the quantized values of a frame, `0x1E` channel kinds,
//!   `0x1F` root motion references (position count in the high nibble,
//!   rotation count in the low one);
//! * data: channel parameters, frames, one channel count per kind, the channel
//!   items (track `<< 2 |` component, each kind padded to four), then the root
//!   motion references (kind, component, parameter offset in words, bit in the
//!   frame) of the mover tracks.
//!
//! The dictionary is found by name: its hash is in the root, in the keys of
//! the clip map and (as `<name>-<n>`) with each animation dictionary.

use rage_core::hash::joaat;
use rage_resource::{Resource, ResourceError};

use super::clip::{Animation, BoneTrack, RDR2_VERSION, bad, map_objects, parse_ycd_rdr2};
use crate::collision::ybn_write::{Appender, finish_pages};

mod xml;

pub use xml::parse_xml;

const SYS: u64 = Resource::ROOT;
/// Channel kinds of a sequence block.
const KINDS: usize = 10;
const STATIC_QUATERNION: usize = 0;
const STATIC_VECTOR3: usize = 1;
const STATIC_FLOAT: usize = 2;
const QUANTIZE_FLOAT: usize = 4;
const CACHED_QUATERNION: usize = 7;
/// Track kinds of the mover's position and rotation.
const MOVER_POSITION: u8 = 5;
const MOVER_ROTATION: u8 = 6;
/// Values closer than this are one static value.
const STATIC_TOLERANCE: f32 = 1e-5;
/// The step quantized values get, unless their range needs a coarser one.
const PRECISION: f64 = 1e-4;
const MAX_VALUE_BITS: u32 = 24;
const MAX_FRAMES: usize = 0xFFF0;
/// Size of a layer of a clip's part.
const LAYER: u64 = 0x38;
/// Size of a part of a clip.
const PART: u64 = 0x18;

/// New content for a clip dictionary.
#[derive(Debug, Clone, Default)]
pub struct Edit {
    /// The dictionary's new name (the file's name without `.ycd`).
    pub name: Option<String>,
    pub animations: Vec<NewAnimation>,
    pub clips: Vec<NewClip>,
}

/// New frames of one animation of the template.
#[derive(Debug, Clone)]
pub struct NewAnimation {
    /// The template animation's name.
    pub name: String,
    pub duration: f32,
    /// The tracks, which must be the template's in the same order.
    pub tracks: Vec<BoneTrack>,
    /// `values[track][frame]`, as [`Animation::value`] gives them.
    pub values: Vec<Vec<[f32; 4]>>,
    /// The tracks stored as one static float whatever their format, as
    /// exporters give some of the facial tracks.
    pub single: Vec<usize>,
}

/// New name and timing of one clip of the template.
#[derive(Debug, Clone)]
pub struct NewClip {
    /// Without `pack:/` and `.clip`.
    pub name: String,
    pub parts: Vec<NewPart>,
}

#[derive(Debug, Clone)]
pub struct NewPart {
    pub duration: f32,
    pub layers: Vec<NewLayer>,
}

#[derive(Debug, Clone, Copy)]
pub struct NewLayer {
    pub start: f32,
    pub end: f32,
    pub rate: f32,
    /// Keep the template's time remapping of this layer (else it is removed).
    pub keep_remap: bool,
}

/// One channel to write: its item, parameters and value per frame.
struct Channel {
    track: usize,
    component: usize,
    kind: usize,
    params: Vec<u8>,
    bits: u32,
    frames: Vec<u32>,
}

fn params_of(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn fixed(track: usize, kind: usize, values: &[f32]) -> Channel {
    Channel { track, component: 0, kind, params: params_of(values), bits: 0, frames: Vec::new() }
}

/// A float channel with the values as steps above their minimum.
fn quantized(track: usize, component: usize, values: &[f32]) -> Channel {
    let min = values.iter().copied().fold(f32::INFINITY, f32::min);
    let max = values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let range = f64::from(max) - f64::from(min);
    let bits = if range <= 0.0 { 1 } else { ((range / PRECISION + 1.0).log2().ceil() as u32).clamp(1, MAX_VALUE_BITS) };
    let top = (1u32 << bits) - 1;
    let quantum = if range <= 0.0 { PRECISION as f32 } else { (range / f64::from(top)) as f32 };
    let frames = values.iter().map(|v| (((v - min) / quantum).round().max(0.0) as u32).min(top)).collect();
    let mut params = bits.to_le_bytes().to_vec();
    params.extend(params_of(&[quantum, min]));
    Channel { track, component, kind: QUANTIZE_FLOAT, params, bits, frames }
}

fn is_static(values: &[[f32; 4]], components: usize) -> bool {
    values.iter().all(|v| (0..components).all(|c| (v[c] - values[0][c]).abs() <= STATIC_TOLERANCE))
}

/// The quaternion of unit length with a positive w (which is not stored).
fn canonical(q: [f32; 4]) -> [f32; 4] {
    let length = q.iter().map(|c| c * c).sum::<f32>().sqrt();
    if length < 1e-6 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let sign = if q[3] < 0.0 { -1.0 } else { 1.0 };
    q.map(|c| sign * c / length)
}

fn column(values: &[[f32; 4]], c: usize) -> Vec<f32> {
    values.iter().map(|v| v[c]).collect()
}

/// A quaternion: one static value, or three floats and the derived w.
fn quaternion_channels(out: &mut Vec<Channel>, track: usize, values: &[[f32; 4]]) {
    let q: Vec<[f32; 4]> = values.iter().map(|&v| canonical(v)).collect();
    if is_static(&q, 4) {
        out.push(fixed(track, STATIC_QUATERNION, &q[0][..3]));
        return;
    }
    out.extend((0..3).map(|c| quantized(track, c, &column(&q, c))));
    let cached = fixed(track, CACHED_QUATERNION, &[]);
    out.push(Channel { component: 3, ..cached });
}

/// A track of one, two or three floats.
fn float_channels(out: &mut Vec<Channel>, track: usize, components: usize, values: &[[f32; 4]]) {
    if !is_static(values, components) {
        out.extend((0..components).map(|c| quantized(track, c, &column(values, c))));
    } else if components == 3 {
        out.push(fixed(track, STATIC_VECTOR3, &values[0][..3]));
    } else {
        out.extend((0..components).map(|c| Channel { component: c, ..fixed(track, STATIC_FLOAT, &values[0][c..=c]) }));
    }
}

/// How many floats a value of a track format has.
fn components_of(format: u8) -> Result<usize, ResourceError> {
    match format {
        0 => Ok(3),
        1 => Ok(4),
        2 => Ok(1),
        3 => Ok(2),
        other => Err(bad(format!("tracks of format {other} cannot be written"))),
    }
}

/// Adds the channels of one track.
fn track_channels(out: &mut Vec<Channel>, track: usize, format: u8, values: &[[f32; 4]]) -> Result<(), ResourceError> {
    match components_of(format)? {
        4 => quaternion_channels(out, track, values),
        components => float_channels(out, track, components, values),
    }
    Ok(())
}

/// What of a sequence block stays the template's.
struct BlockId {
    hash: u32,
    unknown: u16,
    kinds: u8,
}

/// Where the parameters and the frame bits of a channel are.
struct Place {
    param_word: usize,
    bit: usize,
}

fn set_bits(data: &mut [u8], at: usize, bits: u32, value: u32) {
    for i in 0..bits as usize {
        data[(at + i) / 8] |= (((value >> i) & 1) as u8) << ((at + i) % 8);
    }
}

fn frame_data(channels: &[Channel], places: &[Place], frames: usize, frame_len: usize) -> Vec<u8> {
    let mut out = vec![0u8; frame_len * frames];
    for (channel, place) in channels.iter().zip(places).filter(|(c, _)| c.bits > 0) {
        for (frame, &value) in channel.frames.iter().enumerate() {
            set_bits(&mut out, frame * frame_len * 8 + place.bit, channel.bits, value);
        }
    }
    out
}

/// The count of each kind, then the items.
fn channel_list(channels: &[Channel]) -> Vec<u8> {
    let count = |kind: usize| channels.iter().filter(|c| c.kind == kind).count();
    let mut out: Vec<u8> = (0..KINDS).flat_map(|k| (count(k) as u16).to_le_bytes()).collect();
    for kind in 0..KINDS {
        for c in channels.iter().filter(|c| c.kind == kind) {
            out.extend(((c.track << 2 | c.component) as u16).to_le_bytes());
        }
        out.resize(out.len() + (count(kind).wrapping_neg() % 4) * 2, 0);
    }
    out
}

/// The references to the channels of the mover's tracks of one kind.
fn mover_refs(channels: &[Channel], places: &[Place], tracks: &[BoneTrack], kind: u8) -> Vec<[u8; 6]> {
    channels
        .iter()
        .zip(places)
        .filter(|(c, _)| c.kind != CACHED_QUATERNION && tracks[c.track].track == kind)
        .map(|(c, p)| {
            let mut r = [c.kind as u8, c.component as u8, 0, 0, 0, 0];
            r[2..4].copy_from_slice(&(p.param_word as u16).to_le_bytes());
            r[4..6].copy_from_slice(&(if c.bits > 0 { p.bit as u16 } else { 0 }).to_le_bytes());
            r
        })
        .collect()
}

/// The channels of every track, in the order of their kinds (which parameters and frame bits follow).
fn channels_of(
    tracks: &[BoneTrack],
    values: &[Vec<[f32; 4]>],
    single: &[usize],
) -> Result<Vec<Channel>, ResourceError> {
    let mut channels = Vec::new();
    for (i, (track, v)) in tracks.iter().zip(values).enumerate() {
        match v.first() {
            Some(value) if single.contains(&i) => channels.push(fixed(i, STATIC_FLOAT, &value[..1])),
            _ => track_channels(&mut channels, i, track.format, v)?,
        }
    }
    channels.sort_by_key(|c| c.kind);
    Ok(channels)
}

/// The parameters of all channels, where each channel is, and the bits of a frame.
fn layout(channels: &[Channel]) -> (Vec<u8>, Vec<Place>, usize) {
    let mut params = Vec::new();
    let mut bit = 0;
    let places = channels
        .iter()
        .map(|c| {
            let place = Place { param_word: params.len() / 4, bit };
            params.extend_from_slice(&c.params);
            bit += c.bits as usize;
            place
        })
        .collect();
    (params, places, bit)
}

/// One sequence block holding every frame.
fn encode_block(
    tracks: &[BoneTrack],
    values: &[Vec<[f32; 4]>],
    single: &[usize],
    frames: usize,
    id: &BlockId,
) -> Result<Vec<u8>, ResourceError> {
    let channels = channels_of(tracks, values, single)?;
    let (params, places, bit) = layout(&channels);
    let frame_len = bit.div_ceil(32) * 4;
    let positions = mover_refs(&channels, &places, tracks, MOVER_POSITION);
    let rotations = mover_refs(&channels, &places, tracks, MOVER_ROTATION);
    // Track numbers have 14 bits, offsets 16, each count of references 4.
    let limits = [
        (tracks.len(), 0x3FFF),
        (bit, usize::from(u16::MAX)),
        (params.len() / 4, usize::from(u16::MAX)),
        (positions.len(), 15),
        (rotations.len(), 15),
    ];
    if limits.iter().any(|&(value, limit)| value > limit) {
        return Err(bad("an animation too big for one sequence block"));
    }

    let mut data = params;
    let frame_offset = data.len();
    data.extend(frame_data(&channels, &places, frames, frame_len));
    data.extend(channel_list(&channels));
    let refs_offset = 32 + data.len();
    data.extend(positions.iter().chain(&rotations).flatten());

    let mut out = Vec::with_capacity(32 + data.len());
    for word in [id.hash, data.len() as u32, 0, frame_offset as u32, refs_offset as u32] {
        out.extend(word.to_le_bytes());
    }
    for half in [id.unknown, frames as u16, frame_len as u16, 0, bit as u16] {
        out.extend(half.to_le_bytes());
    }
    out.extend([id.kinds, (positions.len() << 4 | rotations.len()) as u8]);
    out.extend(data);
    Ok(out)
}

/// An animation of the template: its address, map key and name.
struct Target {
    at: u64,
    hash: u32,
    name: String,
}

/// The animation dictionaries embedded in the file.
fn animation_dicts(res: &Resource) -> Result<Vec<u64>, ResourceError> {
    let list = res.u64(SYS + 0x70)?;
    let count = res.u16(SYS + 0x78)?.min(256) as u64;
    (0..count).map(|i| res.u64(list + i * 16)).collect()
}

/// The entries of a hash map: their address and key.
fn map_entries(res: &Resource, buckets: u64, count: u16) -> Result<Vec<(u64, u64)>, ResourceError> {
    let mut out = Vec::new();
    for b in 0..u64::from(count) {
        let mut entry = res.u64(buckets + b * 8)?;
        while entry != 0 && out.len() < 100_000 {
            out.push((entry, res.u64(entry)?));
            entry = res.u64(entry + 0x10)?;
        }
    }
    Ok(out)
}

/// The name of an animation or clip without `pack:/` and its extension.
fn short_name(name: &str) -> &str {
    let name = name.strip_prefix("pack:/").unwrap_or(name);
    name.strip_suffix(".anim").or_else(|| name.strip_suffix(".clip")).unwrap_or(name)
}

fn target_of(res: &Resource, at: u64, key: u64) -> Result<Target, ResourceError> {
    let pointer = res.u64(at + 0x30)?;
    let name = if pointer != 0 { res.string(pointer).unwrap_or_default() } else { String::new() };
    Ok(Target { at, hash: key as u32, name: short_name(&name).to_owned() })
}

/// Adds the animations of one dictionary not listed yet.
fn dict_targets(res: &Resource, dict: u64, out: &mut Vec<Target>) -> Result<(), ResourceError> {
    let (buckets, count) = (res.u64(dict + 0x48)?, res.u16(dict + 0x50)?);
    for (entry, key) in map_entries(res, buckets, count)? {
        let at = res.u64(entry + 0x08)?;
        if at != 0 && !out.iter().any(|t| t.at == at) {
            out.push(target_of(res, at, key)?);
        }
    }
    Ok(())
}

fn targets(res: &Resource) -> Result<Vec<Target>, ResourceError> {
    let mut out = Vec::new();
    for dict in animation_dicts(res)?.into_iter().filter(|&d| d != 0) {
        dict_targets(res, dict, &mut out)?;
    }
    Ok(out)
}

fn put(out: &mut Appender, at: u64, bytes: &[u8]) -> Result<(), ResourceError> {
    let start = at.checked_sub(SYS).map(|a| a as usize);
    let slot = start.and_then(|a| out.system.get_mut(a..a + bytes.len()));
    slot.ok_or_else(|| bad("a field outside the file"))?.copy_from_slice(bytes);
    Ok(())
}

/// The frames of a new animation, after checking it against the template's tracks.
fn check_animation(template: &Animation, new: &NewAnimation) -> Result<usize, ResourceError> {
    let key = |t: &BoneTrack| (t.bone, t.format, t.track);
    let same =
        template.tracks.len() == new.tracks.len() && template.tracks.iter().map(key).eq(new.tracks.iter().map(key));
    if !same || new.values.len() != new.tracks.len() {
        return Err(bad(format!(
            "{}: the tracks (bone, format, kind) must be the template's, in the same order",
            new.name
        )));
    }
    let frames = new.values.first().map_or(0, Vec::len);
    let complete = new.values.iter().all(|v| v.len() == frames);
    if !(1..=MAX_FRAMES).contains(&frames) || !complete {
        return Err(bad(format!("{}: every track needs the same number of frames (1 to {MAX_FRAMES})", new.name)));
    }
    if !new.values.iter().flatten().flatten().all(|v| v.is_finite()) || !new.duration.is_finite() {
        return Err(bad(format!("{}: values must be finite numbers", new.name)));
    }
    Ok(frames)
}

/// What a new block keeps of the animation's first block.
fn block_id(res: &Resource, at: u64, name: &str) -> Result<BlockId, ResourceError> {
    if res.u16(at + 0x58)? == 0 {
        return Err(bad(format!("{name}: the template animation has no sequence block")));
    }
    let old = res.u64(res.u64(at + 0x50)?)?;
    let id = BlockId { hash: res.u32(old)?, unknown: res.u16(old + 0x14)?, kinds: res.u8(old + 0x1E)? };
    if usize::from(id.kinds) != KINDS {
        return Err(bad("a sequence block with an unknown number of channel kinds"));
    }
    Ok(id)
}

/// Appends the new sequence block of an animation and points the animation to it.
fn write_animation(out: &mut Appender, res: &Resource, at: u64, new: &NewAnimation) -> Result<(), ResourceError> {
    let frames = check_animation(&super::clip::read_animation_rdr2(res, at)?, new)?;
    let id = block_id(res, at, &new.name)?;
    let block = encode_block(&new.tracks, &new.values, &new.single, frames, &id)?;
    let size = block.len() as u32;
    let address = out.add(&block);
    out.put_u64(res.u64(at + 0x50)?, address);
    let sequence_size = frames.div_ceil(16) * 16 - 1;
    put(out, at + 0x24, &(frames as u16).to_le_bytes())?;
    put(out, at + 0x26, &(sequence_size as u16).to_le_bytes())?;
    put(out, at + 0x28, &new.duration.to_le_bytes())?;
    put(out, at + 0x48, &size.to_le_bytes())?;
    put(out, at + 0x58, &1u16.to_le_bytes())
}

fn write_layer(out: &mut Appender, at: u64, layer: &NewLayer) -> Result<(), ResourceError> {
    if !layer.keep_remap {
        put(out, at + 0x10, &[0; 12])?;
    }
    for (offset, value) in [(0x28, layer.start), (0x2C, layer.end), (0x30, layer.rate)] {
        put(out, at + offset, &value.to_le_bytes())?;
    }
    Ok(())
}

fn mismatch(clip: &str) -> ResourceError {
    bad(format!("clip {clip}: it must have the template's parts and layers"))
}

/// Writes the layers and duration of the part at `at`.
fn write_part(out: &mut Appender, res: &Resource, at: u64, clip: &str, part: &NewPart) -> Result<(), ResourceError> {
    if usize::from(res.u16(at + 8)?) != part.layers.len() {
        return Err(mismatch(clip));
    }
    let layers = res.u64(at)?;
    for (j, layer) in part.layers.iter().enumerate() {
        write_layer(out, layers + j as u64 * LAYER, layer)?;
    }
    put(out, at + 0x10, &part.duration.to_le_bytes())
}

/// Writes the timing of a clip with a list of parts.
fn write_parts(out: &mut Appender, res: &Resource, clip: u64, new: &NewClip) -> Result<(), ResourceError> {
    let list = res.u64(clip + 0x68)?;
    if usize::from(res.u16(clip + 0x70)?) != new.parts.len() {
        return Err(mismatch(&new.name));
    }
    for (i, part) in new.parts.iter().enumerate() {
        write_part(out, res, list + i as u64 * PART, &new.name, part)?;
    }
    let total: f32 = new.parts.iter().map(|p| p.duration).sum();
    put(out, clip + 0x78, &total.to_le_bytes())
}

/// Writes a clip's name and timing; gives the hash of the name.
fn write_clip(out: &mut Appender, res: &Resource, clip: u64, new: &NewClip) -> Result<u32, ResourceError> {
    let name = out.add(format!("pack:/{}.clip\0", new.name).as_bytes());
    out.put_u64(clip + 0x28, name);
    if res.u32(clip + 0x20)? == 1 {
        // One animation: its layer is in the clip.
        let [part] = new.parts.as_slice() else { return Err(bad("the template clip plays one animation")) };
        let [layer] = part.layers.as_slice() else { return Err(bad("the template clip plays one animation")) };
        write_layer(out, clip + 0x68, layer)?;
    } else {
        write_parts(out, res, clip, new)?;
    }
    Ok(joaat(&new.name))
}

/// Which template clip each new clip replaces (by address): the only one, or
/// the one of the same name.
fn match_clips<'a>(
    res: &Resource,
    clips: &[u64],
    new: &'a [NewClip],
) -> Result<Vec<(u64, &'a NewClip)>, ResourceError> {
    if let ([clip], [only]) = (clips, new) {
        return Ok(vec![(*clip, only)]);
    }
    new.iter()
        .map(|n| {
            for &clip in clips {
                let name = res.string(res.u64(clip + 0x28)?).unwrap_or_default();
                if short_name(&name).eq_ignore_ascii_case(&n.name) {
                    return Ok((clip, n));
                }
            }
            Err(bad(format!("the template has no clip named {}", n.name)))
        })
        .collect()
}

/// The new hash of each dictionary name hash in the file.
fn renames(res: &Resource, name: &str) -> Result<Vec<(u32, u32)>, ResourceError> {
    let mut out = vec![(res.u32(SYS + 0x68)?, joaat(name))];
    let list = res.u64(SYS + 0x70)?;
    for i in 0..res.u16(SYS + 0x78)?.min(256) {
        out.push((res.u32(list + u64::from(i) * 16 + 8)?, joaat(&format!("{name}-{i}"))));
    }
    out.retain(|(old, _)| *old != 0);
    Ok(out)
}

fn replace_words(data: &mut [u8], words: &[(u32, u32)]) {
    for chunk in data.as_chunks_mut::<4>().0 {
        let value = u32::from_le_bytes(*chunk);
        if let Some((_, new)) = words.iter().find(|(old, _)| *old == value) {
            *chunk = new.to_le_bytes();
        }
    }
}

/// Puts every clip into the bucket of its key: `key % buckets`.
fn rebuild_clip_map(out: &mut Appender, buckets: u64, count: u16, entries: &[(u64, u64)]) -> Result<(), ResourceError> {
    let mut chains = vec![Vec::new(); usize::from(count)];
    for &(entry, key) in entries {
        put(out, entry, &key.to_le_bytes())?;
        chains[(key % u64::from(count.max(1))) as usize].push(entry);
    }
    for (b, chain) in chains.iter().enumerate() {
        let mut next = 0u64;
        for &entry in chain.iter().rev() {
            put(out, entry + 0x10, &next.to_le_bytes())?;
            next = entry;
        }
        put(out, buckets + b as u64 * 8, &next.to_le_bytes())?;
    }
    Ok(())
}

/// Gives the entries of `clip` the new hash of its name.
fn set_clip_hash(res: &Resource, entries: &mut [(u64, u64)], clip: u64, hash: u32) -> Result<(), ResourceError> {
    for (entry, key) in entries {
        if res.u64(*entry + 0x08)? == clip {
            *key = *key & !0xFFFF_FFFF | u64::from(hash);
        }
    }
    Ok(())
}

fn set_dictionary_hash(entries: &mut [(u64, u64)], hash: u32) {
    for (_, key) in entries {
        *key = *key & 0xFFFF_FFFF | u64::from(hash) << 32;
    }
}

/// Writes the clips and the clip map (keys: dictionary and clip name hashes).
fn write_clips(out: &mut Appender, res: &Resource, edit: &Edit) -> Result<(), ResourceError> {
    let (buckets, count) = (res.u64(SYS + 0x48)?, res.u16(SYS + 0x50)?);
    let mut entries = map_entries(res, buckets, count)?;
    let clips = map_objects(res, buckets, count.into())?;
    for (clip, new) in match_clips(res, &clips, &edit.clips)? {
        let hash = write_clip(out, res, clip, new)?;
        set_clip_hash(res, &mut entries, clip, hash)?;
    }
    if let Some(name) = &edit.name {
        set_dictionary_hash(&mut entries, joaat(name));
    }
    rebuild_clip_map(out, buckets, count, &entries)
}

/// The template animation a new one replaces.
fn find_target<'a>(targets: &'a [Target], name: &str) -> Result<&'a Target, ResourceError> {
    let hash = joaat(name);
    targets.iter().find(|t| t.hash == hash || t.name.eq_ignore_ascii_case(name)).ok_or_else(|| {
        let names: Vec<&str> = targets.iter().map(|t| t.name.as_str()).collect();
        bad(format!("the template has no animation {name}; it has {}", names.join(", ")))
    })
}

/// The template's memory with the dictionary's new name hashes, after checking that it is one.
fn renamed(template: &Resource, name: Option<&str>) -> Result<Vec<u8>, ResourceError> {
    if template.version != RDR2_VERSION || !template.graphics.is_empty() {
        return Err(bad("the template is not a Red Dead Redemption 2 clip dictionary"));
    }
    let mut system = template.system.clone();
    if let Some(name) = name {
        replace_words(&mut system, &renames(template, name)?);
    }
    Ok(system)
}

/// The template (a Red Dead Redemption 2 `.ycd`) with the edit applied.
/// Animations of the template the edit does not name stay as they are.
pub fn write_rdr2(template: &Resource, edit: &Edit) -> Result<Resource, ResourceError> {
    let mut out = Appender { system: renamed(template, edit.name.as_deref())? };
    let targets = targets(template)?;
    for new in &edit.animations {
        write_animation(&mut out, template, find_target(&targets, &new.name)?.at, new)?;
    }
    write_clips(&mut out, template, edit)?;
    finish_pages(&mut out.system)?;
    Ok(Resource { version: template.version, system: out.system, graphics: Vec::new() })
}

/// The frames of one animation of the template.
fn frames_of(res: &Resource, target: &Target) -> Result<NewAnimation, ResourceError> {
    let a = super::clip::read_animation_rdr2(res, target.at)?;
    let values = (0..a.tracks.len())
        .map(|k| (0..a.frames).map(|f| a.value(k, f as f32).unwrap_or_default()).collect())
        .collect();
    let name = target.name.clone();
    Ok(NewAnimation { name, duration: a.duration, tracks: a.tracks, values, single: Vec::new() })
}

/// Every animation of a dictionary as frames, for writing it anew.
pub fn animations_of(res: &Resource) -> Result<Vec<NewAnimation>, ResourceError> {
    targets(res)?.iter().map(|t| frames_of(res, t)).collect()
}

/// How far a value read back may be from the one written: the quantization
/// step for vectors and floats; more for quaternions, whose w is derived.
fn close(format: u8, a: [f32; 4], b: [f32; 4], range: f32) -> bool {
    if format == 1 {
        let (a, b) = (canonical(a), canonical(b));
        return (0..4).map(|i| a[i] * b[i]).sum::<f32>().abs() > 0.999;
    }
    let components = match format {
        0 => 3,
        3 => 2,
        _ => 1,
    };
    let step = (PRECISION as f32).max(range / ((1u32 << MAX_VALUE_BITS) - 1) as f32);
    (0..components).all(|c| (a[c] - b[c]).abs() <= step + a[c].abs() * 1e-6)
}

/// The first difference between the frames written and those read back.
fn difference(written: &NewAnimation, read: &Animation) -> Option<String> {
    for (k, (track, values)) in written.tracks.iter().zip(&written.values).enumerate() {
        let (mut low, mut high) = (f32::INFINITY, f32::NEG_INFINITY);
        values.iter().flat_map(|v| &v[..3]).for_each(|&v| (low, high) = (low.min(v), high.max(v)));
        for (f, &value) in values.iter().enumerate() {
            let back = read.value(k, f as f32).unwrap_or_default();
            if !close(track.format, value, back, high - low) {
                return Some(format!("{} track {k} frame {f}: {value:?} read back as {back:?}", written.name));
            }
        }
    }
    None
}

/// The file with every animation written anew from its own frames, and what was written where.
fn rewrite(res: &Resource) -> Result<(Resource, Vec<(u64, NewAnimation)>), ResourceError> {
    let mut out = Appender { system: res.system.clone() };
    let mut animations = Vec::new();
    for target in targets(res)? {
        let new = frames_of(res, &target)?;
        if !new.tracks.is_empty() && new.values.iter().all(|v| !v.is_empty()) {
            write_animation(&mut out, res, target.at, &new)?;
            animations.push((target.at, new));
        }
    }
    finish_pages(&mut out.system)?;
    Ok((Resource { version: res.version, system: out.system, graphics: Vec::new() }, animations))
}

/// Writes every animation of the file anew from its own frames and checks that
/// it reads back the same; returns how many were written.
pub fn check_rewrite(res: &Resource) -> Result<usize, ResourceError> {
    let (written, animations) = rewrite(res)?;
    parse_ycd_rdr2(&written)?;
    for (at, new) in &animations {
        let read = super::clip::read_animation_rdr2(&written, *at)?;
        if let Some(text) = difference(new, &read) {
            return Err(bad(text));
        }
    }
    Ok(animations.len())
}

#[cfg(test)]
mod tests;
