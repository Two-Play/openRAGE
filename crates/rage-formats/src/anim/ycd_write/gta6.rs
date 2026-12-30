//! Writing clip dictionaries (`.#cd`) and animation dictionaries (`.#ad`) of GTA VI: new frames and clip timing for
//! an existing dictionary. (How they are laid out is described in [`clip6`].)
//!
//! As in the other games the file's memory stays as it is, at the same addresses. Of a changed animation, each
//! sequence block with a change is put behind everything else (the old one stays in the file, unused). In it the
//! channels of the other tracks are copied as they are, and a changed one keeps the numbers of its other frames where
//! it can ([`track`]). Tags, properties and everything else
//! the XML does not have stay too.
//!
//! A sequence block is one of Red Dead Redemption 2 with eleven kinds of channels: `0x1A` counts the words of the
//! channels with a table, `0x1C` the bits of the quantized ones in a frame, and the references at the end lead to the
//! channels of the tracks of the mover's position and rotation, derived ones included. Taken apart and put together
//! again every block of the game is the same to the byte ([`check`]). What the hash at `0x00` is of is not known: it
//! stays. So a longer animation gets as many blocks as before at the most.

use rage_resource::{Resource, ResourceError};

use super::super::clip::stored::StoredChannel as Channel;
use super::super::clip::{BoneTrack, bad, map_objects};
use super::super::clip6::{self, CLIP_PARTS, CLIP_SINGLE, float, text_at};
use super::block::{Block6, canonical};
use super::*;

mod track;

use track::Change;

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

/// Whether each block of the animation at `at` is the same to the byte when it is put together again.
fn check_blocks(res: &Resource, at: u64, a: &NewAnimation, blocks: &[Block6]) -> Result<usize, ResourceError> {
    let mut largest = 0;
    for (i, block) in blocks.iter().enumerate() {
        let stored = res.u64(res.u64(at + 0x50)? + i as u64 * 8)?;
        let bytes = block.encode(&a.tracks)?;
        if res.bytes(stored, bytes.len())? != bytes || res.u32(stored + 4)? as usize + 0x20 != bytes.len() {
            return Err(local::unknown_layout(&a.name));
        }
        largest = largest.max(bytes.len());
    }
    Ok(largest)
}

/// `block` with the frames of `new` from `start` on, all of them encoded anew.
fn new_block(block: &Block6, new: &NewAnimation, (start, count): (usize, usize)) -> Result<Block6, ResourceError> {
    let mut channels = Vec::new();
    for (k, track) in new.tracks.iter().enumerate() {
        channels.extend(track::whole(k, track.format, &new.values[k][start..start + count])?);
    }
    Ok(block.with(count, channels))
}

/// `block` with what is another value in `new` than in `old`; `same` says which tracks have none.
fn edited_block(
    block: &Block6,
    old: &NewAnimation,
    new: &NewAnimation,
    (start, count): (usize, usize),
    same: &[bool],
) -> Result<Block6, ResourceError> {
    let (mut channels, changed): (Vec<Channel>, Vec<Channel>) =
        block.channels.iter().cloned().partition(|c| same[c.track]);
    for k in (0..same.len()).filter(|&k| !same[k]) {
        let of_track: Vec<Channel> = changed.iter().filter(|c| c.track == k).cloned().collect();
        let span = start..start + count;
        let (before, after) = (&old.values[k][span.clone()], &new.values[k][span]);
        channels.extend(track::changed(&of_track, &Change { track: k, format: new.tracks[k].format, before, after })?);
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
            let bits = |a: &NewAnimation, k: usize| track_bits(a, k, false, span.0..span.0 + span.1);
            let same: Vec<bool> = (0..new.tracks.len()).map(|k| bits(old, k) == bits(new, k)).collect();
            if same.iter().all(|s| *s) {
                return Ok(None);
            }
            edited_block(block, old, new, span, &same)?.encode(&new.tracks).map(Some)
        })
        .collect()
}

/// The blocks of an animation with another number of frames, as few as they can be, and the frames in each.
fn recut_blocks(blocks: &[Block6], new: &NewAnimation, frames: usize) -> Result<(Vec<Vec<u8>>, usize), ResourceError> {
    for count in 1..=blocks.len() {
        let (spans, step) = cut(frames, count);
        let encoded = spans.iter().zip(blocks).map(|(span, b)| new_block(b, new, *span)?.encode(&new.tracks));
        match encoded.collect::<Result<Vec<_>, _>>() {
            Ok(encoded) if encoded.iter().all(|b| b.len() <= MAX_BLOCK) => return Ok((encoded, step)),
            Err(e) if count == blocks.len() => return Err(e),
            _ => {}
        }
    }
    Err(too_long(&new.name))
}

