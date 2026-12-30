//! The sequence block of an animation: its channels and their encoding.

use rage_resource::ResourceError;

use super::super::clip::stored::StoredChannel as Channel;
use super::super::clip::{BoneTrack, bad};

/// Channel kinds of a sequence block.
pub(super) const KINDS: usize = 10;
/// GTA V has the first nine of them.
pub(super) const KINDS_GTA5: usize = 9;
const STATIC_QUATERNION: usize = 0;
const STATIC_VECTOR3: usize = 1;
pub(super) const STATIC_FLOAT: usize = 2;
pub(super) const QUANTIZE_FLOAT: usize = 4;
const INDIRECT_FLOAT: usize = 5;
pub(super) const CACHED_QUATERNION: usize = 7;
/// Track kinds of the mover's position and rotation.
pub(super) const MOVER_POSITION: u8 = 5;
pub(super) const MOVER_ROTATION: u8 = 6;
/// Values closer than this are one static value.
const STATIC_TOLERANCE: f32 = 1e-5;
/// The step quantized values get, unless their range needs a coarser one.
pub(super) const PRECISION: f64 = 1e-4;
/// The steps of a rotation whose derived component gets small. That one is the root of what the squares of the others
/// leave of 1, so there it is off by far more than they are.
pub(super) const FINE_ROTATION: f64 = 1e-7;
pub(super) const MAX_VALUE_BITS: u32 = 24;

