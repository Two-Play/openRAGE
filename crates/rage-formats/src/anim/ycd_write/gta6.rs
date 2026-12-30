//! Writing clip dictionaries (`.#cd`) and animation dictionaries (`.#ad`) of GTA VI: new frames and clip timing for
//! an existing dictionary. (How they are laid out is described in [`clip6`].)
//!
//! As in the other games the file's memory stays as it is, at the same addresses. Of a changed animation, each
//! sequence block with a change is put behind everything else (the old one stays in the file, unused). In it only the
//! channels of the changed tracks are new, the others are copied as they are. Tags, properties and everything else
//! the XML does not have stay too.
//!
//! A sequence block is one of Red Dead Redemption 2 with eleven kinds of channels: `0x1A` counts the words of the
//! channels with a table, `0x1C` the bits of the quantized ones in a frame, and the references at the end lead to the
//! channels of the tracks of the mover's position and rotation, derived ones included. Taken apart and put together
//! again every block of the game is the same to the byte ([`check`]). What the hash at `0x00` is of is not known: it
//! stays. So a longer animation gets as many blocks as before at the most.

use rage_resource::{Resource, ResourceError};

use super::super::clip::{BoneTrack, bad, map_objects};
use super::super::clip6::{self, CLIP_PARTS, CLIP_SINGLE, float, text_at};
use super::block::{Block6, Channel, track_channels};
use super::*;

/// The root element of the XML.
const ROOT: &str = "GTA6ClipDictionary";
/// The largest sequence block written; the game's own are up to this size.
const MAX_BLOCK: usize = 0x1_8000;

/// The two kinds of files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Clips and their animations (`.#cd`).
    Clips,
    /// Animations that clips of other files play (`.#ad`).
    Animations,
}

/// The animations in the file. (Clips can also play those of other files.)
fn animations(res: &Resource, kind: Kind) -> Result<Vec<Target>, ResourceError> {
    let mut found = Vec::new();
    if kind == Kind::Animations {
        found = clip6::named_animations(res)?;
    } else {
        for dict in animation_dicts(res)?.into_iter().filter(|&d| d != 0) {
            for (entry, key) in map_entries(res, res.u64(dict + 0x48)?, res.u16(dict + 0x50)?)? {
                found.push((key as u32, res.u64(entry + 8)?));
            }
        }
    }
    let mut out: Vec<Target> = Vec::new();
    for (hash, at) in found {
        if at != 0 && !out.iter().any(|t| t.at == at) {
            out.push(Target { at, hash, name: name_of(res, at, hash) });
        }
    }
    Ok(out)
}

/// The name of the animation at `at`; without one it goes by its hash.
fn name_of(res: &Resource, at: u64, hash: u32) -> String {
    clip6::animation_name(res, at).unwrap_or_else(|| format!("hash_{hash:08X}"))
}

/// The tracks of an animation with their formats as the XML has them.
fn tracks(res: &Resource, at: u64, read: &[BoneTrack]) -> Result<Vec<BoneTrack>, ResourceError> {
    let list = res.u64(at + 0x60)?;
    let format = |i: usize| {
        Ok(match res.u32(list + i as u64 * 12 + 8)? {
            0 => 1,
            2 => 0,
            3 => 3,
            4 => 2,
            f => return Err(bad(format!("a track of unknown format {f}"))),
        })
    };
    read.iter().enumerate().map(|(i, t)| Ok(BoneTrack { format: format(i)?, ..*t })).collect()
}

fn frames_of(res: &Resource, target: &Target) -> Result<NewAnimation, ResourceError> {
    let animation = clip6::read_animation(res, target.at)?;
    let tracks = tracks(res, target.at, &animation.tracks)?;
    Ok(NewAnimation { tracks, ..frames_from(animation, &target.name) })
}

fn clips_at(res: &Resource, kind: Kind) -> Result<Vec<u64>, ResourceError> {
    match kind {
        Kind::Clips => map_objects(res, res.u64(SYS + 0x48)?, res.u16(SYS + 0x50)?.into()),
        Kind::Animations => Ok(Vec::new()),
    }
}