fn too_long(name: &str) -> ResourceError {
    bad(format!(
        "{name}: the animation gets too large for the {MAX_BLOCK} bytes a sequence block can have: use values within the \
         range the track already has, or fewer frames"
    ))
}

/// Refuses tracks given as one number that have more components: the others would get zero.
fn check_single(new: &NewAnimation) -> Result<(), ResourceError> {
    match new.single.iter().find(|&&k| new.tracks[k].format != 2) {
        Some(k) => Err(bad(format!("{}: track {k} needs a value for each of its components", new.name))),
        None => Ok(()),
    }
}

/// Writes the frames and the duration of the animation at `at`.
fn write_frames(
    out: &mut Appender,
    res: &Resource,
    at: u64,
    old: &NewAnimation,
    new: &NewAnimation,
) -> Result<(), ResourceError> {
    let template = Animation { tracks: old.tracks.clone(), ..clip6::read_animation(res, at)? };
    let frames = check_animation(&template, new)?;
    check_single(new)?;
    if has_same_frames(old, new) {
        return put(out, at + 0x28, &new.duration.to_le_bytes());
    }
    let (list, blocks) = (res.u64(at + 0x50)?, blocks_of(res, at, new.tracks.len())?);
    check_blocks(res, at, old, &blocks)?;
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
        let bones = |a: &NewAnimation| a.tracks.iter().map(|t| t.bone_hash).collect::<Vec<_>>();
        if !is_unchanged(&old, new) || bones(&old) != bones(new) {
            write_frames(&mut out, res, target.at, &old, new)?;
        }
    }
    let clips = clips_at(res, kind)?
        .into_iter()
        .map(|clip| Ok((short_name(&clip6::clip_name(res, clip + 0x28)?).to_owned(), clip)))
        .collect::<Result<_, ResourceError>>()?;
    let mut timing = false;
    for (clip, new) in matched(clips, &edit.clips, |c| &c.name, "clip")? {
        if clip_of(res, clip)?.0 != *new {
            timing = true;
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
    if check_written(res, &written, kind, edit)? && !timing {
        return Err(lost_change());
    }
    Ok(Some(written))
}

/// Reads the `written` dictionary again and compares it with what was asked for. Whether all animations are those
/// of `res`.
fn check_written(res: &Resource, written: &Resource, kind: Kind, edit: &Edit) -> Result<bool, ResourceError> {
    let targets = animations(res, kind)?.into_iter().map(|t| (t.name.clone(), t)).collect();
    let mut same = true;
    for (target, new) in matched(targets, &edit.animations, |a| &a.name, "animation")? {
        let (old, back) = (frames_of(res, &target)?, frames_of(written, &target)?);
        if let Some(difference) = altered(&old, new, &back) {
            return Err(bad(format!("this cannot be stored as given: {difference}")));
        }
        same &= is_unchanged(&old, &back);
    }
    Ok(same)
}

/// The first value of `new` that is another one in `back`, which was written.
fn altered(old: &NewAnimation, new: &NewAnimation, back: &NewAnimation) -> Option<String> {
    let frames = |a: &NewAnimation| a.values.first().map_or(0, Vec::len);
    if frames(new) != frames(back) {
        return Some(format!("{}: {} frames instead of {}", new.name, frames(back), frames(new)));
    }
    let kept = frames(old) == frames(new);
    for (k, (track, values)) in new.tracks.iter().zip(&new.values).enumerate() {
        let range = values.iter().flatten().fold(0.0f32, |most, v| most.max(v.abs()));
        for (f, (&given, &read)) in values.iter().zip(&back.values[k]).enumerate() {
            let was = kept.then(|| old.values[k][f]);
            if !track::is_as_given(track.format, was, given, read, range) {
                return Some(format!("{} track {k} frame {f}: {given:?} would become {read:?}", new.name));
            }
        }
    }
    None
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
    /// Values that are not the same to the bit after another one of their track was changed.
    pub rounded: usize,
    /// Those of them that are more than a hundred thousandth off.
    pub moved: usize,
    /// Values that were changed for the check, and those of them that read back more than 0.0001 off.
    pub typed: usize,
    pub typed_off: usize,
    /// Changes refused because the block would get too large: ordinary ones, and those to a rotation whose derived
    /// component is almost zero.
    pub too_large: [usize; 2],
    /// The farthest a changed rotation reads back from the one given: in millionths of a degree, and in millionths
    /// for each component.
    pub worst_angle: u32,
    pub worst_component: u32,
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
        found.largest = found.largest.max(check_blocks(res, target.at, &old, &blocks)?);
        found.blocks += blocks.len();
        found.animations += 1;
        if !old.tracks.is_empty() {
            rewrite(&mut out, res, target, &old, &blocks)?;
        }
    }
    edit.clips.clear();
    let anew = Resource { version: res.version, system: out.system, graphics: Vec::new() };
    check_written(res, &anew, kind, &edit)?;
    for target in &targets {
        check_one_change(res, kind, target, &mut found)?;
    }
    Ok(found)
}

