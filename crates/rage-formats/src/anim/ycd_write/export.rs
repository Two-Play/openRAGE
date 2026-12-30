//! A clip dictionary as the XML [`parse_xml`](super::parse_xml) reads: the names, the timing of the clips and
//! every animation's frames. GTA V's dictionaries ([`gta5`](super::gta5)) have the same form under another root.

use std::fmt::Write;

use rage_resource::{Resource, ResourceError};

use super::super::clip::{RDR2_CLIP_SINGLE, bad};
use super::{
    LAYER, NewAnimation, NewClip, NewLayer, NewPart, PART, RDR2_ROOT, animations_of, clip_addresses, short_name,
    writable,
};

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// The name a pointer leads to, without `pack:/` and its extension.
fn name_at(res: &Resource, pointer: u64) -> String {
    let name = if pointer == 0 { String::new() } else { res.string(pointer).unwrap_or_default() };
    short_name(&name).to_owned()
}

fn float(res: &Resource, at: u64) -> Result<f32, ResourceError> {
    Ok(f32::from_bits(res.u32(at)?))
}

/// The layer at `at`, as its XML reads.
fn layer_of(res: &Resource, at: u64) -> Result<NewLayer, ResourceError> {
    let animation = res.u64(at)?;
    let name = if animation == 0 { String::new() } else { name_at(res, res.u64(animation + 0x30)?) };
    Ok(NewLayer {
        animation: (!name.is_empty()).then_some(name),
        start: float(res, at + 0x28)?,
        end: float(res, at + 0x2C)?,
        rate: float(res, at + 0x30)?,
        keep_remap: res.bytes(at + 0x10, 12)?.iter().any(|&b| b != 0),
    })
}

/// The part at `at` with its layers.
fn part_of(res: &Resource, at: u64) -> Result<NewPart, ResourceError> {
    let (list, count) = (res.u64(at)?, res.u16(at + 8)?);
    let layers = (0..u64::from(count)).map(|i| layer_of(res, list + i * LAYER)).collect::<Result<_, _>>()?;
    Ok(NewPart { duration: float(res, at + 0x10)?, layers })
}

/// Whether the clip has the timing of its one animation in itself.
fn is_single(res: &Resource, clip: u64) -> Result<bool, ResourceError> {
    Ok(res.u32(clip + 0x20)? == RDR2_CLIP_SINGLE)
}

/// The clip at `clip`: its name and timing, as its XML reads.
pub(super) fn clip_of(res: &Resource, clip: u64) -> Result<NewClip, ResourceError> {
    let name = name_at(res, res.u64(clip + 0x28)?);
    let parts = if is_single(res, clip)? {
        let layer = layer_of(res, clip + 0x68)?;
        vec![NewPart { duration: layer.end - layer.start, layers: vec![layer] }]
    } else {
        let (list, count) = (res.u64(clip + 0x68)?, res.u16(clip + 0x70)?);
        (0..u64::from(count)).map(|i| part_of(res, list + i * PART)).collect::<Result<_, _>>()?
    };
    Ok(NewClip { name, parts })
}

fn layer_xml(out: &mut String, layer: &NewLayer) {
    if let Some(name) = &layer.animation {
        let _ = writeln!(out, "<Animation>pack:/{}.anim</Animation>", escape(name));
    }
    for (tag, value) in [("StartTime", layer.start), ("EndTime", layer.end), ("Speed", layer.rate)] {
        let _ = writeln!(out, "<{tag} value=\"{value}\" />");
    }
    if layer.keep_remap {
        out.push_str("<Unknown_10 />\n");
    }
}

fn part_xml(out: &mut String, part: &NewPart) {
    let _ = writeln!(out, "<Item>\n<Duration value=\"{}\" />\n<Clips>", part.duration);
    for layer in &part.layers {
        out.push_str("<Item>\n");
        layer_xml(out, layer);
        out.push_str("</Item>\n");
    }
    out.push_str("</Clips>\n</Item>\n");
}

fn clip_xml(out: &mut String, clip: &NewClip, single: bool) {
    let _ = writeln!(out, "<Item>\n<Name>pack:/{}.clip</Name>", escape(&clip.name));
    if single {
        clip.parts.iter().flat_map(|p| &p.layers).for_each(|l| layer_xml(out, l));
    } else {
        out.push_str("<Parts>\n");
        clip.parts.iter().for_each(|p| part_xml(out, p));
        out.push_str("</Parts>\n");
    }
    out.push_str("</Item>\n");
}

/// How many of a value's components a track of this format has.
pub(super) fn components(format: u8) -> Result<usize, ResourceError> {
    match format {
        0 => Ok(3),
        1 => Ok(4),
        2 => Ok(1),
        3 => Ok(2),
        other => Err(bad(format!("a track of an unknown format ({other})"))),
    }
}

/// Whether the first `count` components are the same to the bit on every frame.
fn is_constant(values: &[[f32; 4]], count: usize) -> bool {
    let bits = |v: &[f32; 4]| v.map(f32::to_bits);
    values.iter().all(|v| bits(v)[..count] == bits(&values[0])[..count])
}