/// The layer at `at`, as its XML reads.
fn layer_of(res: &Resource, at: u64) -> Result<NewLayer, ResourceError> {
    let (animation, hash) = (res.u64(at)?, res.u32(at + 8)?);
    // One of another file is only named by its hash.
    let name = if animation == 0 { format!("hash_{hash:08X}") } else { name_of(res, animation, hash) };
    Ok(NewLayer {
        animation: Some(name),
        start: float(res, at + 0x28)?,
        end: float(res, at + 0x2C)?,
        rate: float(res, at + 0x30)?,
        keep_remap: res.bytes(at + 0x10, 12)?.iter().any(|&b| b != 0),
    })
}

/// Where the parts of a clip are, and where the layers of each; a clip of one layer has it in itself.
fn parts_of(res: &Resource, clip: u64) -> Result<Vec<(u64, Vec<u64>)>, ResourceError> {
    match res.u32(clip + 0x20)? {
        CLIP_SINGLE => Ok(vec![(0, vec![clip + 0x68])]),
        CLIP_PARTS => {
            let list = res.u64(clip + 0x68)?;
            (0..u64::from(res.u16(clip + 0x70)?))
                .map(|i| {
                    let (part, count) = (list + i * PART, u64::from(res.u16(list + i * PART + 8)?));
                    let layers = res.u64(part)?;
                    Ok((part, (0..count).map(|j| layers + j * LAYER).collect()))
                })
                .collect()
        }
        kind => Err(bad(format!("a clip of unknown kind {kind}"))),
    }
}

/// The clip at `clip`, and whether it has the timing of its one layer in itself.
fn clip_of(res: &Resource, clip: u64) -> Result<(NewClip, bool), ResourceError> {
    let part = |(at, layers): (u64, Vec<u64>)| {
        let layers = layers.into_iter().map(|l| layer_of(res, l)).collect::<Result<Vec<_>, _>>()?;
        let duration = if at == 0 { layers[0].end - layers[0].start } else { float(res, at + 0x10)? };
        Ok(NewPart { duration, layers })
    };
    let name = clip6::clip_name(res, clip + 0x28)?;
    let parts = parts_of(res, clip)?.into_iter().map(part).collect::<Result<_, ResourceError>>()?;
    Ok((NewClip { name, parts }, res.u32(clip + 0x20)? == CLIP_SINGLE))
}

/// The dictionary as XML: the timing of its clips and every frame of its animations.
pub fn to_xml(res: &Resource, kind: Kind) -> Result<String, ResourceError> {
    clip6::check_dictionary(res)?;
    let clips = clips_at(res, kind)?.into_iter().map(|c| clip_of(res, c)).collect::<Result<Vec<_>, _>>()?;
    let animations =
        animations(res, kind)?.iter().map(|t| frames_of(res, t)).collect::<Result<Vec<_>, ResourceError>>()?;
    let name = text_at(res, SYS + 0x38)?;
    export::dictionary(ROOT, Some(&name), &clips, &animations)
}

/// What each of `new` is meant for in the file: that of its name, several of one name in their order.
fn matched<'a, T, N>(
    old: Vec<(String, T)>,
    new: &'a [N],
    name: impl Fn(&N) -> &str,
    what: &str,
) -> Result<Vec<(T, &'a N)>, ResourceError> {
    let mut free: Vec<(String, Option<T>)> = old.into_iter().map(|(name, t)| (name, Some(t))).collect();
    new.iter()
        .map(|n| {
            let place = free.iter_mut().find(|(old, t)| t.is_some() && old == name(n)).and_then(|(_, t)| t.take());
            Ok((place.ok_or_else(|| bad(format!("the dictionary has no {what} {}", name(n))))?, n))
        })
        .collect()
}

/// The first frame and the number of frames of each block; the last frame of one is the first of the next.
fn spans(counts: &[usize]) -> Vec<(usize, usize)> {
    let mut start = 0;
    counts
        .iter()
        .map(|&count| {
            let first = start;
            start += count - 1;
            (first, count)
        })
        .collect()
}

