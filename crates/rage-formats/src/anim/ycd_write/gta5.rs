//! Writing clip dictionaries (`.ycd`) of GTA V: new frames and clip timing for an existing dictionary.
//!
//! As for Red Dead Redemption 2, the file's memory stays as it is, at the same addresses. A changed animation gets
//! new sequence blocks behind the others (the old blocks stay in the file, unused; the last pages are joined to a
//! larger one where the file could get no more). A dictionary the XML does not change stays as it is. The blocks
//! have the layout described in [the parent module](super), without the tenth channel kind.
//!
//! An animation is cut into blocks of `0x16` frames; each but the last also holds the first frame of the next.
//!
//! Animations have no names in the file. They go by the hash that is their key: `hash_0123ABCD`.

use rage_resource::{Resource, ResourceError, pages};

use super::super::clip::{Layout, bad, parse_ycd, read_animation};
use super::block::KINDS_GTA5;
use super::*;

/// The root element of the XML.
const ROOT: &str = "GTA5ClipDictionary";
/// The resource version of GTA V's clip dictionaries.
pub const VERSION: u32 = 46;
/// The largest page a clip dictionary gets when its last pages are joined. The game's own have pages of up to
/// 256 KB; twice that is common in its other resources (some 12,000 files), and larger ones are rare there.
const LARGEST_PAGE: u64 = 0x8_0000;
/// Size of an animation of a clip that has several.
const ENTRY: u64 = 0x18;

/// The animations of the dictionary.
fn animations(res: &Resource) -> Result<Vec<Target>, ResourceError> {
    let map = res.u64(SYS + 0x18)?;
    if map == 0 {
        return Ok(Vec::new());
    }
    let mut out: Vec<Target> = Vec::new();
    for (entry, key) in map_entries(res, res.u64(map + 0x18)?, res.u16(map + 0x20)?)? {
        let at = res.u64(entry + 8)?;
        let hash = key as u32;
        if at != 0 && !out.iter().any(|t| t.at == at) {
            out.push(Target { at, hash, name: format!("hash_{hash:08X}") });
        }
    }
    Ok(out)
}

/// The clips' addresses, in the order of the map.
fn clip_addresses(res: &Resource) -> Result<Vec<u64>, ResourceError> {
    map_objects(res, res.u64(SYS + 0x28)?, res.u16(SYS + 0x30)?.into())
}

fn frames(res: &Resource, target: &Target) -> Result<NewAnimation, ResourceError> {
    Ok(frames_from(read_animation(res, target.at)?, &target.name))
}

/// Whether the clip plays one animation, with its timing in the clip; `None` for clips of no known kind.
fn is_single(res: &Resource, clip: u64) -> Result<Option<bool>, ResourceError> {
    Ok(match res.u8(clip + 0x10)? {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    })
}

/// Where each animation of a clip has its start, end and rate, and the address of that animation.
fn layers(res: &Resource, clip: u64) -> Result<Vec<(u64, u64)>, ResourceError> {
    match is_single(res, clip)? {
        Some(true) => Ok(vec![(clip + 0x58, res.u64(clip + 0x50)?)]),
        Some(false) => {
            let list = res.u64(clip + 0x50)?;
            let entry = |i: u64| Ok((list + i * ENTRY, res.u64(list + i * ENTRY + 0x10)?));
            (0..res.u16(clip + 0x58)?.into()).map(entry).collect()
        }
        None => Ok(Vec::new()),
    }
}

