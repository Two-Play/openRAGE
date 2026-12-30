//! Reading the `RDR2Drawable` XML, see [`super`].

use roxmltree::{Document, Node};

use super::skeleton::parse_skeleton;
use super::{Drawable, Geometry, Model, Param, Shader, VertexElement};

type Result<T> = std::result::Result<T, String>;

/// The numbers one vertex has for an element of its layout: the digit of
/// the format says how many floats (1–4), 2 or 4 half floats (7 and 8), or
/// that four values are packed (5, 6 and 9).
pub fn vertex_layout_values(e: VertexElement) -> usize {
    match e.format {
        1 => 1,
        2 | 7 => 2,
        3 => 3,
        _ => 4,
    }
}

pub(super) fn child<'a, 'b>(node: Node<'a, 'b>, name: &str) -> Option<Node<'a, 'b>> {
    node.children().find(|c| c.is_element() && c.has_tag_name(name))
}

pub(super) fn children<'a, 'b>(node: Node<'a, 'b>, name: &'a str) -> impl Iterator<Item = Node<'a, 'b>> {
    node.children().filter(move |c| c.is_element() && c.has_tag_name(name))
}

fn number<T: std::str::FromStr>(text: &str, what: &str) -> Result<T> {
    text.trim().parse().map_err(|_| format!("{what}: {text:?} is not a number"))
}

fn attr<'a>(node: Node<'a, '_>, name: &str) -> Result<&'a str> {
    node.attribute(name).ok_or_else(|| format!("<{}> has no {name}", node.tag_name().name()))
}

pub(super) fn attr_number<T: std::str::FromStr>(node: Node, name: &str) -> Result<T> {
    number(attr(node, name)?, &format!("<{}> {name}", node.tag_name().name()))
}

pub(super) fn float_attr(node: Node, name: &str) -> f32 {
    node.attribute(name).and_then(|v| v.trim().parse().ok()).unwrap_or(0.0)
}

pub(super) fn vector(node: Option<Node>) -> [f32; 3] {
    node.map_or([0.0; 3], |n| [float_attr(n, "x"), float_attr(n, "y"), float_attr(n, "z")])
}

pub(super) fn value_of(node: Node, name: &str) -> Option<Result<f32>> {
    child(node, name).map(|n| attr_number(n, "value"))
}

fn parse_param(item: Node) -> Result<Param> {
    let name = attr(item, "name")?.to_string();
    match attr(item, "type")? {
        "Texture" => parse_texture(item, name),
        "Sampler" => {
            Ok(Param::Sampler { name, index: attr_number(item, "index")?, sampler: attr_number(item, "sampler")? })
        }
        "Unknown" => Ok(Param::Unknown { name, index: attr_number(item, "index")? }),
        "CBuffer" => parse_constant(item, name),
        other => Err(format!("shader parameter {name} has the unknown type {other}")),
    }
}

fn parse_texture(item: Node, name: String) -> Result<Param> {
    let texture = item.attribute("texture").filter(|t| !t.is_empty()).map(str::to_string);
    Ok(Param::Texture { name, index: attr_number(item, "index")?, texture })
}

fn parse_constant(item: Node, name: String) -> Result<Param> {
    Ok(Param::Constant {
        name,
        buffer: attr_number(item, "buffer")?,
        offset: attr_number(item, "offset")?,
        length: attr_number(item, "length")?,
        values: constant_values(item),
    })
}

/// The numbers of a constant: the attributes `x` to `w`, or the `Item`s of an
/// `Array` for one of more than 16 bytes.
fn constant_values(item: Node) -> Vec<f32> {
    let four = |node: Node| ["x", "y", "z", "w"].map(|a| float_attr(node, a));
    match child(item, "Array") {
        Some(array) => children(array, "Item").flat_map(four).collect(),
        None => four(item).to_vec(),
    }
}

fn parse_shader(item: Node) -> Result<Shader> {
    let name = child(item, "Name").and_then(|n| n.text()).ok_or("a shader has no name")?.trim().to_string();
    let draw_bucket = value_of(item, "DrawBucket").transpose()?.unwrap_or(0.0) as u32;
    let parameters = child(item, "Parameters").ok_or_else(|| format!("shader {name} has no parameters"))?;
    let sizes = child(parameters, "BufferSizes").and_then(|n| n.text()).unwrap_or("");
    let buffer_sizes = sizes.split_whitespace().map(|s| number(s, "BufferSizes")).collect::<Result<Vec<u32>>>()?;
    let items = child(parameters, "Items").map(|i| children(i, "Item").map(parse_param).collect());
    let flag = child(item, "DrawBucketFlag").and_then(|n| n.attribute("value"));
    Ok(Shader {
        name,
        draw_bucket,
        draw_bucket_flag: flag.is_some_and(|v| v.eq_ignore_ascii_case("true") || v == "1"),
        buffer_sizes,
        params: items.transpose()?.unwrap_or_default(),
    })
}

