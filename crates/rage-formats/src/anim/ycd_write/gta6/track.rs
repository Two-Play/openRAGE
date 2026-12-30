//! The channels of a changed track. What did not change keeps the numbers it is stored with; a channel is only
//! encoded anew when it cannot hold the new values, and then in steps so fine that the other frames stay in place.

use rage_resource::ResourceError;

use super::super::super::clip::bad;
use super::super::super::clip::stored::{Numbers, StoredChannel as Channel};
use super::super::block::{
    CACHED_QUATERNION, MAX_VALUE_BITS, QUANTIZE_FLOAT, STATIC_FLOAT, STATIC_QUATERNION, STATIC_VECTOR3, canonical,
    column, fixed, quantized_in,
};
use super::super::export::components;
use super::super::local::is_derived;

/// Changes up to this size are not stored.
pub(super) const STEP: f32 = 1e-6;
/// The steps of a rotation's floats: the derived one is less exact than they are.
const ROTATION_STEP: f64 = 1e-7;
const ROTATION: u8 = 1;

/// A track in a block: its number and format, and its values before and after the change.
pub(super) struct Change<'a> {
    pub(super) track: usize,
    pub(super) format: u8,
    pub(super) before: &'a [[f32; 4]],
    pub(super) after: &'a [[f32; 4]],
}

/// Whether two values are the same as far as they are stored.
fn same(a: f32, b: f32) -> bool {
    (a - b).abs() <= STEP.max(a.abs() * f32::EPSILON)
}

/// How far from `new` a value may be stored that was `old`: a small change needs finer steps.
fn allowed(old: f32, new: f32) -> f32 {
    ((new - old).abs() / 100.0).clamp(STEP, HALF_STEP) + new.abs() * f32::EPSILON
}

/// How far the stored components of the rotation `new` may be off, of which `derived` comes from the squares of the
/// others: the closer to zero it is, the more their errors turn the rotation.
fn allowed_in_rotation(old: [f32; 4], new: [f32; 4], derived: Option<usize>) -> f32 {
    let to = |sign: f32| (0..4).map(|c| (sign * new[c] - old[c]).abs()).fold(0.0, f32::max);
    let change = to(1.0).min(to(-1.0));
    let exactness = derived.map_or(1.0, |index| new[index].abs() / 2.0);
    ((change / 100.0).min(HALF_STEP) * exactness).max(FINEST)
}

/// The steps values of a track of this format are stored in.
fn step(format: u8) -> f64 {
    if format == ROTATION { ROTATION_STEP } else { f64::from(STEP) }
}

fn float(track: usize, component: usize, values: &[f32], step: f64) -> Channel {
    if values.iter().all(|v| v.to_bits() == values[0].to_bits()) {
        return Channel { component, ..fixed(track, STATIC_FLOAT, &values[..1]) };
    }
    let range = values.iter().fold(f32::NEG_INFINITY, |most, v| most.max(*v))
        - values.iter().fold(f32::INFINITY, |least, v| least.min(*v));
    let in_bits = |bits: u32| {
        // (A little more than that step, so that rounding does not ask for another bit.)
        let coarse = f64::from(range) / f64::from((1u32 << bits) - 1) * 1.000_001;
        let channel = quantized_in(track, component, values, coarse);
        let (quantum, offset) = channel.steps()?;
        let is_close = |(&n, &v): (&u32, &f32)| f64::from((n as f32 * quantum + offset - v).abs()) <= step / 2.0;
        channel.frames.iter().zip(values).all(is_close).then_some(channel)
    };
    // A few values, as of a track that stood still, need few bits; the finest steps are for all others.
    (1..=8).find_map(in_bits).unwrap_or_else(|| quantized_in(track, component, values, step))
}

/// The rotation with the derived component `index` positive, as it is read.
fn turned(q: [f32; 4], index: usize) -> [f32; 4] {
    let q = canonical(q);
    if q[index] < 0.0 { q.map(|c| -c) } else { q }
}

/// The component to derive: the one that stays the furthest from zero, as it is the most exact.
fn derived_of(values: &[[f32; 4]]) -> usize {
    let least = |c: usize| values.iter().map(|v| v[c].abs()).fold(f32::INFINITY, f32::min);
    (0..4).max_by(|&a, &b| least(a).total_cmp(&least(b))).unwrap_or(3)
}