/// The clip at `clip`: its name and timing.
fn clip_of(res: &Resource, clip: u64, targets: &[Target]) -> Result<NewClip, ResourceError> {
    let name = res.string(res.u64(clip + 0x18)?).unwrap_or_default();
    let float = |at: u64| res.u32(at).map(f32::from_bits);
    let layers = layers(res, clip)?
        .into_iter()
        .map(|(at, animation)| {
            Ok(NewLayer {
                animation: targets.iter().find(|t| t.at == animation).map(|t| t.name.clone()),
                start: float(at)?,
                end: float(at + 4)?,
                rate: float(at + 8)?,
                // (A field of Red Dead Redemption 2 only.)
                keep_remap: false,
            })
        })
        .collect::<Result<Vec<_>, ResourceError>>()?;
    let duration = match (is_single(res, clip)?, layers.first()) {
        (Some(true), Some(l)) => l.end - l.start,
        (Some(false), _) => float(clip + 0x60)?,
        _ => 0.0,
    };
    Ok(NewClip { name: short_name(&name).to_owned(), parts: vec![NewPart { duration, layers }] })
}

/// The dictionary as XML: the timing of its clips and every frame of its animations.
pub fn to_xml(res: &Resource) -> Result<String, ResourceError> {
    let targets = animations(res)?;
    let mut clips = Vec::new();
    for clip in clip_addresses(res)? {
        if let Some(single) = is_single(res, clip)? {
            clips.push((clip_of(res, clip, &targets)?, single));
        }
    }
    let animations = targets.iter().map(|t| frames(res, t)).collect::<Result<Vec<_>, _>>()?;
    export::dictionary(ROOT, None, &clips, &animations)
}

/// The clip each of `new` is meant for: the one of its name; several of one name in their order.
fn match_clips<'a>(res: &Resource, new: &'a [NewClip]) -> Result<Vec<(u64, &'a NewClip)>, ResourceError> {
    let mut free = Vec::new();
    for clip in clip_addresses(res)? {
        let name = res.string(res.u64(clip + 0x18)?).unwrap_or_default();
        free.push((clip, short_name(&name).to_owned()));
    }
    new.iter()
        .map(|n| {
            let i = free.iter().position(|(_, name)| name.eq_ignore_ascii_case(&n.name));
            let i = i.ok_or_else(|| bad(format!("the file has no clip named {} (or not that often)", n.name)))?;
            Ok((free.remove(i).0, n))
        })
        .collect()
}

fn put_at(out: &mut Resource, at: u64, bytes: &[u8]) -> Result<(), ResourceError> {
    out.bytes_mut(at, bytes.len())?.copy_from_slice(bytes);
    Ok(())
}

/// Writes the timing of the clip at `clip`, if it differs. Whether it does.
fn write_clip(out: &mut Resource, clip: u64, new: &NewClip, targets: &[Target]) -> Result<bool, ResourceError> {
    let old = clip_of(out, clip, targets)?;
    if old == *new {
        return Ok(false);
    }
    let mismatch = || bad(format!("clip {}: it must have the animations it has in the file, in their order", new.name));
    let [part] = new.parts.as_slice() else { return Err(mismatch()) };
    let places = layers(out, clip)?;
    let animations = |layers: &[NewLayer]| layers.iter().map(|l| l.animation.clone()).collect::<Vec<_>>();
    if places.len() != part.layers.len() || animations(&old.parts[0].layers) != animations(&part.layers) {
        return Err(mismatch());
    }
    for ((at, _), layer) in places.iter().zip(&part.layers) {
        if ![layer.start, layer.end, layer.rate].into_iter().all(is_time) {
            return Err(bad("a clip's StartTime, EndTime and Speed must be finite and not negative"));
        }
        for (i, value) in [layer.start, layer.end, layer.rate].into_iter().enumerate() {
            put_at(out, at + i as u64 * 4, &value.to_le_bytes())?;
        }
    }
    if is_single(out, clip)? == Some(false) {
        if !is_time(part.duration) {
            return Err(bad(format!("clip {}: its Duration must be finite and not negative", new.name)));
        }
        put_at(out, clip + 0x60, &part.duration.to_le_bytes())?;
    }
    Ok(true)
}

/// The first frame and the number of frames of each block of an animation cut every `limit` frames. The last
/// one also has the frame that would otherwise be alone in a block of its own.
fn spans(frames: usize, limit: usize) -> Vec<(usize, usize)> {
    let limit = if limit == 0 { frames } else { limit };
    let count = frames.saturating_sub(1).div_ceil(limit).max(1);
    (0..count).map(|i| (i * limit, (frames - i * limit).min(limit + 1))).collect()
}