/// Changes one value in the middle of the first tracks that move, one after the other, and measures what it gets and
/// what else moves. In other tracks nothing may.
fn check_one_change(res: &Resource, kind: Kind, target: &Target, found: &mut Checked) -> Result<(), ResourceError> {
    let old = frames_of(res, target)?;
    let moving = (0..old.tracks.len()).filter(|&k| old.values[k].windows(2).any(|w| w[0] != w[1]));
    for k in moving.take(2) {
        let f = old.values[k].len() / 2;
        let v = old.values[k][f];
        let typed = if old.tracks[k].format == 1 {
            // One like the old one, and one whose derived component is almost zero.
            let mut near = v;
            near[derived_at(res, target, k, f)?] = 0.002;
            vec![canonical([v[0] + 0.02, v[1] - 0.01, v[2], v[3]]), canonical(near)]
        } else {
            vec![[v[0] + 0.013, v[1], v[2], v[3]]]
        };
        for (near, value) in typed.into_iter().enumerate() {
            // (One that is almost the old one is refused, as its difference cannot be stored.)
            if far(&v, &value).min(far(&v, &value.map(|c| -c))) < 0.001 {
                continue;
            }
            match check_typed(res, kind, target, &old, (k, f, value), found) {
                Err(e) if e.to_string().contains("gets too large") => found.too_large[near] += 1,
                other => other?,
            }
        }
    }
    Ok(())
}

/// The largest difference of two components.
fn far(a: &[f32; 4], b: &[f32; 4]) -> f32 {
    (0..4).map(|c| (a[c] - b[c]).abs()).fold(0.0, f32::max)
}

/// The component of the rotation `k` that is derived at the frame `f` (w for one without).
fn derived_at(res: &Resource, target: &Target, k: usize, f: usize) -> Result<usize, ResourceError> {
    let tracks = usize::from(res.u16(target.at + 0x68)?);
    let blocks = blocks_of(res, target.at, tracks)?;
    let counts: Vec<usize> = blocks.iter().map(|b| b.frames).collect();
    let block = blocks.iter().zip(spans(&counts)).find(|(_, (start, count))| (*start..start + count).contains(&f));
    let mark = block.and_then(|(b, _)| b.channels.iter().find(|c| c.track == k && local::is_derived(c)));
    Ok(mark.map_or(3, |c| c.component))
}

/// Writes `value` as the one of the track `k` at the frame `f`, and compares everything with `old`.
fn check_typed(
    res: &Resource,
    kind: Kind,
    target: &Target,
    old: &NewAnimation,
    (k, f, value): (usize, usize, [f32; 4]),
    found: &mut Checked,
) -> Result<(), ResourceError> {
    let mut new = old.clone();
    new.values[k][f] = value;
    let edit = Edit { animations: vec![new], ..Default::default() };
    let written = write(res, kind, &edit)?.ok_or_else(|| bad("a changed value changes nothing"))?;
    let back = frames_of(&written, target)?;
    let read = back.values[k][f];
    let off = far(&value, &read).min(far(&value, &read.map(|c| -c)));
    found.typed += 1;
    found.typed_off += usize::from(off > 1e-4);
    if old.tracks[k].format == 1 {
        let (angle, component) = rotation_error(value, read);
        found.worst_angle = found.worst_angle.max((angle * 1e6) as u32);
        found.worst_component = found.worst_component.max((component * 1e6) as u32);
    }
    for t in 0..old.tracks.len() {
        let others = old.values[t].iter().zip(&back.values[t]).enumerate().filter(|(i, _)| (t, *i) != (k, f));
        let differing: Vec<_> = others.filter(|(_, (a, b))| a.map(f32::to_bits) != b.map(f32::to_bits)).collect();
        if !differing.is_empty() && t != k {
            return Err(bad(format!("{}: track {t} moves with a change of track {k}", target.name)));
        }
        found.rounded += differing.len();
        found.moved += differing.iter().filter(|(_, (a, b))| far(a, b) > 1e-5).count();
    }
    Ok(())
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
        let bytes = new_block(block, old, span)?.encode(&old.tracks)?;
        let address = out.add(&bytes);
        out.put_u64(res.u64(target.at + 0x50)? + i as u64 * 8, address);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