fn params_of(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn fixed(track: usize, kind: usize, values: &[f32]) -> Channel {
    Channel { track, component: 0, kind, params: params_of(values), bits: 0, frames: Vec::new() }
}

/// The channel of a track stored as one float. A rotation is brought to unit length when it is read (its w is 1),
/// so it gets the float that gives `value` then.
pub(super) fn single_float(track: usize, format: u8, value: f32) -> Channel {
    let rest = 1.0 - value * value;
    let stored = if format == 1 && rest > 0.0 { value / rest.sqrt() } else { value };
    fixed(track, STATIC_FLOAT, &[stored])
}

/// A float channel with the values as steps above their minimum.
pub(super) fn quantized(track: usize, component: usize, values: &[f32]) -> Channel {
    quantized_in(track, component, values, PRECISION)
}

/// [`quantized`] in steps of `precision`, unless the range of the values needs coarser ones.
pub(super) fn quantized_in(track: usize, component: usize, values: &[f32], precision: f64) -> Channel {
    let min = values.iter().copied().fold(f32::INFINITY, f32::min);
    let max = values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let range = f64::from(max) - f64::from(min);
    let bits = if range <= 0.0 { 1 } else { ((range / precision + 1.0).log2().ceil() as u32).clamp(1, MAX_VALUE_BITS) };
    let top = (1u32 << bits) - 1;
    let quantum = if range <= 0.0 { precision as f32 } else { (range / f64::from(top)) as f32 };
    let frames = values.iter().map(|v| (((v - min) / quantum).round().max(0.0) as u32).min(top)).collect();
    let mut params = bits.to_le_bytes().to_vec();
    params.extend(params_of(&[quantum, min]));
    Channel { track, component, kind: QUANTIZE_FLOAT, params, bits, frames }
}

pub(super) fn is_static(values: &[[f32; 4]], components: usize) -> bool {
    values.iter().all(|v| (0..components).all(|c| (v[c] - values[0][c]).abs() <= STATIC_TOLERANCE))
}

/// The quaternion of unit length with a positive w (which is not stored).
pub(super) fn canonical(q: [f32; 4]) -> [f32; 4] {
    let q = normalize(q);
    if q[3] < 0.0 { q.map(|c| -c) } else { q }
}

pub(super) fn normalize(q: [f32; 4]) -> [f32; 4] {
    let length = q.iter().map(|c| c * c).sum::<f32>().sqrt();
    if length < 1e-6 { [0.0, 0.0, 0.0, 1.0] } else { q.map(|c| c / length) }
}

/// Gives the changed rotations of a curve stored as four components the sign that fits the frame before (at the start
/// of the curve, the frame behind): a rotation and its negative are the same, but between two frames of other signs
/// the curve would jump. Where all are changed, the first one fits `first`.
pub(super) fn fit_signs(values: &mut [[f32; 4]], changed: &[bool], first: [f32; 4]) {
    fn fit(values: &mut [[f32; 4]], f: usize, to: [f32; 4]) {
        if values[f].iter().zip(to).map(|(a, b)| a * b).sum::<f32>() < 0.0 {
            values[f] = values[f].map(|c| -c);
        }
    }
    let start = changed.iter().position(|c| !c).unwrap_or_else(|| {
        if !values.is_empty() {
            fit(values, 0, first);
        }
        0
    });
    (0..start).rev().for_each(|f| fit(values, f, values[f + 1]));
    (start + 1..values.len()).filter(|&f| changed[f]).for_each(|f| fit(values, f, values[f - 1]));
}

/// The mark of a rotation whose w is derived from the other three.
pub(super) fn derived(track: usize) -> Channel {
    Channel { component: 3, ..fixed(track, CACHED_QUATERNION, &[]) }
}

pub(super) fn column(values: &[[f32; 4]], c: usize) -> Vec<f32> {
    values.iter().map(|v| v[c]).collect()
}

/// A quaternion: one static value, or three floats and the derived w.
fn quaternion_channels(out: &mut Vec<Channel>, track: usize, values: &[[f32; 4]]) {
    let q: Vec<[f32; 4]> = values.iter().map(|&v| canonical(v)).collect();
    if is_static(&q, 4) {
        out.push(fixed(track, STATIC_QUATERNION, &q[0][..3]));
        return;
    }
    let precision = if q.iter().any(|q| q[3] < 0.5) { FINE_ROTATION } else { PRECISION };
    out.extend((0..3).map(|c| quantized_in(track, c, &column(&q, c), precision)));
    out.push(derived(track));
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
pub(super) fn track_channels(
    out: &mut Vec<Channel>,
    track: usize,
    format: u8,
    values: &[[f32; 4]],
) -> Result<(), ResourceError> {
    match components_of(format)? {
        4 => quaternion_channels(out, track, values),
        components => float_channels(out, track, components, values),
    }
    Ok(())
}

/// What of a sequence block stays the template's.
pub(super) struct BlockId {
    pub(super) hash: u32,
    pub(super) unknown: u16,
    /// The byte at `0x1E`: the number of channel kinds; GTA V: frames in a chunk of linear floats.
    pub(super) kinds: u8,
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

/// The count of each kind, then the items, each kind padded to four. The game
/// works through the items four at a time, so the padding must name a track
/// that is not there (the track count): padding with zero overwrites track 0.
fn channel_list(channels: &[Channel], tracks: usize, kinds: usize) -> Vec<u8> {
    let spare = ((tracks << 2) as u16).to_le_bytes();
    let count = |kind: usize| channels.iter().filter(|c| c.kind == kind).count();
    let mut out: Vec<u8> = (0..kinds).flat_map(|k| (count(k) as u16).to_le_bytes()).collect();
    for kind in 0..kinds {
        for c in channels.iter().filter(|c| c.kind == kind) {
            out.extend(((c.track << 2 | c.component) as u16).to_le_bytes());
        }
        out.extend(std::iter::repeat_n(spare, count(kind).wrapping_neg() % 4).flatten());
    }
    out
}

/// The references to the channels of the mover's tracks of one kind. They also name the derived component of a
/// rotation, with the place where its data would be.
fn mover_refs(channels: &[Channel], places: &[Place], tracks: &[BoneTrack], kind: u8) -> Vec<[u8; 6]> {
    let derived = |c: &Channel| matches!(c.kind, CACHED_QUATERNION | 8);
    channels
        .iter()
        .zip(places)
        .filter(|(c, _)| tracks.get(c.track).is_some_and(|t| t.track == kind))
        .map(|(c, p)| {
            let mut r = [c.kind as u8, c.component as u8, 0, 0, 0, 0];
            let bit = if c.bits > 0 || derived(c) { p.bit as u16 } else { 0 };
            r[2..4].copy_from_slice(&(p.param_word as u16).to_le_bytes());
            r[4..6].copy_from_slice(&bit.to_le_bytes());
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
            Some(value) if single.contains(&i) => channels.push(single_float(i, track.format, value[0])),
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
pub(super) fn encode_block(
    tracks: &[BoneTrack],
    values: &[Vec<[f32; 4]>],
    single: &[usize],
    frames: usize,
    id: &BlockId,
    kinds: usize,
) -> Result<Vec<u8>, ResourceError> {
    assemble(tracks, &channels_of(tracks, values, single)?, frames, id, kinds)
}

/// The words of the parameters of the channels that look their values up in a table.
fn table_words(channels: &[Channel]) -> usize {
    channels.iter().filter(|c| c.kind == INDIRECT_FLOAT).map(|c| c.params.len() / 4).sum()
}

/// A sequence block of these channels, which are in the order of their kinds.
pub(super) fn assemble(
    tracks: &[BoneTrack],
    channels: &[Channel],
    frames: usize,
    id: &BlockId,
    kinds: usize,
) -> Result<Vec<u8>, ResourceError> {
    let (params, places, bit) = layout(channels);
    let frame_len = bit.div_ceil(32) * 4;
    let positions = mover_refs(channels, &places, tracks, MOVER_POSITION);
    let rotations = mover_refs(channels, &places, tracks, MOVER_ROTATION);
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
    data.extend(frame_data(channels, &places, frames, frame_len));
    data.extend(channel_list(channels, tracks.len(), kinds));
    let refs_offset = 32 + data.len();
    data.extend(positions.iter().chain(&rotations).flatten());

    let mut out = Vec::with_capacity(32 + data.len());
    for word in [id.hash, data.len() as u32, 0, frame_offset as u32, refs_offset as u32] {
        out.extend(word.to_le_bytes());
    }
    let quantized: u32 = channels.iter().filter(|c| c.kind == QUANTIZE_FLOAT).map(|c| c.bits).sum();
    for half in [id.unknown, frames as u16, frame_len as u16, table_words(channels) as u16, quantized as u16] {
        out.extend(half.to_le_bytes());
    }
    out.extend([id.kinds, (positions.len() << 4 | rotations.len()) as u8]);
    out.extend(data);
    Ok(out)
}
