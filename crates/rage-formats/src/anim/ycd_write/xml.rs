//! Reading the XML of a Red Dead Redemption 2 clip dictionary
//! (`RDR2ClipDictionary`), as animation exporters write it: the names, the
//! timing of the clips and the channels of the animations.

use rage_resource::ResourceError;
use roxmltree::{Document, Node};

use super::super::clip::{BoneTrack, bad};
use super::super::clip6::track_of;
use super::{Edit, MAX_FRAMES, NewAnimation, NewClip, NewLayer, NewPart, short_name};

type XmlNode<'a, 'i> = Node<'a, 'i>;

fn child<'a, 'i>(node: XmlNode<'a, 'i>, tag: &str) -> Option<XmlNode<'a, 'i>> {
    node.children().find(|c| c.has_tag_name(tag))
}

fn required<'a, 'i>(node: XmlNode<'a, 'i>, tag: &str) -> Result<XmlNode<'a, 'i>, ResourceError> {
    child(node, tag).ok_or_else(|| bad(format!("XML: <{}> has no <{tag}>", node.tag_name().name())))
}

/// The `<Item>` children of the child `tag` (none without it).
fn items<'a, 'i>(node: XmlNode<'a, 'i>, tag: &str) -> impl Iterator<Item = XmlNode<'a, 'i>> {
    child(node, tag).into_iter().flat_map(|c| c.children().filter(|i| i.has_tag_name("Item")))
}

fn text<'a>(node: XmlNode<'a, '_>, tag: &str) -> Result<&'a str, ResourceError> {
    Ok(required(node, tag)?.text().unwrap_or("").trim())
}

fn attribute(node: XmlNode, name: &str) -> Result<f32, ResourceError> {
    let value = node.attribute(name).and_then(|v| v.parse().ok());
    value.ok_or_else(|| bad(format!("XML: <{}> needs a number in {name}", node.tag_name().name())))
}

/// The `value` of the child `tag`; `default` without the child.
fn number(node: XmlNode, tag: &str, default: f32) -> Result<f32, ResourceError> {
    child(node, tag).map_or(Ok(default), |c| attribute(c, "value"))
}

/// One channel of a track.
enum Source {
    /// A static quaternion, vector or float.
    Fixed(Vec<f32>),
    /// One float per frame (the last one repeats).
    Frames(Vec<f32>),
    /// The component of a quaternion derived from the other three.
    Cached(usize),
}

/// The values of a channel with one float per frame.
fn frame_values(node: XmlNode) -> Result<Source, ResourceError> {
    let values = text(node, "Values")?
        .split_whitespace()
        .map(|v| v.parse().map_err(|_| bad(format!("XML: {v} is not a number"))))
        .collect::<Result<Vec<f32>, _>>()?;
    if values.is_empty() {
        return Err(bad("XML: a channel without values"));
    }
    Ok(Source::Frames(values))
}

/// A channel of one static value, its parts in the attributes `names`.
fn fixed_value(node: XmlNode, names: &[&str]) -> Result<Source, ResourceError> {
    let value = required(node, "Value")?;
    Ok(Source::Fixed(names.iter().map(|n| attribute(value, n)).collect::<Result<_, _>>()?))
}

/// The index the derived component of a quaternion goes to.
fn cached_value(node: XmlNode) -> Result<Source, ResourceError> {
    let index = attribute(required(node, "QuatIndex")?, "value")?;
    if ![0.0, 1.0, 2.0, 3.0].contains(&index) {
        return Err(bad("XML: QuatIndex must be 0, 1, 2 or 3"));
    }
    Ok(Source::Cached(index as usize))
}

fn read_channel(node: XmlNode) -> Result<Source, ResourceError> {
    match node.attribute("type").unwrap_or("") {
        "StaticQuaternion" => fixed_value(node, &["x", "y", "z", "w"]),
        "StaticVector3" => fixed_value(node, &["x", "y", "z"]),
        "StaticFloat" => fixed_value(node, &["value"]),
        "CachedQuaternion1" | "CachedQuaternion2" => cached_value(node),
        "RawFloat" | "QuantizeFloat" | "IndirectQuantizeFloat" | "LinearFloat" | "IncrementalFloat" => {
            frame_values(node)
        }
        other => Err(bad(format!("XML: unknown channel type {other}"))),
    }
}

