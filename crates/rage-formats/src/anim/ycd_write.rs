//! Writing clip dictionaries (`.ycd`) of Red Dead Redemption 2: new frames for
//! the animations of an existing dictionary.
//!
//! The template's memory stays as it is, at the same addresses. An animation
//! that keeps its number of frames gets new sequence blocks only for the ones
//! with a changed frame, and in them only changed channels are encoded anew;
//! one with another number of frames gets one new block. They are appended to
//! the system segment (the old blocks stay in the file, unused). Track lists,
//! signatures, tags and every other field stay the template's.
//!
//! A sequence block (layout measured on the game's files):
//!
//! * header: `0x00` hash, `0x04` data length, `0x0C` offset of the frames in
//!   the data, `0x10` offset of the root motion references from the header,
//!   `0x16` frames, `0x18` bytes per frame, `0x1A` words of the indirect channels,
//!   `0x1C` bits of the quantized values of a frame, `0x1E` channel kinds,
//!   `0x1F` root motion references (position count in the high nibble,
//!   rotation count in the low one);
//! * data: channel parameters, frames, one channel count per kind, the channel
//!   items (track `<< 2 |` component, each kind padded to four), then the root
//!   motion references (kind, component, parameter offset in words, bit in the
//!   frame) of the mover tracks.
//!
//! Animation dictionaries (`.yad`) are what a clip dictionary has inside, as a file: they have the same XML,
//! without clips.
//!
//! The dictionary is found by name: its hash is in the root, in the keys of
//! the clip map and (as `<name>-<n>`) with each animation dictionary.

use std::ops::Range;

use rage_core::hash::joaat;
use rage_resource::{Resource, ResourceError};

use super::clip::{
    Animation, BoneTrack, Layout, RDR2_ANIMATIONS, bad, is_rdr2_animation, map_objects, parse_ycd, single_float_tracks,
};
use crate::collision::ybn_write::{Appender, finish_pages};

mod block;
mod export;
pub mod gta5;
pub mod gta6;
mod local;
mod xml;

use block::{BlockId, KINDS, MAX_VALUE_BITS, PRECISION, encode_block};

/// The content of a Red Dead Redemption 2 clip dictionary's XML.
pub fn parse_xml(text: &str) -> Result<Edit, ResourceError> {
    xml::parse(text, RDR2_ROOT)
}

/// The XML's root element.
const RDR2_ROOT: &str = "RDR2ClipDictionary";

pub use export::to_xml;

const SYS: u64 = Resource::ROOT;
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