/// New blocks for the end of the file, and the pointers to them.
#[derive(Default)]
struct Added {
    blocks: Vec<Vec<u8>>,
    /// Where a pointer goes (in the file, or in a block at an offset), and the block it points to.
    pointers: Vec<(Place, usize)>,
}

enum Place {
    File(u64),
    Block(usize, usize),
}

impl Added {
    fn add(&mut self, block: Vec<u8>) -> usize {
        self.blocks.push(block);
        self.blocks.len() - 1
    }
}

/// Writes what `new` changes of the animation: its duration, or the blocks with a changed frame, in which every channel
/// without a change stays as it is.
fn write_changes(
    out: &mut Resource,
    added: &mut Added,
    target: &Target,
    new: &NewAnimation,
) -> Result<(), ResourceError> {
    let at = target.at;
    check_animation(&read_animation(out, at)?, new)?;
    let old = frames(out, target)?;
    if !has_same_frames(&old, new) {
        let Some(blocks) = local::changed_blocks(out, at, &old, new, Layout::GtaV)? else {
            return write_animation(out, added, target, new);
        };
        let longest = blocks.iter().map(|(_, block)| block.len() as u32).fold(out.u32(at + 0x38)?, u32::max);
        put_at(out, at + 0x38, &longest.to_le_bytes())?;
        for (slot, block) in blocks {
            let block = added.add(block);
            added.pointers.push((Place::File(slot), block));
        }
    }
    put_at(out, at + 0x18, &new.duration.to_le_bytes())
}

/// Encodes the blocks of an animation and sets the fields of the animation.
fn write_animation(
    out: &mut Resource,
    added: &mut Added,
    target: &Target,
    new: &NewAnimation,
) -> Result<(), ResourceError> {
    let at = target.at;
    let frames = check_animation(&read_animation(out, at)?, new)?;
    let (list, old_count) = (out.u64(at + 0x40)?, usize::from(out.u16(at + 0x48)?));
    if old_count == 0 {
        return Err(bad(format!("{}: the animation has no sequence block", new.name)));
    }
    let mut blocks = Vec::new();
    for (i, (start, len)) in spans(frames, out.u16(at + 0x16)?.into()).into_iter().enumerate() {
        // Hash and unknown fields of the block it replaces (the last one for blocks there were none of).
        let old = out.u64(list + i.min(old_count - 1) as u64 * 8)?;
        let id = BlockId { hash: out.u32(old)?, unknown: out.u16(old + 0x14)?, kinds: out.u8(old + 0x1E)? };
        let values: Vec<Vec<[f32; 4]>> = new.values.iter().map(|v| v[start..start + len].to_vec()).collect();
        blocks.push(encode_block(&new.tracks, &values, &new.single, len, &id, KINDS_GTA5)?);
    }
    let longest = blocks.iter().map(Vec::len).max().unwrap_or(0);
    let count = blocks.len();
    if count > usize::from(u16::MAX) {
        return Err(bad(format!("{}: too many frames", new.name)));
    }
    let pointers = (count > old_count).then(|| added.add(vec![0; count * 8]));
    if let Some(pointers) = pointers {
        added.pointers.push((Place::File(at + 0x40), pointers));
        put_at(out, at + 0x4A, &(count as u16).to_le_bytes())?;
    }
    for (i, block) in blocks.into_iter().enumerate() {
        let block = added.add(block);
        let place = pointers.map_or(Place::File(list + i as u64 * 8), |p| Place::Block(p, i * 8));
        added.pointers.push((place, block));
    }
    put_at(out, at + 0x48, &(count as u16).to_le_bytes())?;
    put_at(out, at + 0x14, &(frames as u16).to_le_bytes())?;
    put_at(out, at + 0x18, &new.duration.to_le_bytes())?;
    put_at(out, at + 0x38, &(longest as u32).to_le_bytes())
}