/// How `frames` frames are cut into `blocks` blocks, and how many frames further each starts.
fn cut(frames: usize, blocks: usize) -> (Vec<(usize, usize)>, usize) {
    let step = ((frames - 1).div_ceil(blocks) + 1).div_ceil(16) * 16 - 1;
    let count = |start: usize| (frames - start).min(step + 1);
    let starts = (0..blocks).map(|i| i * step).take_while(|&start| start == 0 || start + 1 < frames);
    (starts.map(|start| (start, count(start))).collect(), step)
}

/// The blocks of an animation of the file.
fn blocks_of(res: &Resource, at: u64, tracks: usize) -> Result<Vec<Block6>, ResourceError> {
    let (list, count) = (res.u64(at + 0x50)?, u64::from(res.u16(at + 0x58)?));
    (0..count).map(|i| Block6::read(res, res.u64(list + i * 8)?, tracks)).collect()
}

/// `block` with the frames of `new` from `start` on. `keep` says of which tracks the channels stay.
fn new_block(
    block: &Block6,
    new: &NewAnimation,
    (start, count): (usize, usize),
    keep: impl Fn(usize) -> bool,
) -> Result<Block6, ResourceError> {
    let mut channels: Vec<Channel> = block.channels.iter().filter(|c| keep(c.track)).cloned().collect();
    for (k, track) in new.tracks.iter().enumerate().filter(|(k, _)| !keep(*k)) {
        track_channels(&mut channels, k, track.format, &new.values[k][start..start + count])?;
    }
    Ok(block.with(count, channels))
}

/// The blocks of `new` that are not those of the file (`None` for one that is), if it has as many frames as `old`.
fn changed_blocks(
    blocks: &[Block6],
    old: &NewAnimation,
    new: &NewAnimation,
) -> Result<Vec<Option<Vec<u8>>>, ResourceError> {
    let counts: Vec<usize> = blocks.iter().map(|b| b.frames).collect();
    blocks
        .iter()
        .zip(spans(&counts))
        .map(|(block, span)| {
            let bits = |a: &NewAnimation, k: usize| {
                let values = a.values[k][span.0..span.0 + span.1].to_vec();
                track_bits(&NewAnimation { tracks: vec![a.tracks[k]], values: vec![values], ..empty() }, 0, false)
            };
            let same: Vec<bool> = (0..new.tracks.len()).map(|k| bits(old, k) == bits(new, k)).collect();
            if same.iter().all(|s| *s) {
                return Ok(None);
            }
            new_block(block, new, span, |k| same[k])?.encode(&new.tracks).map(Some)
        })
        .collect()
}

fn empty() -> NewAnimation {
    NewAnimation { name: String::new(), duration: 0.0, tracks: Vec::new(), values: Vec::new(), single: Vec::new() }
}

/// The blocks of an animation with another number of frames, as few as they can be, and the frames in each.
fn recut_blocks(blocks: &[Block6], new: &NewAnimation, frames: usize) -> Result<(Vec<Vec<u8>>, usize), ResourceError> {
    for count in 1..=blocks.len() {
        let (spans, step) = cut(frames, count);
        let encoded =
            spans.iter().zip(blocks).map(|(span, b)| new_block(b, new, *span, |_| false)?.encode(&new.tracks));
        match encoded.collect::<Result<Vec<_>, _>>() {
            Ok(encoded) if encoded.iter().all(|b| b.len() <= MAX_BLOCK) => return Ok((encoded, step)),
            Err(e) if count == blocks.len() => return Err(e),
            _ => {}
        }
    }
    Err(too_long(&new.name))
}

fn too_long(name: &str) -> ResourceError {
    bad(format!("{name}: the animation gets too large for the {MAX_BLOCK} bytes a sequence block can have"))
}