impl Edit {
    /// Whether it leaves the name and the clips as they are.
    fn only_animations(&self) -> bool {
        self.name.is_none() && self.clips.is_empty()
    }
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
#[derive(Debug, Clone, PartialEq)]
pub struct NewClip {
    /// Without `pack:/` and `.clip`.
    pub name: String,
    pub parts: Vec<NewPart>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewPart {
    pub duration: f32,
    pub layers: Vec<NewLayer>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewLayer {
    /// The animation the layer is meant for: checked against the template's
    /// layer in the same place, so that timing does not go to another one.
    pub animation: Option<String>,
    pub start: f32,
    pub end: f32,
    pub rate: f32,
    /// Keep the template's time remapping of this layer (else it is removed).
    pub keep_remap: bool,
}

/// An animation of the template: its address, map key and name.
struct Target {
    at: u64,
    hash: u32,
    name: String,
}

/// The animation dictionaries embedded in the file; a `.yad` is one.
fn animation_dicts(res: &Resource) -> Result<Vec<u64>, ResourceError> {
    if res.version == RDR2_ANIMATIONS {
        return Ok(vec![SYS]);
    }
    let list = res.u64(SYS + 0x70)?;
    let count = res.u16(SYS + 0x78)?.min(256) as u64;
    (0..count).map(|i| res.u64(list + i * 16)).collect()
}

/// The addresses of the clips, which a `.yad` does not have.
fn clip_addresses(res: &Resource) -> Result<Vec<u64>, ResourceError> {
    if res.version == RDR2_ANIMATIONS {
        return Ok(Vec::new());
    }
    map_objects(res, res.u64(SYS + 0x48)?, res.u16(SYS + 0x50)?.into())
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
    let name = match short_name(&name) {
        // Without a name it goes by its hash.
        "" => format!("hash_{:08X}", key as u32),
        name => name.to_owned(),
    };
    Ok(Target { at, hash: key as u32, name })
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
    let key = |t: &BoneTrack| (t.bone, t.format, t.track, t.bone_hash, t.kind_hash);
    let same = template.tracks.iter().map(key).eq(new.tracks.iter().map(key));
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
    if !new.values.iter().flatten().flatten().all(|v| v.is_finite()) || !is_time(new.duration) {
        return Err(bad(format!("{}: values must be finite numbers, the duration not negative", new.name)));
    }
    check_rotations(template, new)?;
    Ok(frames)
}

/// How far the length of a rotation may be from 1. Rounding and packing take the game's own rotations of four
/// stored floats up to 0.037 away from it, so anything closer than this is taken for a rotation.
const LENGTH_TOLERANCE: f32 = 0.05;

/// Refuses new rotations that are none: they would be stored with other numbers than the ones given.
fn check_rotations(template: &Animation, new: &NewAnimation) -> Result<(), ResourceError> {
    let rotations = (0..new.tracks.len()).filter(|k| new.tracks[*k].format == 1 && !new.single.contains(k));
    for k in rotations {
        let is_new = |f: usize, v: &[f32; 4]| f >= template.frames || template.value(k, f as f32) != Some(*v);
        let length = |v: &[f32; 4]| v.iter().map(|c| c * c).sum::<f32>().sqrt();
        let wrong = |(f, v): &(usize, &[f32; 4])| (length(v) - 1.0).abs() > LENGTH_TOLERANCE && is_new(*f, v);
        if let Some((f, v)) = new.values[k].iter().enumerate().find(wrong) {
            return Err(bad(format!(
                "{}: track {k} (bone {}), frame {f}: the squares of x, y, z and w of a rotation must add up to 1, \
                 not {}",
                new.name,
                new.tracks[k].bone_text(),
                length(v) * length(v)
            )));
        }
    }
    Ok(())
}

/// What a new block keeps of the animation's first block.
fn block_id(res: &Resource, at: u64, name: &str) -> Result<BlockId, ResourceError> {
    if res.u16(at + 0x58)? == 0 {
        return Err(bad(format!("{name}: the template animation has no sequence block")));
    }
    block_at(res, res.u64(res.u64(at + 0x50)?)?, Layout::Rdr2)
}

/// What a new block keeps of the block at `old`.
fn block_at(res: &Resource, old: u64, layout: Layout) -> Result<BlockId, ResourceError> {
    let id = BlockId { hash: res.u32(old)?, unknown: res.u16(old + 0x14)?, kinds: res.u8(old + 0x1E)? };
    if layout == Layout::Rdr2 && usize::from(id.kinds) != KINDS {
        return Err(bad("a sequence block with an unknown number of channel kinds"));
    }
    Ok(id)
}

/// Writes what `new` changes of the animation `target`.
fn write_changes(out: &mut Appender, res: &Resource, target: &Target, new: &NewAnimation) -> Result<(), ResourceError> {
    let at = target.at;
    check_animation(&super::clip::read_animation_rdr2(res, at)?, new)?;
    let old = frames_of(res, target)?;
    if has_same_frames(&old, new) {
        return put(out, at + 0x28, &new.duration.to_le_bytes());
    }
    let Some(blocks) = local::changed_blocks(res, at, &old, new, Layout::Rdr2)? else {
        return write_animation(out, res, at, new);
    };
    let mut longest = res.u32(at + 0x48)?;
    for (slot, block) in blocks {
        longest = longest.max(block.len() as u32);
        let address = out.add(&block);
        out.put_u64(slot, address);
    }
    put(out, at + 0x48, &longest.to_le_bytes())?;
    put(out, at + 0x28, &new.duration.to_le_bytes())
}

/// Appends one new sequence block with all frames of an animation and points the animation to it.
fn write_animation(out: &mut Appender, res: &Resource, at: u64, new: &NewAnimation) -> Result<(), ResourceError> {
    let frames = check_animation(&super::clip::read_animation_rdr2(res, at)?, new)?;
    let id = block_id(res, at, &new.name)?;
    let block = encode_block(&new.tracks, &new.values, &new.single, frames, &id, KINDS)?;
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

/// A time or speed a clip can hold.
fn is_time(value: f32) -> bool {
    value.is_finite() && value >= 0.0
}

/// Refuses a layer meant for another animation than the one the template's
/// layer at `at` plays (when both are named).
fn check_layer_animation(res: &Resource, at: u64, layer: &NewLayer) -> Result<(), ResourceError> {
    let (Some(wanted), animation) = (&layer.animation, res.u64(at)?) else { return Ok(()) };
    let pointer = if animation == 0 { 0 } else { res.u64(animation + 0x30).unwrap_or(0) };
    let name = if pointer == 0 { String::new() } else { res.string(pointer).unwrap_or_default() };
    let name = short_name(&name);
    if !name.is_empty() && !name.eq_ignore_ascii_case(wanted) {
        return Err(bad(format!(
            "the layer for {wanted} is where the template plays {name}: keep the layers in the template's order"
        )));
    }
    Ok(())
}

fn write_layer(out: &mut Appender, res: &Resource, at: u64, layer: &NewLayer) -> Result<(), ResourceError> {
    check_layer_animation(res, at, layer)?;
    if ![layer.start, layer.end, layer.rate].into_iter().all(is_time) {
        return Err(bad("a clip's StartTime, EndTime and Speed must be finite and not negative"));
    }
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
        write_layer(out, res, layers + j as u64 * LAYER, layer)?;
    }
    if !is_time(part.duration) {
        return Err(bad(format!("clip {clip}: a part's Duration must be finite and not negative")));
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
        write_layer(out, res, clip + 0x68, layer)?;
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
    for (clip, new) in match_clips(res, &clip_addresses(res)?, &edit.clips)? {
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

fn check_template(template: &Resource) -> Result<(), ResourceError> {
    if !is_rdr2_animation(template.version) || !template.graphics.is_empty() {
        return Err(bad("the template is not a Red Dead Redemption 2 clip or animation dictionary"));
    }
    Ok(())
}

/// The template's memory with the dictionary's new name hashes.
fn renamed(template: &Resource, name: Option<&str>) -> Result<Vec<u8>, ResourceError> {
    let mut system = template.system.clone();
    if let Some(name) = name {
        replace_words(&mut system, &renames(template, name)?);
    }
    Ok(system)
}

/// Whether an animation has something to write.
fn writable(a: &NewAnimation) -> bool {
    !a.tracks.is_empty() && a.values.iter().all(|v| !v.is_empty())
}

/// The values of track `k` to the bit, without the components it does not have (they are not in the XML).
fn track_bits(a: &NewAnimation, k: usize, single: bool, frames: Range<usize>) -> Vec<[u32; 4]> {
    let count = if single { 1 } else { export::components(a.tracks[k].format).unwrap_or(4) };
    a.values[k][frames].iter().map(|v| std::array::from_fn(|i| if i < count { v[i].to_bits() } else { 0 })).collect()
}

/// Whether `new` has the frames the template has: writing it again would only store them less exactly.
fn is_unchanged(template: &NewAnimation, new: &NewAnimation) -> bool {
    template.duration == new.duration && has_same_frames(template, new)
}

fn has_same_frames(template: &NewAnimation, new: &NewAnimation) -> bool {
    let key = |t: &BoneTrack| (t.bone, t.format, t.track);
    let same_track = |k: usize| {
        let single = template.single.contains(&k) && new.single.contains(&k);
        let all = |a: &NewAnimation| track_bits(a, k, single, 0..a.values[k].len());
        all(template) == all(new)
    };
    template.tracks.iter().map(key).eq(new.tracks.iter().map(key))
        && template.values.len() == new.values.len()
        && (0..template.values.len()).all(same_track)
}

/// `edit` without the animations and clips that are the template's own.
fn changes(template: &Resource, targets: &[Target], edit: &Edit) -> Result<Edit, ResourceError> {
    let mut out = Edit { name: edit.name.clone(), ..Default::default() };
    for new in &edit.animations {
        if !is_unchanged(&frames_of(template, find_target(targets, &new.name)?)?, new) {
            out.animations.push(new.clone());
        }
    }
    for (clip, new) in match_clips(template, &clip_addresses(template)?, &edit.clips)? {
        if export::clip_of(template, clip).ok().as_ref() != Some(new) {
            out.clips.push(new.clone());
        }
    }
    Ok(out)
}

/// The template (a Red Dead Redemption 2 `.ycd` or `.yad`) with the edit applied.
/// Animations of the template the edit does not name stay as they are, as do those it does not change.
pub fn write_rdr2(template: &Resource, edit: &Edit) -> Result<Resource, ResourceError> {
    check_template(template)?;
    if template.version == RDR2_ANIMATIONS && edit.name.is_some() {
        return Err(bad("an animation dictionary does not hold its name, so it cannot be renamed"));
    }
    let edit = changes(template, &targets(template)?, edit)?;
    if edit.only_animations() && edit.animations.is_empty() {
        return Ok(template.clone());
    }
    let written = write_with(template, &edit, write_changes)?;
    check_written(template, &written, &edit)?;
    Ok(written)
}

/// Checks that what changed reads back as it was given, as exactly as the file can hold it.
fn check_written(template: &Resource, written: &Resource, edit: &Edit) -> Result<(), ResourceError> {
    let targets = targets(template)?;
    let mut lost = edit.only_animations();
    for new in &edit.animations {
        let target = find_target(&targets, &new.name)?;
        let read = super::clip::read_animation_rdr2(written, target.at)?;
        if let Some(d) = difference(new, &read) {
            return Err(bad(format!("this cannot be stored as given: {d}")));
        }
        lost &= is_unchanged(&frames_of(template, target)?, &frames_of(written, target)?);
    }
    if lost {
        return Err(lost_change());
    }
    Ok(())
}

fn lost_change() -> ResourceError {
    bad("the change is smaller than the steps the values are stored in, so it would be lost")
}

/// [`write_rdr2`] with everything the edit has, also what is in the template as it is.
fn write_all(template: &Resource, edit: &Edit) -> Result<Resource, ResourceError> {
    write_with(template, edit, |out, res, target, new| write_animation(out, res, target.at, new))
}

/// How an animation is written.
type Writer = fn(&mut Appender, &Resource, &Target, &NewAnimation) -> Result<(), ResourceError>;

fn write_with(template: &Resource, edit: &Edit, write: Writer) -> Result<Resource, ResourceError> {
    let mut out = Appender { system: renamed(template, edit.name.as_deref())? };
    let targets = targets(template)?;
    for new in &edit.animations {
        write(&mut out, template, find_target(&targets, &new.name)?, new)?;
    }
    if template.version != RDR2_ANIMATIONS {
        write_clips(&mut out, template, edit)?;
    }
    finish_pages(&mut out.system)?;
    Ok(Resource { version: template.version, system: out.system, graphics: Vec::new() })
}

/// The frames of one animation of the template, with the tracks stored as one static float.
fn frames_of(res: &Resource, target: &Target) -> Result<NewAnimation, ResourceError> {
    let frames = frames_from(super::clip::read_animation_rdr2(res, target.at)?, &target.name);
    let single = single_float_tracks(res, target.at, frames.tracks.len())?;
    Ok(NewAnimation { single, ..frames })
}

/// The frames of an animation that was read.
fn frames_from(a: Animation, name: &str) -> NewAnimation {
    let values = (0..a.tracks.len())
        .map(|k| (0..a.frames).map(|f| a.value(k, f as f32).unwrap_or_default()).collect())
        .collect();
    NewAnimation { name: name.to_owned(), duration: a.duration, tracks: a.tracks, values, single: Vec::new() }
}

/// Every animation of a dictionary as frames, for writing it anew.
pub fn animations_of(res: &Resource) -> Result<Vec<NewAnimation>, ResourceError> {
    targets(res)?.iter().map(|t| frames_of(res, t)).collect()
}

/// How far a rotation may read back from what was written: in degrees, and in each component.
const MAX_ANGLE: f64 = 0.1;
const MAX_COMPONENT: f64 = 1e-3;

/// The angle between two rotations in degrees, and the most a component differs. (With all signs turned a rotation is
/// the same.)
fn rotation_error(a: [f32; 4], b: [f32; 4]) -> (f64, f64) {
    let (a, b) = (a.map(f64::from), b.map(f64::from));
    let turned = a.iter().zip(&b).map(|(a, b)| a * b).sum::<f64>() < 0.0;
    let apart: [f64; 4] = std::array::from_fn(|i| if turned { a[i] + b[i] } else { a[i] - b[i] });
    let chord = apart.iter().map(|d| d * d).sum::<f64>().sqrt();
    let angle = 4.0 * (chord / 2.0).min(1.0).asin();
    (angle.to_degrees(), apart.iter().fold(0.0, |far, d| d.abs().max(far)))
}

/// Whether a rotation reads back as the one written.
fn is_close_rotation(a: [f32; 4], b: [f32; 4]) -> bool {
    let (angle, component) = rotation_error(block::normalize(a), block::normalize(b));
    angle <= MAX_ANGLE && component <= MAX_COMPONENT
}

/// Whether a value reads back as written, within the quantization step.
fn close(format: u8, a: [f32; 4], b: [f32; 4], range: f32) -> bool {
    if format == 1 {
        return is_close_rotation(a, b);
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
        // (Of one float only that one counts.)
        let format = if written.single.contains(&k) { 2 } else { track.format };
        let (mut low, mut high) = (f32::INFINITY, f32::NEG_INFINITY);
        values.iter().flat_map(|v| &v[..3]).for_each(|&v| (low, high) = (low.min(v), high.max(v)));
        for (f, &value) in values.iter().enumerate() {
            let back = read.value(k, f as f32).unwrap_or_default();
            if !close(format, value, back, high - low) {
                return Some(format!("{} track {k} frame {f}: {value:?} read back as {back:?}", written.name));
            }
        }
    }
    None
}

/// Checks that `edit`, the file's own XML, changes nothing.
fn check_unchanged(res: &Resource, edit: &Edit) -> Result<(), ResourceError> {
    if write_rdr2(res, edit)?.system != res.system {
        return Err(bad("the unchanged XML changes something"));
    }
    Ok(())
}

/// Checks that a changed duration of the first animation in `edit`, the file's own XML, is the only thing that
/// reads differently.
fn check_one_change(res: &Resource, mut edit: Edit) -> Result<(), ResourceError> {
    let Some(first) = edit.animations.first_mut() else { return Ok(()) };
    first.duration += 1.0;
    let (name, duration) = (first.name.clone(), first.duration);
    let written = write_rdr2(res, &edit)?;
    let (before, after) = (animations_of(res)?, animations_of(&written)?);
    let targets = targets(res)?;
    let changed = find_target(&targets, &name)?.at;
    for ((target, old), new) in targets.iter().zip(&before).zip(&after) {
        let same = if target.at == changed { new.duration == duration } else { is_unchanged(old, new) };
        if !same {
            return Err(bad(format!("{}: reads differently after another animation was changed", target.name)));
        }
    }
    Ok(())
}

/// Takes the file through its XML and checks that this changes nothing, and that every clip and animation written
/// anew from that XML reads back the same; returns how many animations were written.
pub fn check_rewrite(res: &Resource) -> Result<usize, ResourceError> {
    let edit = parse_xml(&to_xml(res, None)?)?;
    check_unchanged(res, &edit)?;
    check_one_change(res, edit.clone())?;
    let written = write_all(res, &edit)?;
    let clips = |res: &Resource| parse_ycd(res).map(|d| format!("{:?}", d.clips));
    if clips(res)? != clips(&written)? {
        return Err(bad("the clips changed on the way through XML"));
    }
    let mut count = 0;
    for target in targets(res)? {
        let old = frames_of(res, &target)?;
        if writable(&old) {
            count += 1;
            let read = super::clip::read_animation_rdr2(&written, target.at)?;
            difference(&old, &read).map_or(Ok(()), |d| Err(bad(format!("through XML: {d}"))))?;
        }
    }
    if count != edit.animations.len() {
        return Err(bad("an animation is not in the XML"));
    }
    Ok(count)
}

#[cfg(test)]
mod tests;