/// Puts the new blocks into pages behind the others; gives the new flags of the system segment.
fn place(out: &mut Resource, added: &mut Added, flags: (u32, u32)) -> Result<u32, ResourceError> {
    let graphics = pages::Pages::from_flags(flags.1).count();
    let info = out.u64(SYS + 8)?;
    // The pages info has room for one address per page, so it grows with them.
    let old = pages::Pages::from_flags(flags.0).count();
    let (placed, room) = pages::append_listing(old, graphics, |room| {
        let mut sizes: Vec<(u64, u64)> = added.blocks.iter().map(|b| (b.len() as u64, 16)).collect();
        if info != 0 {
            sizes.push((16 + 8 * u64::from(room), 16));
        }
        pages::append_merging(flags.0, graphics, &sizes, LARGEST_PAGE)
    })?;
    if info != 0 {
        let mut block = out.bytes(info, 16)?.to_vec();
        block[8] = pages::Pages::from_flags(placed.flags).count() as u8;
        block.resize(16 + 8 * room as usize, 0);
        let block = added.add(block);
        added.pointers.push((Place::File(SYS + 8), block));
    }
    out.system.resize(placed.len as usize, 0);
    let address = |block: usize| SYS + placed.offsets[block];
    for (i, block) in added.blocks.iter().enumerate() {
        put_at(out, address(i), block)?;
    }
    for (place, block) in &added.pointers {
        let at = match place {
            Place::File(at) => *at,
            Place::Block(b, offset) => address(*b) + *offset as u64,
        };
        put_at(out, at, &address(*block).to_le_bytes())?;
    }
    Ok(placed.flags)
}

/// The content of the XML [`to_xml`] gives.
pub fn parse_xml(text: &str) -> Result<Edit, ResourceError> {
    xml::parse(text, ROOT)
}

/// How an animation is written.
type Writer = fn(&mut Resource, &mut Added, &Target, &NewAnimation) -> Result<(), ResourceError>;

/// Writes the animations that differ; gives them with their addresses.
fn write_animations<'a>(
    res: &Resource,
    out: &mut Resource,
    added: &mut Added,
    targets: &[Target],
    edit: &'a Edit,
    writer: Writer,
) -> Result<Vec<(u64, &'a NewAnimation)>, ResourceError> {
    let mut changed: Vec<(u64, &NewAnimation)> = Vec::new();
    for new in &edit.animations {
        let target = find_target(targets, &new.name)?;
        if changed.iter().any(|(at, _)| *at == target.at) {
            return Err(bad(format!("{} is in the XML twice", new.name)));
        }
        if !is_unchanged(&frames(res, target)?, new) {
            writer(out, added, target, new)?;
            changed.push((target.at, new));
        }
    }
    Ok(changed)
}

/// The dictionary `res` (with these page flags) with `edit` applied, as an RSC7 file that was read again;
/// `None` when it changes nothing. Names of clips and animations cannot change.
pub fn write(res: &Resource, flags: (u32, u32), edit: &Edit) -> Result<Option<Vec<u8>>, ResourceError> {
    write_with(res, flags, edit, write_changes)
}

/// Writes the timing of the clips that differ. Whether any does.
fn write_clips(res: &Resource, out: &mut Resource, targets: &[Target], edit: &Edit) -> Result<bool, ResourceError> {
    let mut changed = false;
    for (clip, new) in match_clips(res, &edit.clips)? {
        changed |= write_clip(out, clip, new, targets)?;
    }
    Ok(changed)
}