fn parse_layout(geometry: Node) -> Result<Vec<VertexElement>> {
    let layout = child(geometry, "VertexLayout").ok_or("a geometry has no VertexLayout")?;
    let semantics = child(layout, "Semantics").and_then(|n| n.text()).unwrap_or("").trim();
    let formats = child(layout, "Formats").and_then(|n| n.text()).unwrap_or("").trim();
    if semantics.chars().count() != formats.chars().count() || semantics.is_empty() {
        return Err(format!("the vertex layout {semantics:?} does not match its formats {formats:?}"));
    }
    semantics
        .chars()
        .zip(formats.chars())
        .map(|(letter, digit)| {
            let format = digit.to_digit(10).ok_or_else(|| format!("{digit:?} is not a vertex format"))? as u8;
            Ok(VertexElement { letter, format })
        })
        .collect()
}

fn parse_numbers<T: std::str::FromStr>(node: Option<Node>, what: &str) -> Result<Vec<T>> {
    node.and_then(|n| n.text()).unwrap_or("").split_whitespace().map(|v| number(v, what)).collect()
}

fn parse_bounds(node: Node) -> Option<([f32; 3], [f32; 3])> {
    Some((vector(Some(child(node, "BoundingBoxMin")?)), vector(Some(child(node, "BoundingBoxMax")?))))
}

fn parse_geometry(item: Node) -> Result<Geometry> {
    let layout = parse_layout(item)?;
    let shader = value_of(item, "ShaderID").transpose()?.unwrap_or(0.0) as u16;
    let values: Vec<f32> = parse_numbers(child(item, "Vertices"), "Vertices")?;
    let indices: Vec<u32> = parse_numbers(child(item, "Indices"), "Indices")?;
    let colour_semantic = value_of(item, "ColourSemantic").transpose()?.unwrap_or(0.0) as u8;
    let geometry = Geometry { shader, bounds: parse_bounds(item), colour_semantic, layout, values, indices };
    let stride = geometry.stride();
    if stride == 0 || !geometry.values.len().is_multiple_of(stride) {
        return Err(format!(
            "the vertices of a geometry are {} numbers, not a whole number of {stride}",
            geometry.values.len()
        ));
    }
    Ok(geometry)
}

/// The `BonesCount` of a skinned model that has no `BoneMapping`.
fn value_of_count(model: Node) -> Result<u8> {
    let count = child(model, "BonesCount").map(|n| attr_number(n, "value")).transpose()?.unwrap_or(0);
    if count == 0 { Err("a skinned model has neither a BoneMapping nor a BonesCount".into()) } else { Ok(count) }
}

fn parse_model(item: Node) -> Result<Model> {
    let geometries = child(item, "Geometries").map(|g| children(g, "Item").map(parse_geometry).collect());
    let skinned =
        child(item, "HasSkin").and_then(|n| n.attribute("value")).is_some_and(|v| v.eq_ignore_ascii_case("true"));
    let bones: Vec<u16> = if skinned { parse_numbers(child(item, "BoneMapping"), "BoneMapping")? } else { Vec::new() };
    let unlisted = if skinned && bones.is_empty() { value_of_count(item)? } else { 0 };
    let bone = child(item, "BoneIndex").map(|n| attr_number(n, "value")).transpose()?.unwrap_or(0);
    let geometries = geometries.transpose()?.unwrap_or_default();
    Ok(Model { bounds: parse_bounds(item), geometries, bones, unlisted_bones: unlisted, bone })
}

const LEVELS: [(&str, &str, &str); 4] = [
    ("LodHigh", "LodDistHigh", "FlagsHigh"),
    ("LodMed", "LodDistMed", "FlagsMed"),
    ("LodLow", "LodDistLow", "FlagsLow"),
    ("LodVeryLow", "LodDistVlow", "FlagsVlow"),
];

/// The drawable an `RDR2Drawable` document describes.
pub fn parse_ydr_xml(xml: &str) -> Result<Drawable> {
    let options = roxmltree::ParsingOptions { allow_dtd: false, ..Default::default() };
    let document = Document::parse_with_options(xml, options).map_err(|e| format!("not an XML document: {e}"))?;
    let root = document.root_element();
    if !root.has_tag_name("RDR2Drawable") {
        return Err(format!("the root element is <{}>, not <RDR2Drawable>", root.tag_name().name()));
    }
    parse_drawable(root)
}

