//! Changing single values of an animation: only the sequence blocks with a changed frame are written again, and in
//! them every channel without a change stays as it is stored, to the bit.

use rage_resource::{Resource, ResourceError};

use super::super::clip::stored::{StoredChannel, stored_channels};
use super::super::clip::{Layout, bad};
use super::block::{
    BlockId, CACHED_QUATERNION, FINE_ROTATION, MAX_VALUE_BITS, PRECISION, QUANTIZE_FLOAT, assemble, canonical, column,
    derived, fit_signs, is_static, normalize, quantized_in, single_float, track_channels,
};
use super::{NewAnimation, block_at, track_bits};

#[cfg(test)]
mod tests;

type Value = [f32; 4];

/// The steps of a changed channel, so that it holds what it is given, and its other values if it cannot keep them.
const FINE: f64 = 1e-6;

/// The kind of curve whose values are only known at every 64th frame.
const CURVE: usize = 9;

/// A sequence block of the template with the frames it holds.
struct OldBlock {
    layout: Layout,
    /// Where the pointer to it is.
    slot: u64,
    start: usize,
    frames: usize,
    channels: Vec<StoredChannel>,
    id: BlockId,
    /// Whether the block written from its channels is the block to the byte.
    known: bool,
}

/// The blocks of the animation at `at`. Neighbours share a frame: the last of one is the first of the next.
fn old_blocks(res: &Resource, at: u64, old: &NewAnimation, layout: Layout) -> Result<Vec<OldBlock>, ResourceError> {
    let field = if layout == Layout::GtaV { 0x40 } else { 0x50 };
    let (list, count) = (res.u64(at + field)?, u64::from(res.u16(at + field + 8)?));
    let mut start = 0;
    let mut out = Vec::new();
    for slot in (0..count).map(|i| list + i * 8) {
        let ptr = res.u64(slot)?;
        let (id, channels) = (block_at(res, ptr, layout)?, stored_channels(res, ptr, layout)?);
        let (frames, size) = (usize::from(res.u16(ptr + 0x16)?), res.u32(ptr + 4)? as usize);
        let again = assemble(&old.tracks, &channels, frames, &id, layout.kinds());
        let known = again.is_ok_and(|b| res.bytes(ptr, 0x20 + size).is_ok_and(|bytes| bytes == b));
        out.push(OldBlock { layout, slot, start, frames, channels, id, known });
        start += frames.saturating_sub(1).max(1);
    }
    Ok(out)
}

/// Whether the blocks hold exactly `frames` frames.
fn holds(blocks: &[OldBlock], frames: usize) -> bool {
    let end = blocks.last().map(|b| b.start + b.frames);
    end == Some(frames) && blocks.iter().all(|b| b.frames > 0)
}

pub(super) fn unknown_layout(name: &str) -> ResourceError {
    bad(format!("{name}: its frames are laid out in a way that is not fully known, so they cannot be changed safely"))
}

/// The values of a track in the frames of a block, before and after the change.
struct Change<'a> {
    old: &'a [Value],
    new: Vec<Value>,
    changed: Vec<bool>,
    /// The component of a rotation that is derived from the others.
    derived: usize,
}

impl Change<'_> {
    fn steps(&self) -> f64 {
        if self.derived < 4 { FINE_ROTATION } else { FINE }
    }

    /// The component that is stored as number `stored` of its track.
    fn place(&self, stored: usize) -> usize {
        stored + usize::from(stored >= self.derived)
    }
}

/// The component derived in a rotation of a block: always w in Red Dead Redemption 2, any of them in GTA V. (One
/// past the last for a track that has none.)
fn derived_component(channels: &[&StoredChannel], layout: Layout) -> usize {
    match channels.iter().find(|c| is_derived(c)) {
        Some(_) if has_four(channels) => 4,
        Some(mark) if layout == Layout::GtaV => mark.component,
        Some(_) => 3,
        None => 4,
    }
}

