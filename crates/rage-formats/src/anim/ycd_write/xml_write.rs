//! The XML of a Red Dead Redemption 2 clip dictionary, in the form [`parse_xml`](super::parse_xml) reads.
//!
//! Every value is written out: a track that does not move as one static value, the others as one channel of plain
//! floats per component. Tags, time remapping and flags are not in it; they stay the file's.

use rage_resource::{Resource, ResourceError};

use super::super::clip::{bad, map_objects};
use super::*;
use crate::xml::Writer;

/// The layer at `at`, as the XML gives it.
fn layer_of(res: &Resource, at: u64, targets: &[Target]) -> Result<NewLayer, ResourceError> {
    let animation = res.u64(at)?;
    let float = |offset: u64| res.u32(at + offset).map(f32::from_bits);
    Ok(NewLayer {
        animation: targets.iter().find(|t| t.at == animation).map(|t| t.name.clone()).filter(|n| !n.is_empty()),
        start: float(0x28)?,
        end: float(0x2C)?,
        rate: float(0x30)?,
        keep_remap: true,
    })
}

/// The part at `at` with its layers.
fn part_of(res: &Resource, at: u64, targets: &[Target]) -> Result<NewPart, ResourceError> {
    let list = res.u64(at)?;
    let layers = (0..u64::from(res.u16(at + 8)?)).map(|i| layer_of(res, list + i * LAYER, targets));
    Ok(NewPart { duration: f32::from_bits(res.u32(at + 0x10)?), layers: layers.collect::<Result<_, _>>()? })
}

/// The clip at `clip`: its name and timing.
pub(super) fn clip_of(res: &Resource, clip: u64, targets: &[Target]) -> Result<NewClip, ResourceError> {
    let name = short_name(&res.string(res.u64(clip + 0x28)?)?).to_owned();
    let parts = if res.u32(clip + 0x20)? == 1 {
        let layer = layer_of(res, clip + 0x68, targets)?;
        vec![NewPart { duration: layer.end - layer.start, layers: vec![layer] }]
    } else {
        let list = res.u64(clip + 0x68)?;
        let parts = (0..u64::from(res.u16(clip + 0x70)?)).map(|i| part_of(res, list + i * PART, targets));
        parts.collect::<Result<_, _>>()?
    };
    Ok(NewClip { name, parts })
}

/// How many of a value's components a track of this format has.
pub(super) fn components(format: u8) -> Result<usize, ResourceError> {
    match format {
        0 => Ok(3),
        1 => Ok(4),
        2 => Ok(1),
        3 => Ok(2),
        other => Err(bad(format!("a track of the unknown format {other}"))),
    }
}

fn write_layer(w: &mut Writer, level: usize, layer: &NewLayer) {
    if let Some(name) = &layer.animation {
        w.text(level, "Animation", name);
    }
    for (tag, value) in [("StartTime", layer.start), ("EndTime", layer.end), ("Speed", layer.rate)] {
        w.value(level, tag, &value.to_string());
    }
    // Says that the time remapping of the file stays.
    w.empty(level, "Unknown_10");
}

fn write_clip(w: &mut Writer, clip: &NewClip, single: bool) {
    w.open(2, "Item");
    w.text(3, "Name", &clip.name);
    if single {
        clip.parts.iter().flat_map(|p| &p.layers).for_each(|l| write_layer(w, 3, l));
    } else {
        w.open(3, "Parts");
        for part in &clip.parts {
            w.open(4, "Item");
            w.value(5, "Duration", &part.duration.to_string());
            w.open(5, "Clips");
            for layer in &part.layers {
                w.open(6, "Item");
                write_layer(w, 7, layer);
                w.close(6, "Item");
            }
            w.close(5, "Clips");
            w.close(4, "Item");
        }
        w.close(3, "Parts");
    }
    w.close(2, "Item");
}