/// The drawable an element describes: the root of an `RDR2Drawable` document,
/// or an `Item` of a dictionary.
pub(crate) fn parse_drawable(root: Node) -> Result<Drawable> {
    refuse_lights(root)?;
    let mut drawable = Drawable {
        name: child(root, "Name").and_then(|n| n.text()).unwrap_or("").trim().to_string(),
        sphere: (
            vector(child(root, "BoundingSphereCenter")),
            value_of(root, "BoundingSphereRadius").transpose()?.unwrap_or(0.0),
        ),
        bounds: (vector(child(root, "BoundingBoxMin")), vector(child(root, "BoundingBoxMax"))),
        ..Default::default()
    };
    let shaders = child(root, "ShaderGroup").and_then(|g| child(g, "Shaders"));
    drawable.shaders =
        shaders.map(|s| children(s, "Item").map(parse_shader).collect()).transpose()?.unwrap_or_default();
    drawable.embedded = embedded_names(root)?;
    drawable.collision = child(root, "Bounds").map(|b| b.document().input_text()[b.range()].to_string());
    drawable.ignored = ignored_elements(root);
    drawable.skeleton = child(root, "Skeleton").map(parse_skeleton).transpose()?.flatten();
    for (k, (lod, distance, flags)) in LEVELS.into_iter().enumerate() {
        drawable.distances[k] = value_of(root, distance).transpose()?;
        drawable.flags[k] = value_of(root, flags).transpose()?.map(|f| f as u32);
        // The lowest level is also written `LodVlow`, like its distance and flags, and `LodVeryLow` by Sollumz.
        let other = || child(root, "LodVlow").or_else(|| child(root, "LodVeryLow"));
        let level = child(root, lod).or_else(|| if k == 3 { other() } else { None });
        let models = level.and_then(|l| child(l, "Models"));
        drawable.lods[k] =
            models.map(|m| children(m, "Item").map(parse_model).collect()).transpose()?.unwrap_or_default();
    }
    Ok(drawable)
}

/// Lights are refused rather than left out: the model would be written and look
/// right, only dark. An empty `<Lights />` asks for nothing.
pub(crate) fn refuse_lights(element: Node) -> Result<()> {
    if child(element, "Lights").is_some_and(|l| l.children().any(|n| n.is_element())) {
        return Err("<Lights> cannot be written into a model. In the game a prop's lights are a \
                    CExtensionDefLightEffect extension of its archetype in a .ytyp, which `openrage xml-write` \
                    writes: move them there and remove the block"
            .into());
    }
    Ok(())
}

/// The names of the textures the drawable carries (`ShaderGroup/TextureDictionary`).
fn embedded_names(root: Node) -> Result<Vec<String>> {
    let textures =
        child(root, "ShaderGroup").and_then(|g| child(g, "TextureDictionary")).and_then(|d| child(d, "Textures"));
    let Some(textures) = textures else { return Ok(Vec::new()) };
    let name = |item: Node| {
        let name = child(item, "Name").and_then(|n| n.text()).unwrap_or("").trim();
        if name.is_empty() {
            return Err("a texture of the TextureDictionary has no Name".to_string());
        }
        Ok(name.to_string())
    };
    children(textures, "Item").map(name).collect()
}

const KNOWN: [&str; 23] = [
    "Name",
    "Hash",
    "BoundingSphereCenter",
    "BoundingSphereRadius",
    "BoundingBoxMin",
    "BoundingBoxMax",
    "LodDistHigh",
    "LodDistMed",
    "LodDistLow",
    "LodDistVlow",
    "FlagsHigh",
    "FlagsMed",
    "FlagsLow",
    "FlagsVlow",
    "ShaderGroup",
    "Skeleton",
    "Bounds",
    "Lights",
    "LodHigh",
    "LodMed",
    "LodLow",
    "LodVlow",
    "LodVeryLow",
];

/// The elements the writer has no use for yet by their path.
fn ignored_elements(root: Node) -> Vec<String> {
    let mut ignored = Vec::new();
    for e in root.children().filter(Node::is_element) {
        let name = e.tag_name().name();
        if name == "ShaderGroup" {
            ignored.extend(
                e.children()
                    .filter(|c| c.is_element() && !c.has_tag_name("Shaders") && !c.has_tag_name("TextureDictionary"))
                    .map(|c| format!("ShaderGroup/{}", c.tag_name().name())),
            );
        } else if !KNOWN.contains(&name) {
            ignored.push(name.to_string());
        }
    }
    ignored
}