/// The rotation of unit length whose component `derived` is not negative, as it is read when that one is derived.
fn with_derived(q: Value, derived: usize) -> Value {
    let q = normalize(q);
    if q.get(derived).is_some_and(|&d| d < 0.0) { q.map(|c| -c) } else { q }
}

fn change<'a>(old: &'a NewAnimation, new: &NewAnimation, k: usize, block: &OldBlock) -> Change<'a> {
    let end = (block.start + block.frames).min(new.values[k].len()).min(old.values[k].len());
    let range = block.start.min(end)..end;
    let single = new.single.contains(&k);
    let bits = |a: &NewAnimation| track_bits(a, k, single, range.clone());
    let changed: Vec<bool> = bits(old).iter().zip(bits(new)).map(|(a, b)| *a != b).collect();
    let rotation = new.tracks[k].format == 1 && !single;
    let channels: Vec<&StoredChannel> = block.channels.iter().filter(|c| c.track == k).collect();
    let given = has_four(&channels);
    let derived = derived_component(&channels, block.layout);
    let old = &old.values[k][range.clone()];
    let value = |(i, &v): (usize, &Value)| match changed[i] {
        true if rotation && !given && derived > 3 => canonical(v),
        true if rotation => with_derived(v, derived),
        true => v,
        false => old[i],
    };
    let mut new: Vec<Value> = new.values[k][range].iter().enumerate().map(value).collect();
    if rotation && given && !old.is_empty() {
        fit_signs(&mut new, &changed, old[0]);
    }
    Change { old, new, changed, derived }
}

fn same_bits(a: &[f32], b: &[f32]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.to_bits() == b.to_bits())
}

/// Whether the new values of a curve are for the most part the ones its XML showed, which are not the real ones.
fn keeps_guesses(old: &[f32], new: &[f32]) -> bool {
    let still = |v: &[f32]| v.iter().all(|x| x.to_bits() == v[0].to_bits());
    let near = old.iter().zip(new).filter(|(a, b)| f64::from((*a - *b).abs()) <= PRECISION).count();
    near * 2 > old.len() || (still(old) && still(new))
}

/// Refuses to write the values shown for a curve that is not read in full in place of the curve.
fn check_curves(channels: &[&StoredChannel], change: &Change, name: &str) -> Result<(), ResourceError> {
    for c in channels.iter().filter(|c| c.kind == CURVE) {
        let (old, new) = (column(change.old, c.component), column(&change.new, c.component));
        if !same_bits(&old, &new) && keeps_guesses(&old, &new) {
            return Err(bad(format!(
                "{name}: track {} is stored as a curve of which only every 64th frame can be read, so single values \
                 of it cannot be changed: give all its frames new values, or leave them as they are",
                c.track
            )));
        }
    }
    Ok(())
}

/// [`check_curves`] for an animation that is written as a whole: curves without a change would be lost too.
fn check_whole(channels: &[&StoredChannel], change: &Change, name: &str) -> Result<(), ResourceError> {
    let guessed = |c: &&&StoredChannel| {
        let (old, new) = (column(change.old, c.component), column(&change.new, c.component));
        c.kind == CURVE && !old.is_empty() && keeps_guesses(&old, &new)
    };
    channels.iter().find(guessed).map_or(Ok(()), |c| {
        Err(bad(format!(
            "{name}: track {} is stored as a curve of which only every 64th frame can be read, so the number of \
             frames can only be changed together with all its values",
            c.track
        )))
    })
}

