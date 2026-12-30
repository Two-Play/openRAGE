//! Writing the [`Drawable`] as `RDR2Drawable` XML.

use std::fmt::Write;

use super::skeleton::flag_names;
use super::{Drawable, Entry, Geometry, Model, Param, Shader, Skeleton, vertex_layout_values};

const LEVELS: [(&str, &str, &str); 4] = [
    ("LodHigh", "LodDistHigh", "FlagsHigh"),
    ("LodMed", "LodDistMed", "FlagsMed"),
    ("LodLow", "LodDistLow", "FlagsLow"),
    ("LodVeryLow", "LodDistVlow", "FlagsVlow"),
];
const INDICES_PER_LINE: usize = 24;

/// `text` for an element or attribute, without the control characters XML
/// cannot hold.
fn escape(text: &str) -> String {
    let text: String = text.chars().filter(|&c| c >= ' ' || "\t\n\r".contains(c)).collect();
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn vector(out: &mut String, tag: &str, [x, y, z]: [f32; 3]) {
    let _ = writeln!(out, "<{tag} x=\"{x}\" y=\"{y}\" z=\"{z}\" />");
}

fn value(out: &mut String, tag: &str, value: impl std::fmt::Display) {
    let _ = writeln!(out, "<{tag} value=\"{value}\" />");
}

fn text(out: &mut String, tag: &str, text: &str) {
    let _ = writeln!(out, "<{tag}>{}</{tag}>", escape(text));
}

fn bounds(out: &mut String, bounds: Option<([f32; 3], [f32; 3])>) {
    if let Some((min, max)) = bounds {
        vector(out, "BoundingBoxMin", min);
        vector(out, "BoundingBoxMax", max);
    }
}

fn four(out: &mut String, values: &[f32]) {
    for (axis, v) in ["x", "y", "z", "w"].iter().zip(values) {
        let _ = write!(out, " {axis}=\"{v}\"");
    }
}

fn constant(out: &mut String, values: &[f32], length: u32) {
    if length <= 16 {
        four(out, values);
        out.push_str(" />\n");
        return;
    }
    out.push_str(">\n<Array>\n");
    for chunk in values.chunks(4) {
        out.push_str("<Item");
        four(out, chunk);
        out.push_str(" />\n");
    }
    out.push_str("</Array>\n</Item>\n");
}

fn param(out: &mut String, p: &Param) {
    let name = escape(p.name());
    match p {
        Param::Texture { index, texture, .. } => {
            let texture = escape(texture.as_deref().unwrap_or(""));
            let _ = writeln!(
                out,
                "<Item name=\"{name}\" type=\"Texture\" index=\"{index}\" texture=\"{texture}\" flags=\"0\" />"
            );
        }
        Param::Sampler { index, sampler, .. } => {
            let _ = writeln!(out, "<Item name=\"{name}\" type=\"Sampler\" index=\"{index}\" sampler=\"{sampler}\" />");
        }
        Param::Unknown { index, .. } => {
            let _ = writeln!(out, "<Item name=\"{name}\" type=\"Unknown\" index=\"{index}\" />");
        }
        Param::Constant { buffer, offset, length, values, .. } => {
            let _ = write!(
                out,
                "<Item name=\"{name}\" type=\"CBuffer\" buffer=\"{buffer}\" offset=\"{offset}\" length=\"{length}\""
            );
            constant(out, values, *length);
        }
    }
}

fn shader(out: &mut String, s: &Shader) {
    out.push_str("<Item>\n");
    text(out, "Name", &s.name);
    value(out, "DrawBucket", s.draw_bucket);
    value(out, "DrawBucketFlag", if s.draw_bucket_flag { "True" } else { "False" });
    out.push_str("<Parameters>\n");
    let sizes: Vec<String> = s.buffer_sizes.iter().map(u32::to_string).collect();
    text(out, "BufferSizes", &sizes.join(" "));
    out.push_str("<Items>\n");
    s.params.iter().for_each(|p| param(out, p));
    out.push_str("</Items>\n</Parameters>\n</Item>\n");
}

fn vertices(out: &mut String, g: &Geometry) {
    out.push_str("<Vertices>\n");
    let stride = g.stride().max(1);
    for vertex in g.values.chunks_exact(stride) {
        let mut rest = vertex;
        for (i, e) in g.layout.iter().enumerate() {
            let (values, after) = rest.split_at(vertex_layout_values(*e));
            rest = after;
            for (k, v) in values.iter().enumerate() {
                let gap = if k > 0 {
                    " "
                } else if i > 0 {
                    "\t"
                } else {
                    ""
                };
                let _ = write!(out, "{gap}{v}");
            }
        }
        out.push('\n');
    }
    out.push_str("</Vertices>\n");
}

fn indices(out: &mut String, list: &[u32]) {
    out.push_str("<Indices>\n");
    for line in list.chunks(INDICES_PER_LINE) {
        let line: Vec<String> = line.iter().map(u32::to_string).collect();
        out.push_str(&line.join(" "));
        out.push('\n');
    }
    out.push_str("</Indices>\n");
}

fn geometry(out: &mut String, g: &Geometry) {
    out.push_str("<Item>\n");
    value(out, "ShaderID", g.shader);
    bounds(out, g.bounds);
    value(out, "ColourSemantic", g.colour_semantic);
    out.push_str("<VertexLayout>\n");
    text(out, "Semantics", &g.layout.iter().map(|e| e.letter).collect::<String>());
    text(out, "Formats", &g.layout.iter().map(|e| e.format.to_string()).collect::<String>());
    value(out, "NonInterleaved", "True");
    out.push_str("</VertexLayout>\n");
    vertices(out, g);
    indices(out, &g.indices);
    out.push_str("</Item>\n");
}

fn model(out: &mut String, m: &Model) {
    out.push_str("<Item>\n");
    value(out, "BoneIndex", m.bone);
    if !m.bones.is_empty() {
        value(out, "HasSkin", "True");
        value(out, "BonesCount", m.bones.len());
        let tags: Vec<String> = m.bones.iter().map(u16::to_string).collect();
        text(out, "BoneMapping", &tags.join(" "));
    } else if m.unlisted_bones != 0 {
        value(out, "HasSkin", "True");
        value(out, "BonesCount", m.unlisted_bones);
    }
    bounds(out, m.bounds);
    out.push_str("<Geometries>\n");
    m.geometries.iter().for_each(|g| geometry(out, g));
    out.push_str("</Geometries>\n</Item>\n");
}

fn skeleton(out: &mut String, s: &Skeleton) {
    out.push_str("<Skeleton>\n");
    value(out, "Unknown_24", s.unknown_24);
    for (tag, hash) in ["Unknown_50", "Unknown_54", "Unknown_58"].iter().zip(s.hashes) {
        text(out, tag, &format!("unk_0x{hash:08X}"));
    }
    value(out, "Unknown_60", s.unknown_60);
    value(out, "ParentBoneTag", s.parent_bone_tag);
    out.push_str("<Bones>\n");
    for b in &s.bones {
        out.push_str("<Item>\n");
        text(out, "Name", &b.name);
        value(out, "Tag", b.tag);
        value(out, "Index", b.index);
        value(out, "ParentIndex", b.parent);
        value(out, "NextSiblingIndex", b.next_sibling);
        value(out, "LastSiblingIndex", b.last_sibling);
        text(out, "Flags", &flag_names(b.flags));
        let [x, y, z, w] = b.rotation;
        let _ = writeln!(out, "<Rotation x=\"{x}\" y=\"{y}\" z=\"{z}\" w=\"{w}\" />");
        vector(out, "Position", b.position);
        vector(out, "Scale", b.scale);
        let [x, y, z, w] = b.column;
        let _ = writeln!(out, "<TransformUnk x=\"{x}\" y=\"{y}\" z=\"{z}\" w=\"{w}\" />");
        out.push_str("</Item>\n");
    }
    out.push_str("</Bones>\n</Skeleton>\n");
}

/// The list of the textures the drawable carries; their pictures are DDS files
/// in a folder next to the XML.
fn texture_list(out: &mut String, textures: &[String]) {
    out.push_str("<TextureDictionary version=\"1\">\n<Textures>\n");
    for name in textures {
        out.push_str("<Item>\n");
        text(out, "Name", name);
        value(out, "Flags", 0);
        out.push_str("</Item>\n");
    }
    out.push_str("</Textures>\n</TextureDictionary>\n");
}

/// What is inside the root element of a drawable, or an `Item` of a dictionary.
fn drawable(out: &mut String, d: &Drawable, textures: &[String]) {
    text(out, "Name", &d.name);
    vector(out, "BoundingSphereCenter", d.sphere.0);
    value(out, "BoundingSphereRadius", d.sphere.1);
    bounds(out, Some(d.bounds));
    for (k, (_, distance, flags)) in LEVELS.into_iter().enumerate() {
        if let Some(v) = d.distances[k] {
            value(out, distance, v);
        }
        if let Some(v) = d.flags[k] {
            value(out, flags, v);
        }
    }
    out.push_str("<ShaderGroup>\n");
    if !textures.is_empty() {
        texture_list(out, textures);
    }
    out.push_str("<Shaders>\n");
    d.shaders.iter().for_each(|s| shader(out, s));
    out.push_str("</Shaders>\n</ShaderGroup>\n");
    if let Some(s) = &d.skeleton {
        skeleton(out, s);
    }
    for (k, (tag, _, _)) in LEVELS.into_iter().enumerate().filter(|(k, _)| !d.lods[*k].is_empty()) {
        let _ = writeln!(out, "<{tag}>\n<Models>");
        d.lods[k].iter().for_each(|m| model(out, m));
        let _ = writeln!(out, "</Models>\n</{tag}>");
    }
    if let Some(collision) = &d.collision {
        out.push_str(collision.trim_end());
        out.push('\n');
    }
}

/// The `RDR2Drawable` document of a drawable that carries `textures`.
pub fn ydr_xml(d: &Drawable, textures: &[String]) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<RDR2Drawable version=\"1\">\n");
    drawable(&mut out, d, textures);
    out.push_str("</RDR2Drawable>\n");
    out
}