fn write_with(
    res: &Resource,
    flags: (u32, u32),
    edit: &Edit,
    writer: Writer,
) -> Result<Option<Vec<u8>>, ResourceError> {
    if res.version != VERSION {
        return Err(bad("not a GTA V clip dictionary"));
    }
    let targets = animations(res)?;
    let mut out = res.clone();
    let mut added = Added::default();
    let changed = write_animations(res, &mut out, &mut added, &targets, edit, writer)?;
    let clips_changed = write_clips(res, &mut out, &targets, edit)?;
    if changed.is_empty() && !clips_changed {
        return Ok(None);
    }
    let system_flags = if added.blocks.is_empty() { flags.0 } else { place(&mut out, &mut added, flags)? };
    let file = rage_resource::builder::repack(&out, system_flags, flags.1)?;
    check_written(res, &file, &targets, &changed)?;
    if !clips_changed && is_lost(res, &file, &changed)? {
        return Err(lost_change());
    }
    Ok(Some(file))
}

/// Reads the written file again: the changed animations as they should be, the others as they were.
fn check_written(
    res: &Resource,
    file: &[u8],
    targets: &[Target],
    changed: &[(u64, &NewAnimation)],
) -> Result<(), ResourceError> {
    let back = Resource::from_rsc7(file)?;
    parse_ycd(&back)?;
    for target in targets {
        let read = read_animation(&back, target.at)?;
        match changed.iter().find(|(at, _)| *at == target.at) {
            Some((_, new)) => {
                let frames = new.values.first().map_or(0, Vec::len);
                if read.frames != frames || read.duration.to_bits() != new.duration.to_bits() {
                    return Err(bad(format!("{}: its length reads back wrong", target.name)));
                }
                if let Some(text) = difference(new, &read) {
                    return Err(bad(text));
                }
            }
            None if !is_unchanged(&frames(res, target)?, &frames_from(read, &target.name)) => {
                return Err(bad(format!("{}: reads differently though it was not changed", target.name)));
            }
            None => {}
        }
    }
    Ok(())
}

/// Whether the changed animations read as before in the written file.
fn is_lost(res: &Resource, file: &[u8], changed: &[(u64, &NewAnimation)]) -> Result<bool, ResourceError> {
    let back = Resource::from_rsc7(file)?;
    for (at, new) in changed {
        let read = |res: &Resource| Ok::<_, ResourceError>(frames_from(read_animation(res, *at)?, &new.name));
        if !is_unchanged(&read(res)?, &read(&back)?) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// What [`check`] found in one dictionary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Checked {
    /// Animations written anew; none if there was no room for even one.
    pub animations: usize,
    /// Whether these are all it has; otherwise there was no room for all of them at once.
    pub all: bool,
    /// Whether its last pages were joined to a larger one.
    pub joined: bool,
}

/// Checks the writer on one dictionary, in memory: its own XML changes nothing, and its animations written anew from
/// their own frames, a second longer, read back the same. Where not all fit at once, only the first is written.
pub fn check(res: &Resource, flags: (u32, u32)) -> Result<Checked, ResourceError> {
    let mut edit = parse_xml(&to_xml(res)?)?;
    if write(res, flags, &edit)?.is_some() {
        return Err(bad("the unchanged XML changes something"));
    }
    edit.animations.iter_mut().for_each(|a| a.duration += 1.0);
    let total = edit.animations.len();
    let is_full = |e: &ResourceError| {
        let text = e.to_string();
        text.contains("no room for") || text.contains("the resource already has")
    };
    let mut written = write_with(res, flags, &edit, write_animation);
    if written.as_ref().is_err_and(is_full) {
        edit.animations.truncate(1);
        written = write_with(res, flags, &edit, write_animation);
    }
    if written.as_ref().is_err_and(is_full) {
        return Ok(Checked { animations: 0, all: false, joined: false });
    }
    let file = written?;
    let joined = file.is_some_and(|f| {
        let new = pages::Pages::from_flags(u32::from_le_bytes([f[8], f[9], f[10], f[11]]));
        let old = pages::Pages::from_flags(flags.0);
        new.shift != old.shift || old.counts.iter().zip(new.counts).any(|(&old, new)| new < old)
    });
    Ok(Checked { animations: edit.animations.len(), all: edit.animations.len() == total, joined })
}

#[cfg(test)]
mod tests;