/// The channel with the changed frames in it. Its steps are divided by a power of two, so that the other frames keep
/// their values to the bit; `None` if it has no steps or they do not reach.
fn in_its_steps(stored: &StoredChannel, values: &[f32], changed: &[bool], fine: f64) -> Option<StoredChannel> {
    let (quantum, offset) = stored.steps().filter(|&(q, _)| q > 0.0)?;
    let wanted = (f64::from(quantum) / fine).log2().ceil().max(0.0) as u32;
    // (A value beyond what the channel reaches takes bits, so there may be room for coarser steps only.)
    (0..=wanted.min(MAX_VALUE_BITS)).rev().find_map(|finer| {
        let quantum = quantum / (1u32 << finer) as f32;
        let step = |v: f32| ((f64::from(v) - f64::from(offset)) / f64::from(quantum)).round() as i64;
        let frames = stored.frames.iter().zip(values).zip(changed);
        let steps = frames.map(|((&raw, &v), &new)| if new { step(v) } else { i64::from(raw) << finer });
        with_steps(stored, quantum, offset, &steps.collect::<Vec<i64>>())
    })
}

/// The channel with these steps from `offset`, which may be below it; `None` if they need too many bits.
fn with_steps(stored: &StoredChannel, quantum: f32, offset: f32, steps: &[i64]) -> Option<StoredChannel> {
    let low = steps.iter().copied().min()?.min(0);
    let range = steps.iter().copied().max()?.checked_sub(low)?;
    let bits = (64 - range.leading_zeros()).max(1);
    if bits > MAX_VALUE_BITS.max(stored.bits) {
        return None;
    }
    let offset = if low == 0 { offset } else { (f64::from(offset) + low as f64 * f64::from(quantum)) as f32 };
    let mut params = bits.to_le_bytes().to_vec();
    params.extend([quantum, offset].iter().flat_map(|v| v.to_le_bytes()));
    let frames = steps.iter().map(|s| (s - low) as u32).collect();
    Some(StoredChannel { params, bits, frames, ..stored.clone() })
}

pub(super) fn is_derived(c: &StoredChannel) -> bool {
    matches!(c.kind, CACHED_QUATERNION | 8)
}

/// One component of a changed track.
fn component(stored: &StoredChannel, change: &Change) -> StoredChannel {
    if is_derived(stored) {
        return stored.clone();
    }
    let place = change.place(stored.component);
    let (old, new) = (column(change.old, place), column(&change.new, place));
    if same_bits(&old, &new) {
        return stored.clone();
    }
    let kept =
        if stored.kind == QUANTIZE_FLOAT { in_its_steps(stored, &new, &change.changed, change.steps()) } else { None };
    kept.unwrap_or_else(|| {
        // Frames without a change take what the channel has, as its neighbours do: the rotation read from them was
        // brought to unit length.
        let mut own = stored.values(new.len()).filter(|own| own.len() == new.len()).unwrap_or_else(|| new.clone());
        let changed = own.iter_mut().zip(&new).zip(&change.changed).filter(|(_, changed)| **changed);
        changed.for_each(|((own, new), _)| *own = *new);
        quantized_in(stored.track, stored.component, &own, change.steps())
    })
}

/// Whether a channel gives one component.
fn is_float(c: &StoredChannel) -> bool {
    matches!(c.kind, 2..=6 | CURVE)
}

/// How many components a track of this format has without the one that can be derived.
fn stored_components(format: u8) -> usize {
    match format {
        0 | 1 => 3,
        3 => 2,
        _ => 1,
    }
}

/// The components stored of a track, in order.
fn floats(channels: &[&StoredChannel]) -> Vec<usize> {
    let mut floats: Vec<usize> = channels.iter().filter(|c| is_float(c)).map(|c| c.component).collect();
    floats.sort_unstable();
    floats
}

/// Whether a rotation is stored as all four components: then nothing is derived. A mark of the first kind would take
/// the place of the fourth.
fn has_four(channels: &[&StoredChannel]) -> bool {
    floats(channels) == [0, 1, 2, 3] && channels.iter().all(|c| c.kind != CACHED_QUATERNION)
}

/// Whether a track is stored as one channel for each component, for a rotation with a derived one or all four.
fn has_components(channels: &[&StoredChannel], format: u8) -> bool {
    let floats = floats(channels);
    let derived = channels.iter().filter(|c| is_derived(c)).count();
    let only_these = channels.len() == floats.len() + derived;
    let whole = floats.into_iter().eq(0..stored_components(format)) && derived == usize::from(format == 1);
    only_these && (whole || (format == 1 && derived <= 1 && has_four(channels)))
}