/// The `RDR2Fragment` document of a fragment's main drawable. Physics, parts and
/// cloth are not part of it.
pub fn yft_xml(d: &Drawable, textures: &[String]) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<RDR2Fragment version=\"1\">\n");
    text(&mut out, "Name", &d.name);
    out.push_str("<Drawable>\n");
    drawable(&mut out, d, textures);
    out.push_str("</Drawable>\n</RDR2Fragment>\n");
    out
}

/// The `RDR2DrawableDictionary` document of a dictionary; `textures` are those
/// each drawable carries, in the order of the entries.
pub fn ydd_xml(entries: &[Entry], textures: &[Vec<String>]) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<RDR2DrawableDictionary version=\"1\">\n<Drawables>\n",
    );
    for (i, e) in entries.iter().enumerate() {
        out.push_str("<Item>\n");
        // A drawable is found by the hash of its name; say the hash when the name does not give it.
        let name = e.drawable.name.split('.').next().unwrap_or_default();
        if super::build::name_hash(name) != e.hash {
            text(&mut out, "Hash", &format!("unk_0x{:08X}", e.hash));
        }
        drawable(&mut out, &e.drawable, textures.get(i).map_or(&[], Vec::as_slice));
        out.push_str("</Item>\n");
    }
    out.push_str("</Drawables>\n</RDR2DrawableDictionary>\n");
    out
}