/// The channels of one track.
fn write_track(w: &mut Writer, format: u8, values: &[[f32; 4]]) -> Result<(), ResourceError> {
    let count = components(format)?;
    w.open(7, "Item");
    w.open(8, "Channels");
    let bits = |v: &[f32; 4]| v.map(f32::to_bits);
    let still = values.windows(2).all(|v| bits(&v[0])[..count] == bits(&v[1])[..count]);
    let first = values.first().filter(|_| still && matches!(format, 0..=2));
    if let Some([x, y, z, q]) = first {
        let (kind, value) = match format {
            0 => ("StaticVector3", format!("Value x=\"{x}\" y=\"{y}\" z=\"{z}\"")),
            1 => ("StaticQuaternion", format!("Value x=\"{x}\" y=\"{y}\" z=\"{z}\" w=\"{q}\"")),
            _ => ("StaticFloat", format!("Value value=\"{x}\"")),
        };
        w.open(9, &format!("Item type=\"{kind}\""));
        w.empty(10, &value);
        w.close(9, "Item");
    } else {
        for i in 0..count {
            let numbers: Vec<String> = values.iter().map(|v| v[i].to_string()).collect();
            w.open(9, "Item type=\"RawFloat\"");
            w.text(10, "Values", &numbers.join(" "));
            w.close(9, "Item");
        }
    }
    w.close(8, "Channels");
    w.close(7, "Item");
    Ok(())
}

fn write_animation(w: &mut Writer, a: &NewAnimation) -> Result<(), ResourceError> {
    let frames = a.values.first().map_or(0, Vec::len).to_string();
    w.open(3, "Item");
    w.text(4, "Name", &a.name);
    w.value(4, "Duration", &a.duration.to_string());
    w.value(4, "FrameCount", &frames);
    w.open(4, "BoneIds");
    for t in &a.tracks {
        w.open(5, "Item");
        for (tag, value) in [("BoneId", t.bone), ("TrackId", t.track.into()), ("TypeId", t.format.into())] {
            w.value(6, tag, &value.to_string());
        }
        w.close(5, "Item");
    }
    w.close(4, "BoneIds");
    w.open(4, "Sequences");
    w.open(5, "Item");
    w.value(6, "FrameCount", &frames);
    w.open(6, "Tracks");
    for (t, values) in a.tracks.iter().zip(&a.values) {
        write_track(w, t.format, values)?;
    }
    w.close(6, "Tracks");
    w.close(5, "Item");
    w.close(4, "Sequences");
    w.close(3, "Item");
    Ok(())
}

/// The dictionary as XML: the timing of its clips and every frame of its animations.
pub fn to_xml(res: &Resource) -> Result<String, ResourceError> {
    let targets = targets(res)?;
    let clips = map_objects(res, res.u64(SYS + 0x48)?, res.u16(SYS + 0x50)?.into())?
        .into_iter()
        .map(|clip| Ok((clip_of(res, clip, &targets)?, res.u32(clip + 0x20)? == 1)))
        .collect::<Result<Vec<_>, ResourceError>>()?;
    dictionary(RDR2_ROOT, &clips, &animations_of(res)?)
}

/// The XML of a dictionary with these clips (and whether each has one animation's timing in itself) and animations.
pub(super) fn dictionary(
    root: &str,
    clips: &[(NewClip, bool)],
    animations: &[NewAnimation],
) -> Result<String, ResourceError> {
    let mut w = Writer::with_limit(usize::MAX);
    w.open(0, root);
    w.open(1, "Clips");
    clips.iter().for_each(|(clip, single)| write_clip(&mut w, clip, *single));
    w.close(1, "Clips");
    w.open(1, "AnimDict");
    w.open(2, "Animations");
    for a in animations.iter().filter(|a| writable(a)) {
        write_animation(&mut w, a)?;
    }
    w.close(2, "Animations");
    w.close(1, "AnimDict");
    w.close(0, root);
    Ok(w.finish().0)
}