/// The channels of a track that cannot keep its own.
fn fresh(k: usize, format: u8, values: &[Value]) -> Result<Vec<StoredChannel>, ResourceError> {
    let mut out = Vec::new();
    if is_static(values, 4) {
        track_channels(&mut out, k, format, values)?;
        return Ok(out);
    }
    let rotation = format == 1;
    let values: Vec<Value> = values.iter().map(|&v| if rotation { canonical(v) } else { v }).collect();
    let fine = if rotation { FINE_ROTATION } else { FINE };
    out.extend((0..stored_components(format)).map(|c| quantized_in(k, c, &column(&values, c), fine)));
    if rotation {
        out.push(derived(k));
    }
    Ok(out)
}

/// The channels of track `k` in a block, with its changes.
fn track(k: usize, new: &NewAnimation, block: &OldBlock, change: &Change) -> Result<Vec<StoredChannel>, ResourceError> {
    let stored: Vec<&StoredChannel> = block.channels.iter().filter(|c| c.track == k).collect();
    if !change.changed.contains(&true) {
        return Ok(stored.into_iter().cloned().collect());
    }
    check_curves(&stored, change, &new.name)?;
    let format = new.tracks[k].format;
    if new.single.contains(&k) {
        return Ok(vec![single_float(k, format, change.new[0][0])]);
    }
    if has_components(&stored, format) && !is_static(&change.new, 4) {
        return Ok(stored.into_iter().map(|c| component(c, change)).collect());
    }
    fresh(k, format, &change.new)
}

/// The block with the changes in it; `None` if it has none.
fn changed_block(old: &NewAnimation, new: &NewAnimation, block: &OldBlock) -> Result<Option<Vec<u8>>, ResourceError> {
    let changes: Vec<Change> = (0..new.tracks.len()).map(|k| change(old, new, k, block)).collect();
    if !changes.iter().any(|c| c.changed.contains(&true)) {
        return Ok(None);
    }
    if !block.known {
        return Err(unknown_layout(&new.name));
    }
    let mut channels = Vec::new();
    for (k, change) in changes.iter().enumerate() {
        channels.extend(track(k, new, block, change)?);
    }
    channels.sort_by_key(|c| c.kind);
    assemble(&new.tracks, &channels, block.frames, &block.id, block.layout.kinds()).map(Some)
}

/// Refuses an animation that cannot be written as a whole without losing a curve.
fn check_all(blocks: &[OldBlock], old: &NewAnimation, new: &NewAnimation) -> Result<(), ResourceError> {
    for block in blocks {
        for k in 0..new.tracks.len() {
            let stored: Vec<&StoredChannel> = block.channels.iter().filter(|c| c.track == k).collect();
            check_whole(&stored, &change(old, new, k, block), &new.name)?;
        }
    }
    Ok(())
}

/// New sequence blocks, each with the place of the pointer to it.
type Blocks = Vec<(u64, Vec<u8>)>;

/// The changed blocks of an animation that keeps its number of frames. `None` if it has another number, so that it has
/// to be written as a whole.
pub(super) fn changed_blocks(
    res: &Resource,
    at: u64,
    old: &NewAnimation,
    new: &NewAnimation,
    layout: Layout,
) -> Result<Option<Blocks>, ResourceError> {
    let blocks = old_blocks(res, at, old, layout)?;
    let frames = |a: &NewAnimation| a.values.first().map_or(0, Vec::len);
    if frames(old) != frames(new) {
        return check_all(&blocks, old, new).map(|()| None);
    }
    if !holds(&blocks, frames(old)) {
        return Err(unknown_layout(&new.name));
    }
    let mut out = Vec::new();
    for block in &blocks {
        out.extend(changed_block(old, new, block)?.map(|b| (block.slot, b)));
    }
    Ok(Some(out))
}