/// Whether the channels give exactly the values of a track of this format: a
/// vector three floats, a quaternion four (or three and the derived one). Some
/// exporters write four floats and a cached channel: the floats are used.
fn channels_fit(channels: &[Source], format: u8) -> bool {
    let floats: usize = channels
        .iter()
        .map(|c| match c {
            Source::Fixed(v) => v.len(),
            Source::Frames(_) => 1,
            Source::Cached(_) => 0,
        })
        .sum();
    let cached = channels.iter().filter(|c| matches!(c, Source::Cached(_))).count();
    let shape = (floats, cached);
    match format {
        0 => shape == (3, 0),
        1 => matches!(shape, (4, 0 | 1) | (3, 1)),
        2 => shape == (1, 0),
        3 => shape == (2, 0),
        _ => false,
    }
}

/// The value of a track at a frame: its channels' components in order, with
/// the cached one of a quaternion put at its index.
fn value_at(channels: &[Source], frame: usize) -> [f32; 4] {
    let mut parts = Vec::with_capacity(4);
    let mut cached = None;
    for channel in channels {
        match channel {
            Source::Fixed(v) => parts.extend_from_slice(v),
            Source::Frames(v) => parts.extend(v.get(frame).or(v.last())),
            Source::Cached(index) => cached = Some(*index),
        }
    }
    if let Some(index) = cached.filter(|_| parts.len() == 3) {
        let derived = (1.0 - parts.iter().map(|c| c * c).sum::<f32>()).max(0.0).sqrt();
        parts.insert(index.min(3), derived);
    }
    std::array::from_fn(|i| parts.get(i).copied().unwrap_or(0.0))
}

/// Whether a track is given as one static float.
fn is_single(channels: &[Source]) -> bool {
    matches!(channels, [Source::Fixed(v)] if v.len() == 1)
}

/// The frames a sequence says it has.
fn frame_count(node: XmlNode) -> Result<usize, ResourceError> {
    let frames = number(node, "FrameCount", 0.0)?;
    if !(0.0..=MAX_FRAMES as f32).contains(&frames) {
        return Err(bad(format!("XML: a FrameCount must be from 0 to {MAX_FRAMES}")));
    }
    Ok(frames as usize)
}

/// Whether neighbouring sequences repeat a frame (the last of one is the first
/// of the next, as in the game's files): the animation's `FrameCount` tells.
fn sequences_overlap(animation: XmlNode, sequences: &[XmlNode]) -> Result<bool, ResourceError> {
    let counts = sequences.iter().map(|&s| frame_count(s)).collect::<Result<Vec<_>, _>>()?;
    let sum: usize = counts.iter().sum();
    let joints = counts.len().saturating_sub(1);
    if child(animation, "FrameCount").is_none() && joints == 0 {
        return Ok(false);
    }
    required(animation, "FrameCount")?;
    let total = frame_count(animation)?;
    if total == sum {
        Ok(false)
    } else if total + joints == sum {
        Ok(true)
    } else {
        Err(bad(format!("XML: an animation of {total} frames has sequences with {sum}")))
    }
}

/// The channels of track `k` in a sequence of so many frames, which must fit both.
fn track_channels(node: XmlNode, k: usize, track: &BoneTrack, frames: usize) -> Result<Vec<Source>, ResourceError> {
    let channels = items(node, "Channels").map(read_channel).collect::<Result<Vec<_>, _>>()?;
    let who = format!("track {k} (bone {})", track.bone_text());
    if channels.iter().any(|c| matches!(c, Source::Frames(v) if v.len() > frames)) {
        return Err(bad(format!("XML: {who} has more values than {frames} frames")));
    }
    if !is_single(&channels) && !channels_fit(&channels, track.format) {
        return Err(bad(format!("XML: {who} has channels that do not fit TypeId {}", track.format)));
    }
    Ok(channels)
}

/// The frames of one sequence, added to `values` without the first `skip`; the
/// tracks given as one static float are added to `single`.
fn read_sequence(
    node: XmlNode,
    skip: usize,
    tracks: &[BoneTrack],
    values: &mut [Vec<[f32; 4]>],
    single: &mut Vec<usize>,
) -> Result<(), ResourceError> {
    let frames = frame_count(node)?;
    let nodes: Vec<XmlNode> = items(node, "Tracks").collect();
    let total = values.first().map_or(0, Vec::len) + frames.saturating_sub(skip);
    if nodes.len() != values.len() || total > MAX_FRAMES {
        return Err(bad("XML: a sequence needs one track per bone id and a sensible frame count"));
    }
    for (k, (track, out)) in nodes.into_iter().zip(values).enumerate() {
        let channels = track_channels(track, k, &tracks[k], frames)?;
        if is_single(&channels) && !single.contains(&k) {
            single.push(k);
        }
        out.extend((skip..frames).map(|f| value_at(&channels, f)));
    }
    Ok(())
}