/// All channels of a track anew.
pub(super) fn whole(track: usize, format: u8, values: &[[f32; 4]]) -> Result<Vec<Channel>, ResourceError> {
    let count = components(format)?;
    let constant = values.iter().all(|v| v[..count] == values[0][..count]);
    if format != ROTATION {
        if constant && count == 3 {
            return Ok(vec![fixed(track, STATIC_VECTOR3, &values[0][..3])]);
        }
        return Ok((0..count).map(|c| float(track, c, &column(values, c), step(format))).collect());
    }
    if constant {
        return Ok(vec![fixed(track, STATIC_QUATERNION, &canonical(values[0])[..3])]);
    }
    let values: Vec<_> = values.iter().map(|&v| canonical(v)).collect();
    let index = derived_of(&values);
    let values: Vec<_> = values.iter().map(|&v| turned(v, index)).collect();
    let stored = (0..4).filter(|&c| c != index).enumerate();
    let mut out: Vec<Channel> = stored.map(|(slot, c)| float(track, slot, &column(&values, c), step(format))).collect();
    out.push(Channel { component: index, ..fixed(track, CACHED_QUATERNION, &[]) });
    Ok(out)
}

/// The component of a rotation that is derived, if any; `None` when the channels are not one float per stored
/// component.
fn derived_in(channels: &[Channel], format: u8, count: usize) -> Option<Option<usize>> {
    let marker = channels.iter().find(|c| is_derived(c));
    let floats: Vec<&Channel> = channels.iter().filter(|c| !is_derived(c)).collect();
    let single = floats.iter().all(|c| !matches!(c.kind, STATIC_QUATERNION | STATIC_VECTOR3));
    let each_once = (0..floats.len()).all(|slot| floats.iter().any(|c| c.component == slot));
    if !single || !each_once {
        return None;
    }
    match marker {
        Some(m) if format == ROTATION && floats.len() == 3 => Some(Some(m.component)),
        Some(m) if m.kind == CACHED_QUATERNION => None,
        _ => (floats.len() == count).then_some(None),
    }
}

/// The most a channel's steps are divided: by two so many times.
const MOST_HALVINGS: u32 = 16;
/// How far off a new value may be stored: half of the step the game uses for most.
const HALF_STEP: f32 = 5e-5;
/// Half of the finest step that numbers of [`MAX_VALUE_BITS`] bits have over the range of a rotation.
const FINEST: f32 = 1.2e-7;
/// How far the square of a rotation's component may be off: what that makes of the derived one.
const SQUARE: f32 = 8e-7;

/// The new values of a channel, and for each that is another one how far off it may be stored.
struct Wanted {
    values: Vec<f32>,
    limits: Vec<Option<f32>>,
}

/// The channel with new numbers for the frames that changed. When its steps are too coarse for them they are halved
/// until they are not, which leaves the values of the other frames where they are, to the bit. (A channel that is
/// packed or has a table becomes a plain one with the same steps.)
fn patched(old: &Channel, wanted: &Wanted) -> Option<Channel> {
    let frames = wanted.values.len();
    let stored = old.numbers(frames).filter(|s| s.quantum > 0.0 && s.numbers.len() == frames)?;
    (0..=MOST_HALVINGS).find_map(|halvings| in_steps(old, &stored, halvings, wanted))
}

/// [`patched`] with the steps halved so many times; `None` if they are too coarse then, or the numbers too large.
fn in_steps(old: &Channel, stored: &Numbers, halvings: u32, wanted: &Wanted) -> Option<Channel> {
    let (quantum, offset) = (stored.quantum / (1u32 << halvings) as f32, stored.offset);
    let number = |f: usize| match wanted.limits[f] {
        None => stored.numbers[f] << halvings,
        Some(_) => ((f64::from(wanted.values[f]) - f64::from(offset)) / f64::from(quantum)).round() as i64,
    };
    let numbers: Vec<i64> = (0..stored.numbers.len()).map(number).collect();
    // A value below all others moves the start of the steps, by whole steps.
    let low = numbers.iter().copied().min()?.min(0);
    let most = numbers.iter().copied().max()?.checked_sub(low)?;
    let own_bits = if old.kind == QUANTIZE_FLOAT { old.bits } else { 1 };
    let bits = (i64::BITS - most.leading_zeros()).max(own_bits);
    if bits > MAX_VALUE_BITS.max(own_bits) {
        return None;
    }
    let offset = if low == 0 { offset } else { (f64::from(offset) + low as f64 * f64::from(quantum)) as f32 };
    let is_close = |f: usize| {
        let off = ((numbers[f] - low) as f32 * quantum + offset - wanted.values[f]).abs();
        wanted.limits[f].is_none_or(|limit| off <= limit)
    };
    if !(0..numbers.len()).all(is_close) {
        return None;
    }
    let mut params = bits.to_le_bytes().to_vec();
    params.extend([quantum, offset].iter().flat_map(|v| v.to_le_bytes()));
    let frames = numbers.iter().map(|n| (n - low) as u32).collect();
    Some(Channel { kind: QUANTIZE_FLOAT, params, bits, frames, ..*old })
}