/// One channel holding the same value on every frame.
fn static_channel(out: &mut String, format: u8, v: [f32; 4]) {
    let _ = match format {
        0 => {
            writeln!(out, "<Item type=\"StaticVector3\"><Value x=\"{}\" y=\"{}\" z=\"{}\" /></Item>", v[0], v[1], v[2])
        }
        1 => writeln!(
            out,
            "<Item type=\"StaticQuaternion\"><Value x=\"{}\" y=\"{}\" z=\"{}\" w=\"{}\" /></Item>",
            v[0], v[1], v[2], v[3]
        ),
        _ => writeln!(out, "<Item type=\"StaticFloat\"><Value value=\"{}\" /></Item>", v[0]),
    };
}

/// One float of a track over the frames.
fn float_channel(out: &mut String, values: &[[f32; 4]], component: usize) {
    let first = values[0][component];
    if values.iter().all(|v| v[component].to_bits() == first.to_bits()) {
        let _ = writeln!(out, "<Item type=\"StaticFloat\"><Value value=\"{first}\" /></Item>");
        return;
    }
    out.push_str("<Item type=\"QuantizeFloat\"><Values>");
    for (i, v) in values.iter().enumerate() {
        let _ = write!(out, "{}{}", if i % 10 == 0 { "\n" } else { " " }, v[component]);
    }
    out.push_str("\n</Values></Item>\n");
}

fn track_xml(out: &mut String, format: u8, values: &[[f32; 4]], single: bool) -> Result<(), ResourceError> {
    let components = components(format)?;
    out.push_str("<Item>\n<Channels>\n");
    let constant = is_constant(values, if single { 1 } else { components });
    // A track can be one static float in every block and still differ from
    // block to block: then it needs its frames.
    if single && constant {
        static_channel(out, 2, values[0]);
    } else if constant && format != 3 {
        static_channel(out, format, values[0]);
    } else {
        (0..components).for_each(|c| float_channel(out, values, c));
    }
    out.push_str("</Channels>\n</Item>\n");
    Ok(())
}

fn animation_xml(out: &mut String, animation: &NewAnimation, rdr2: bool) -> Result<(), ResourceError> {
    let frames = animation.values.first().map_or(0, Vec::len);
    let _ = writeln!(out, "<Item>\n<Name>pack:/{}.anim</Name>", escape(&animation.name));
    let _ = writeln!(out, "<FrameCount value=\"{frames}\" />");
    if rdr2 {
        let _ = writeln!(out, "<SequenceSize value=\"{}\" />", frames.div_ceil(16) * 16 - 1);
    }
    let _ = writeln!(out, "<Duration value=\"{}\" />\n<BoneIds>", animation.duration);
    for t in &animation.tracks {
        // (GTA VI has hashes of names for them.)
        let (bone, track) = match t.kind_hash {
            0 => (t.bone.to_string(), t.track.to_string()),
            kind => (format!("0x{:08X}", t.bone_hash), format!("0x{kind:08X}")),
        };
        let _ = writeln!(
            out,
            "<Item><BoneId value=\"{bone}\" /><TrackId value=\"{track}\" /><TypeId value=\"{}\" /></Item>",
            t.format
        );
    }
    let _ = writeln!(out, "</BoneIds>\n<Sequences>\n<Item>\n<FrameCount value=\"{frames}\" />\n<Tracks>");
    for (k, (track, values)) in animation.tracks.iter().zip(&animation.values).enumerate() {
        track_xml(out, track.format, values, animation.single.contains(&k))?;
    }
    out.push_str("</Tracks>\n</Item>\n</Sequences>\n</Item>\n");
    Ok(())
}

/// A clip dictionary (`.ycd`) as XML, called `name` in it if there is one. Animations without tracks or frames are
/// left out, as are the clips' tags and properties: [`write_rdr2`](super::write_rdr2) keeps the template's.
pub fn to_xml(res: &Resource, name: Option<&str>) -> Result<String, ResourceError> {
    let clips = clip_addresses(res)?
        .into_iter()
        .map(|clip| Ok((clip_of(res, clip)?, is_single(res, clip)?)))
        .collect::<Result<Vec<_>, ResourceError>>()?;
    dictionary(RDR2_ROOT, name, &clips, &animations_of(res)?)
}

/// The XML of a dictionary with these clips (and whether each has one animation's timing in itself) and animations.
pub(super) fn dictionary(
    root: &str,
    name: Option<&str>,
    clips: &[(NewClip, bool)],
    animations: &[NewAnimation],
) -> Result<String, ResourceError> {
    let mut out = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<{root} version=\"0\">\n");
    if let Some(name) = name {
        let _ = writeln!(out, "<Name>{}</Name>", escape(name));
    }
    out.push_str("<Clips>\n");
    clips.iter().for_each(|(clip, single)| clip_xml(&mut out, clip, *single));
    out.push_str("</Clips>\n<AnimDict>\n<Animations>\n");
    for animation in animations.iter().filter(|a| writable(a)) {
        animation_xml(&mut out, animation, root == RDR2_ROOT)?;
    }
    let _ = writeln!(out, "</Animations>\n</AnimDict>\n</{root}>");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::track_xml;

    #[test]
    fn a_single_float_that_differs_between_blocks_keeps_its_frames() {
        let xml = |values: &[[f32; 4]]| {
            let mut out = String::new();
            track_xml(&mut out, 2, values, true).unwrap();
            out
        };
        assert!(xml(&[[0.5, 0.0, 0.0, 1.0]; 2]).contains("StaticFloat"));
        assert!(xml(&[[0.5, 0.0, 0.0, 1.0], [0.25, 0.0, 0.0, 1.0]]).contains("QuantizeFloat"));
    }
}