/// The hash (`0x` and hexadecimal digits) in the `value` of the child `tag`; `None` for another value.
fn hash(node: XmlNode, tag: &str) -> Option<u32> {
    u32::from_str_radix(child(node, tag)?.attribute("value")?.strip_prefix("0x")?, 16).ok()
}

fn read_track(node: XmlNode) -> Result<BoneTrack, ResourceError> {
    if let Some((bone_hash, kind_hash)) = hash(node, "BoneId").zip(hash(node, "TrackId")) {
        let format = number(node, "TypeId", 0.0)? as u8;
        return Ok(BoneTrack { bone: 0, format, track: track_of(kind_hash), bone_hash, kind_hash });
    }
    Ok(BoneTrack {
        bone: number(node, "BoneId", 0.0)? as u16,
        track: number(node, "TrackId", 0.0)? as u8,
        format: number(node, "TypeId", 0.0)? as u8,
        ..Default::default()
    })
}

fn read_animation(node: XmlNode) -> Result<NewAnimation, ResourceError> {
    let tracks = items(node, "BoneIds").map(read_track).collect::<Result<Vec<_>, _>>()?;
    let mut values = vec![Vec::new(); tracks.len()];
    let mut single = Vec::new();
    let sequences: Vec<XmlNode> = items(node, "Sequences").collect();
    let overlap = sequences_overlap(node, &sequences)?;
    for (i, &sequence) in sequences.iter().enumerate() {
        let skip = usize::from(overlap && i > 0);
        read_sequence(sequence, skip, &tracks, &mut values, &mut single)?;
    }
    // A track that changes from one sequence to the next is not a single value.
    single.retain(|&k| values[k].windows(2).all(|w| w[0] == w[1]));
    let name = short_name(text(node, "Name")?).to_owned();
    Ok(NewAnimation { name, duration: number(node, "Duration", 0.0)?, tracks, values, single })
}

fn read_layer(node: XmlNode) -> Result<NewLayer, ResourceError> {
    let animation = child(node, "Animation").and_then(|a| a.text()).map(str::trim).filter(|a| !a.is_empty());
    Ok(NewLayer {
        animation: animation.map(|a| short_name(a).to_owned()),
        start: number(node, "StartTime", 0.0)?,
        end: number(node, "EndTime", 0.0)?,
        rate: number(node, "Speed", 1.0)?,
        keep_remap: child(node, "Unknown_10").is_some(),
    })
}

/// A clip with a list of parts, or with one animation's timing in the clip itself.
fn read_clip(node: XmlNode) -> Result<NewClip, ResourceError> {
    let parts = if child(node, "Parts").is_some() {
        items(node, "Parts")
            .map(|p| {
                let layers = items(p, "Clips").map(read_layer).collect::<Result<_, _>>()?;
                Ok(NewPart { duration: number(p, "Duration", 0.0)?, layers })
            })
            .collect::<Result<_, ResourceError>>()?
    } else {
        let layer = read_layer(node)?;
        vec![NewPart { duration: layer.end - layer.start, layers: vec![layer] }]
    };
    Ok(NewClip { name: short_name(text(node, "Name")?).to_owned(), parts })
}

/// The content of a clip dictionary's XML with the root element `tag`.
pub(super) fn parse(xml: &str, tag: &str) -> Result<Edit, ResourceError> {
    let doc = Document::parse(xml).map_err(|e| bad(format!("XML: {e}")))?;
    let root = doc.root_element();
    if !root.has_tag_name(tag) {
        return Err(bad(format!("XML: not a clip dictionary of this game (<{tag}>)")));
    }
    let clips = items(root, "Clips").map(read_clip).collect::<Result<_, _>>()?;
    let animations = child(root, "AnimDict")
        .into_iter()
        .flat_map(|d| items(d, "Animations"))
        .map(read_animation)
        .collect::<Result<_, _>>()?;
    let name = child(root, "Name").and_then(|n| n.text()).map(|n| n.trim().to_owned()).filter(|n| !n.is_empty());
    Ok(Edit { name, animations, clips })
}