/// Writes the frames and the duration of the animation at `at`.
fn write_frames(
    out: &mut Appender,
    res: &Resource,
    at: u64,
    old: &NewAnimation,
    new: &NewAnimation,
) -> Result<(), ResourceError> {
    let frames = check_animation(&old.tracks, new)?;
    let (list, blocks) = (res.u64(at + 0x50)?, blocks_of(res, at, new.tracks.len())?);
    let same_length = old.values.first().is_none_or(|v| v.len() == frames);
    let written = if same_length {
        changed_blocks(&blocks, old, new)?
    } else {
        let (written, step) = recut_blocks(&blocks, new, frames)?;
        put(out, at + 0x24, &(frames as u16).to_le_bytes())?;
        put(out, at + 0x26, &(step as u16).to_le_bytes())?;
        put(out, at + 0x58, &(written.len() as u16).to_le_bytes())?;
        written.into_iter().map(Some).collect()
    };
    let mut largest = 0;
    for (i, block) in written.iter().enumerate() {
        let entry = list + i as u64 * 8;
        let size = match block {
            None => res.u32(res.u64(entry)? + 4)? + 0x20,
            Some(block) if block.len() > MAX_BLOCK => return Err(too_long(&new.name)),
            Some(block) => {
                let address = out.add(block);
                out.put_u64(entry, address);
                block.len() as u32
            }
        };
        largest = largest.max(size);
    }
    put(out, at + 0x28, &new.duration.to_le_bytes())?;
    put(out, at + 0x48, &largest.to_le_bytes())
}

/// A clip without what can be changed in it.
fn structure(clip: &NewClip) -> NewClip {
    let layer = |l: &NewLayer| NewLayer { start: 0.0, end: 0.0, rate: 0.0, ..l.clone() };
    let part = |p: &NewPart| NewPart { duration: 0.0, layers: p.layers.iter().map(layer).collect() };
    NewClip { name: clip.name.clone(), parts: clip.parts.iter().map(part).collect() }
}

/// Writes the timing of the clip at `clip`.
fn write_timing(out: &mut Appender, res: &Resource, clip: u64, new: &NewClip) -> Result<(), ResourceError> {
    let wrong = |what: &str| bad(format!("clip {}: {what}", new.name));
    let (old, single) = clip_of(res, clip)?;
    if structure(&old) != structure(new) {
        return Err(wrong("only times and speeds can be changed, not its parts, layers and animations"));
    }
    for ((part, layers), new) in parts_of(res, clip)?.into_iter().zip(&new.parts) {
        for (at, layer) in layers.into_iter().zip(&new.layers) {
            for (at, value) in [(at + 0x28, layer.start), (at + 0x2C, layer.end), (at + 0x30, layer.rate)] {
                if !is_time(value) {
                    return Err(wrong("StartTime, EndTime and Speed must be finite and not negative"));
                }
                put(out, at, &value.to_le_bytes())?;
            }
        }
        if !single {
            if !is_time(new.duration) {
                return Err(wrong("a part's Duration must be finite and not negative"));
            }
            put(out, part + 0x10, &new.duration.to_le_bytes())?;
        }
    }
    let total = |clip: &NewClip| clip.parts.iter().map(|p| p.duration).sum::<f32>();
    if !single && total(&old) != total(new) {
        put(out, clip + 0x78, &total(new).to_le_bytes())?;
    }
    Ok(())
}