/// The channels of a changed track, which are `old` in the file.
pub(super) fn changed(old: &[Channel], change: &Change) -> Result<Vec<Channel>, ResourceError> {
    let &Change { track, format, before, after } = change;
    let Some(derived) = derived_in(old, format, components(format)?) else {
        return whole(track, format, after);
    };
    let new: Vec<[f32; 4]> = before
        .iter()
        .zip(after)
        .map(|(was, new)| match derived {
            Some(index) if was != new => turned(*new, index),
            // All four are stored: with the other sign the curve would jump between its frames.
            None if format == ROTATION && (0..4).map(|c| was[c] * new[c]).sum::<f32>() < 0.0 => new.map(|c| -c),
            _ => *new,
        })
        .collect();
    let channel = |c: &Channel| -> Result<Channel, ResourceError> {
        if is_derived(c) {
            return Ok(c.clone());
        }
        let component = c.component + usize::from(derived.is_some_and(|index| c.component >= index));
        // A frame without a change keeps what the channel itself has there: the rotation that is read is brought to
        // unit length, so taking its number for one channel only would turn it.
        let own = c.values(before.len()).filter(|v| v.len() == before.len());
        let was = own.ok_or_else(|| bad("a channel whose values are not known"))?;
        let limit = |f: usize| match format == ROTATION {
            true => (before[f] != after[f]).then(|| allowed_in_rotation(before[f], new[f], derived)),
            false => (!same(was[f], new[f][component])).then(|| allowed(was[f], new[f][component])),
        };
        let limits: Vec<Option<f32>> = (0..was.len()).map(limit).collect();
        let value = |f: usize| if limits[f].is_some() { new[f][component] } else { was[f] };
        let wanted = Wanted { values: (0..was.len()).map(value).collect(), limits };
        let off = was.iter().zip(&wanted.values).map(|(a, b)| (a - b).abs());
        if off.zip(&wanted.limits).all(|(off, limit)| limit.is_none_or(|limit| off <= limit)) {
            return Ok(c.clone());
        }
        Ok(patched(c, &wanted).unwrap_or_else(|| float(track, c.component, &wanted.values, step(format))))
    };
    old.iter().map(channel).collect()
}

/// Whether a value reads back as the one given: within the finest step, or within a small part of its change where the
/// channel has steps for that. `size` is that of the largest value of the track, as floats are only as exact as it.
pub(super) fn is_as_given(format: u8, was: Option<[f32; 4]>, given: [f32; 4], back: [f32; 4], size: f32) -> bool {
    let count = components(format).unwrap_or(4);
    let change = |to: [f32; 4]| was.map_or(0.0, |w| (0..count).map(|c| (to[c] - w[c]).abs()).fold(0.0, f32::max));
    if format != ROTATION {
        let allowed = (change(given) / 50.0).clamp(STEP, 2.0 * HALF_STEP) + size * 2.0 * f32::EPSILON;
        return (0..count).all(|c| (given[c] - back[c]).abs() <= allowed);
    }
    let (given, back) = (canonical(given), canonical(back));
    // A rotation and its negative are the same one.
    let sign = if (0..4).map(|c| given[c] * back[c]).sum::<f32>() < 0.0 { -1.0 } else { 1.0 };
    let change = change(given).min(change(given.map(|c| -c)));
    let allowed = (change / 50.0).clamp(2.0 * STEP, 2.0 * HALF_STEP);
    // The derived component comes from the squares of the others: near zero only its square is exact.
    (0..4).all(|c| {
        let (a, b) = (given[c], sign * back[c]);
        (a - b).abs() <= allowed || (a * a - b * b).abs() <= SQUARE
    })
}