/// The animations and clips of `edit` that are not those of the file are written; `None` if it changes nothing.
/// Those it does not name stay.
fn write(res: &Resource, kind: Kind, edit: &Edit) -> Result<Option<Resource>, ResourceError> {
    if edit.name.as_ref().is_some_and(|name| text_at(res, SYS + 0x38).ok().as_ref() != Some(name)) {
        return Err(bad("the dictionary's name cannot be changed"));
    }
    let mut out = Appender { system: res.system.clone() };
    let targets = animations(res, kind)?.into_iter().map(|t| (t.name.clone(), t)).collect();
    for (target, new) in matched(targets, &edit.animations, |a| &a.name, "animation")? {
        let old = frames_of(res, &target)?;
        if !is_unchanged(&old, new) {
            write_frames(&mut out, res, target.at, &old, new)?;
        }
    }
    let clips = clips_at(res, kind)?
        .into_iter()
        .map(|clip| Ok((short_name(&clip6::clip_name(res, clip + 0x28)?).to_owned(), clip)))
        .collect::<Result<_, ResourceError>>()?;
    for (clip, new) in matched(clips, &edit.clips, |c| &c.name, "clip")? {
        if clip_of(res, clip)?.0 != *new {
            write_timing(&mut out, res, clip, new)?;
        }
    }
    if out.system == res.system {
        return Ok(None);
    }
    if out.system.len() > res.system.len() {
        finish_pages(&mut out.system)?;
    }
    let written = Resource { version: res.version, system: out.system, graphics: res.graphics.clone() };
    check_written(&written, kind, edit)?;
    Ok(Some(written))
}

/// Reads the written dictionary again and compares it with what was asked for.
fn check_written(res: &Resource, kind: Kind, edit: &Edit) -> Result<(), ResourceError> {
    let targets = animations(res, kind)?.into_iter().map(|t| (t.name.clone(), t)).collect();
    for (target, new) in matched(targets, &edit.animations, |a| &a.name, "animation")? {
        if let Some(difference) = difference(new, &clip6::read_animation(res, target.at)?) {
            return Err(bad(difference));
        }
    }
    Ok(())
}

/// The dictionary an edited XML of `res` stands for; `None` if it changes nothing.
pub fn from_xml(text: &str, res: &Resource, kind: Kind) -> Result<Option<Resource>, ResourceError> {
    clip6::check_dictionary(res)?;
    write(res, kind, &xml::parse(text, ROOT)?)
}

/// What [`check`] found.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Checked {
    pub animations: usize,
    pub blocks: usize,
    /// The size of the largest sequence block.
    pub largest: usize,
}

/// Checks a dictionary of the game: every sequence block, taken apart and put together again, is the same to the
/// byte, its own XML changes nothing, and with every animation written anew it reads back the same.
pub fn check(res: &Resource, kind: Kind) -> Result<Checked, ResourceError> {
    let mut found = Checked::default();
    let mut out = Appender { system: res.system.clone() };
    let targets = animations(res, kind)?;
    let mut edit = xml::parse(&to_xml(res, kind)?, ROOT)?;
    if write(res, kind, &edit)?.is_some() {
        return Err(bad("the unchanged XML changes something"));
    }
    for target in &targets {
        let old = frames_of(res, target)?;
        let blocks = blocks_of(res, target.at, old.tracks.len())?;
        for (i, block) in blocks.iter().enumerate() {
            let stored = res.u64(res.u64(target.at + 0x50)? + i as u64 * 8)?;
            let bytes = block.encode(&old.tracks)?;
            if res.bytes(stored, bytes.len())? != bytes || res.u32(stored + 4)? as usize + 0x20 != bytes.len() {
                return Err(bad(format!("{}: block {i} is another one when it is put together again", target.name)));
            }
            found.blocks += 1;
            found.largest = found.largest.max(bytes.len());
        }
        found.animations += 1;
        if !old.tracks.is_empty() {
            rewrite(&mut out, res, target, &old, &blocks)?;
        }
    }
    edit.clips.clear();
    check_written(&Resource { version: res.version, system: out.system, graphics: Vec::new() }, kind, &edit)?;
    Ok(found)
}

/// Writes all channels of all blocks of an animation anew.
fn rewrite(
    out: &mut Appender,
    res: &Resource,
    target: &Target,
    old: &NewAnimation,
    blocks: &[Block6],
) -> Result<(), ResourceError> {
    let counts: Vec<usize> = blocks.iter().map(|b| b.frames).collect();
    for (i, (block, span)) in blocks.iter().zip(spans(&counts)).enumerate() {
        let bytes = new_block(block, old, span, |_| false)?.encode(&old.tracks)?;
        let address = out.add(&bytes);
        out.put_u64(res.u64(target.at + 0x50)? + i as u64 * 8, address);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
