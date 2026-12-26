//! Reading a binary Red Dead Redemption 2 drawable back into the
//! [`Drawable`] the XML describes: the inverse of [`super::build`].

use rage_resource::{Resource, ResourceError};

use super::build::bad;
use super::names::name_of;
use super::vertex::half_value;
use super::{Drawable, Geometry, Model, Param, Shader, VertexElement};
use crate::collision::ybn_write::bounds_xml_rdr2;
use crate::drawable::{fragment_drawable_rdr2, parse_fragment_rdr2};
use crate::ytd::{self, TextureDictionary};

type Result<T> = std::result::Result<T, ResourceError>;

const SLOTS: usize = 52;
const MAX_LIST: usize = 4096;
/// Bytes of the longest constant: 4095 is what the parameter table holds.
const MAX_CONSTANT: u32 = 0xFFF;

fn f32_at(res: &Resource, at: u64) -> Result<f32> {
    Ok(f32::from_bits(res.u32(at)?))
}

fn vector(res: &Resource, at: u64) -> Result<[f32; 3]> {
    Ok([f32_at(res, at)?, f32_at(res, at + 4)?, f32_at(res, at + 8)?])
}

/// A count read from the file, refused when no drawable can have it.
fn count(res: &Resource, at: u64) -> Result<u64> {
    let n = usize::from(res.u16(at)?);
    if n > MAX_LIST {
        return Err(bad(format!("a list of {n} entries")));
    }
    Ok(n as u64)
}

fn name_at(res: &Resource, at: u64) -> Result<String> {
    let pointer = res.u64(at)?;
    if pointer == 0 { Ok(String::new()) } else { res.string(pointer) }
}

/// The slots of a vertex declaration and the letter of each.
fn letter_of(slot: usize) -> Option<char> {
    Some(match slot {
        0 => 'P',
        4 => 'N',
        8 | 9 => 'X',
        12 | 13 => 'B',
        16 | 17 => 'W',
        20 | 21 => 'I',
        24..=26 => 'C',
        28..=35 => 'T',
        _ => return None,
    })
}

/// Where the colour streams start: at slot 24, or one further for the shaders
/// with `ColourSemantic` 1. Any other use of slots 24 to 26 has no XML form.
fn colour_semantic_of(formats: &[u8]) -> Result<u8> {
    let used: Vec<usize> = (24..27).filter(|&s| formats[s] != 0).collect();
    match used[..] {
        [] | [24] | [24, 25] | [24, 25, 26] => Ok(0),
        [25] | [25, 26] => Ok(1),
        _ => Err(bad(format!("colour streams in the slots {used:?}"))),
    }
}

/// The digit of `Formats` for a DXGI format of `size` bytes.
fn format_of(dxgi: u8, size: u8) -> Option<u8> {
    Some(match (dxgi, size) {
        (16, 8) => 2,
        (6, 12) => 3,
        (2, 16) => 4,
        (28, 4) => 5,
        (30, 4) => 6,
        (24, 4) => 9,
        (34, 4) => 7,
        (10, 8) => 8,
        _ => return None,
    })
}

/// The numbers of one vertex value of format `format`.
fn unpack(format: u8, data: &[u8], out: &mut Vec<f32>) {
    match format {
        5 | 6 => out.extend(data.iter().map(|&b| f32::from(b))),
        9 => {
            let v = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
            let part = |shift: u32| ((v >> shift) & 1023) as f32 / 1023.0 * 2.0 - 1.0;
            out.extend([part(0), part(10), part(20), (v >> 30) as f32]);
        }
        7 | 8 => out.extend(data.as_chunks::<2>().0.iter().map(|&c| half_value(u16::from_le_bytes(c)))),
        _ => out.extend(data.as_chunks::<4>().0.iter().map(|&c| f32::from_le_bytes(c))),
    }
}

/// One stream of a vertex buffer.
struct Stream<'a> {
    element: VertexElement,
    size: usize,
    data: &'a [u8],
}

struct Vertices {
    layout: Vec<VertexElement>,
    values: Vec<f32>,
    colour_semantic: u8,
}

/// The stream the declaration has in `slot`.
fn stream(res: &Resource, vb: u64, slot: usize, vertices: usize) -> Result<Stream<'_>> {
    let (data, declaration) = (res.u64(vb + 0x18)?, res.u64(vb + 0x38)?);
    let size = res.bytes(declaration + 208, SLOTS)?[slot];
    let dxgi = res.bytes(declaration + 260, SLOTS)?[slot];
    let letter = letter_of(slot).ok_or_else(|| bad(format!("a vertex stream in the unknown slot {slot}")))?;
    let format = format_of(dxgi, size)
        .ok_or_else(|| bad(format!("a vertex stream of format {dxgi} with {size} bytes in slot {slot}")))?;
    let offset = u64::from(res.u32(declaration + slot as u64 * 4)?);
    let bytes = res.bytes(data + offset, usize::from(size) * vertices)?;
    Ok(Stream { element: VertexElement { letter, format }, size: usize::from(size), data: bytes })
}

fn streams(res: &Resource, vb: u64, vertices: usize) -> Result<(Vec<Stream<'_>>, u8)> {
    let formats = res.bytes(res.u64(vb + 0x38)? + 260, SLOTS)?;
    let colour_semantic = colour_semantic_of(formats)?;
    let used = (0..SLOTS).filter(|&s| formats[s] != 0);
    let streams = used.map(|slot| stream(res, vb, slot, vertices)).collect::<Result<_>>()?;
    Ok((streams, colour_semantic))
}

fn read_vertices(res: &Resource, vb: u64) -> Result<Vertices> {
    let n = res.u32(vb + 0x08)? as usize;
    if n == 0 || n > 0xFFFF {
        return Err(bad(format!("a geometry of {n} vertices")));
    }
    let (streams, colour_semantic) = streams(res, vb, n)?;
    let mut values = Vec::new();
    for i in 0..n {
        for s in &streams {
            unpack(s.element.format, &s.data[i * s.size..(i + 1) * s.size], &mut values);
        }
    }
    Ok(Vertices { layout: streams.iter().map(|s| s.element).collect(), values, colour_semantic })
}

fn read_indices(res: &Resource, ib: u64) -> Result<Vec<u32>> {
    let (n, width) = (res.u32(ib + 0x08)? as usize, res.u32(ib + 0x0C)?);
    if width != 2 || n > 3 << 20 {
        return Err(bad(format!("{n} indices of {width} bytes")));
    }
    let data = res.bytes(res.u64(ib + 0x18)?, n * 2)?;
    Ok(data.as_chunks::<2>().0.iter().map(|&c| u32::from(u16::from_le_bytes(c))).collect())
}

/// The box of a list: min and max, each four floats.
fn read_box(res: &Resource, at: u64) -> Result<([f32; 3], [f32; 3])> {
    Ok((vector(res, at)?, vector(res, at + 16)?))
}

fn read_geometry(res: &Resource, g: u64, shader: u16, bounds: ([f32; 3], [f32; 3])) -> Result<Geometry> {
    let v = read_vertices(res, res.u64(g + 0x08)?)?;
    Ok(Geometry {
        shader,
        bounds: Some(bounds),
        colour_semantic: v.colour_semantic,
        layout: v.layout,
        values: v.values,
        indices: read_indices(res, res.u64(g + 0x10)?)?,
    })
}

/// The bone tags of a skinned model, and for one without a list the number of
/// its bones.
fn read_bones(res: &Resource, model: u64) -> Result<(Vec<u16>, u8)> {
    if res.bytes(model + 0x35, 1)?[0] == 0 {
        return Ok((Vec::new(), 0));
    }
    let (list, count) = (res.u64(model + 0x28)?, res.bytes(model + 0x30, 1)?[0]);
    if list == 0 {
        return Ok((Vec::new(), count));
    }
    Ok(((0..u64::from(count)).map(|i| res.u16(list + i * 2)).collect::<Result<_>>()?, 0))
}

/// The geometries of a model, each with its shader and box.
fn read_geometries(res: &Resource, at: u64, n: u64) -> Result<Vec<Geometry>> {
    let (pointers, boxes, mapping) = (res.u64(at + 0x08)?, res.u64(at + 0x18)?, res.u64(at + 0x20)?);
    // With several geometries the box of the whole model comes first.
    let skip = u64::from(n > 1);
    let geometry = |i: u64| {
        let shader = if mapping == 0 { 0 } else { res.u16(mapping + i * 2)? };
        let bounds = read_box(res, boxes + 32 * (i + skip))?;
        read_geometry(res, res.u64(pointers + i * 8)?, shader, bounds)
    };
    (0..n).map(geometry).collect()
}

fn read_model(res: &Resource, at: u64) -> Result<Model> {
    let n = count(res, at + 0x10)?;
    let geometries = read_geometries(res, at, n)?;
    let bounds = if n > 1 { Some(read_box(res, res.u64(at + 0x18)?)?) } else { None };
    let (bones, unlisted_bones) = read_bones(res, at)?;
    let skinned = !bones.is_empty() || unlisted_bones != 0;
    let bone = if skinned { 0 } else { res.bytes(at + 0x33, 1)?[0] };
    Ok(Model { bounds, geometries, bones, unlisted_bones, bone })
}

fn read_level(res: &Resource, list: u64) -> Result<Vec<Model>> {
    if list == 0 {
        return Ok(Vec::new());
    }
    let pointers = res.u64(list)?;
    (0..count(res, list + 8)?).map(|i| read_model(res, res.u64(pointers + i * 8)?)).collect()
}

/// The sizes of a shader's constant buffers: the copies of one buffer follow
/// those of the buffer before it, and the pointer table lists them in order.
fn buffer_sizes(res: &Resource, buffers: u64, n: u64) -> Result<Vec<u32>> {
    let mut sizes = Vec::new();
    for b in 0..n {
        let size = res.u64(buffers + (b + 1) * 8)?.checked_sub(res.u64(buffers + b * 8)?);
        let size = size.filter(|&s| s <= u64::from(u16::MAX)).ok_or_else(|| bad("constant buffers out of order"))?;
        sizes.push(size as u32);
    }
    Ok(sizes)
}

/// Where the parts of a shader's parameters are.
struct Memory {
    buffers: u64,
    textures: u64,
    /// The slots of the second kind, if the shader has any.
    unknowns: u64,
    /// The sampler numbers.
    samplers: u64,
    sizes: Vec<u32>,
}

fn read_texture(res: &Resource, m: &Memory, index: u32) -> Result<Option<String>> {
    let reference = res.u64(m.textures + u64::from(index) * 8)?;
    if reference == 0 {
        return Ok(None);
    }
    Ok(Some(name_at(res, reference + 0x28)?).filter(|n| !n.is_empty()))
}

fn read_constant(res: &Resource, m: &Memory, name: String, word: u32) -> Result<Param> {
    let (buffer, offset, length) = (word >> 2 & 0x3F, word >> 8 & MAX_CONSTANT, word >> 20);
    if buffer as usize >= m.sizes.len() {
        return Err(bad(format!("a constant in the missing buffer {buffer}")));
    }
    let start = res.u64(m.buffers + u64::from(buffer) * 8)? + u64::from(offset);
    let bytes = res.bytes(start, length as usize)?;
    let values = bytes.as_chunks::<4>().0.iter().map(|&c| f32::from_le_bytes(c)).collect();
    Ok(Param::Constant { name, buffer, offset, length, values })
}

/// A parameter of the unknown kind, whose slot holds nothing.
fn read_unknown(res: &Resource, m: &Memory, name: String, index: u32) -> Result<Param> {
    if res.u64(m.unknowns + u64::from(index) * 8)? != 0 {
        return Err(bad(format!("the parameter {name} of the unknown kind holds something")));
    }
    Ok(Param::Unknown { name, index })
}

fn read_sampler(res: &Resource, m: &Memory, name: String, index: u32) -> Result<Param> {
    let sampler = u32::from(res.bytes(m.samplers + u64::from(index), 1)?[0]);
    Ok(Param::Sampler { name, index, sampler })
}

fn read_param(res: &Resource, m: &Memory, entry: u64) -> Result<Param> {
    let name = name_of(res.u32(entry)?);
    let word = res.u32(entry + 4)?;
    let index = word >> 2;
    match word & 3 {
        0 => Ok(Param::Texture { name, index, texture: read_texture(res, m, index)? }),
        1 => read_unknown(res, m, name, index),
        2 => read_sampler(res, m, name, index),
        _ => read_constant(res, m, name, word),
    }
}

/// Where the sampler numbers are: behind the slots of both kinds. A shader
/// without any slot names no place for them and has them behind the four
/// copies of its buffers.
fn sampler_numbers(res: &Resource, m: &Memory, unknowns: u64, without_slots: bool) -> Result<u64> {
    match m.sizes.last() {
        Some(&last) if without_slots => {
            let copies = 4 * m.sizes.len() as u64;
            Ok(res.u64(m.buffers + (copies - 1) * 8)? + u64::from(last))
        }
        _ => Ok(m.unknowns + unknowns * 32),
    }
}

/// Where the parts of a shader's parameters are; it points at the slots of the
/// second kind, or nowhere.
fn memory(res: &Resource, s: u64, table: u64) -> Result<Memory> {
    let counts = res.bytes(table, 4)?;
    let (textures, pointed) = (res.u64(s + 0x10)?, res.u64(s + 0x18)?);
    let unknowns = if pointed != 0 { pointed } else { textures + u64::from(counts[1]) * 32 };
    let buffers = res.u64(s + 0x08)?;
    let sizes = buffer_sizes(res, buffers, u64::from(counts[0]))?;
    let mut memory = Memory { buffers, textures, unknowns, samplers: 0, sizes };
    memory.samplers = sampler_numbers(res, &memory, u64::from(counts[2]), textures == 0 && pointed == 0)?;
    Ok(memory)
}

fn read_shader(res: &Resource, s: u64) -> Result<Shader> {
    let table = res.u64(s + 0x20)?;
    let n = u64::from(res.u32(table + 4)?);
    if n > MAX_LIST as u64 {
        return Err(bad(format!("a shader with {n} parameters")));
    }
    let memory = memory(res, s, table)?;
    let params = (0..n).map(|i| read_param(res, &memory, table + 8 + i * 8)).collect::<Result<_>>()?;
    let bucket = res.bytes(s + 0x39, 1)?[0];
    Ok(Shader {
        name: name_of(res.u32(s)?),
        draw_bucket: u32::from(bucket & 0x7F),
        draw_bucket_flag: bucket & 0x80 != 0,
        buffer_sizes: memory.sizes,
        params,
    })
}

fn read_shaders(res: &Resource, group: u64) -> Result<Vec<Shader>> {
    if group == 0 {
        return Ok(Vec::new());
    }
    let list = res.u64(group + 0x10)?;
    (0..count(res, group + 0x18)?).map(|i| read_shader(res, res.u64(list + i * 8)?)).collect()
}

/// The detail levels with their distances and flags.
fn read_levels(res: &Resource, at: u64, d: &mut Drawable) -> Result<()> {
    for k in 0..4u64 {
        let i = k as usize;
        let list = res.u64(at + 0x50 + k * 8)?;
        d.distances[i] = Some(f32_at(res, at + 0x70 + k * 4)?);
        d.flags[i] = (list != 0).then(|| res.u32(at + 0x80 + k * 4).map(|f| f & 0xFF)).transpose()?;
        d.lods[i] = read_level(res, list)?;
    }
    Ok(())
}

/// What a drawable says of itself: its name, sphere and box.
fn read_header(res: &Resource, at: u64) -> Result<Drawable> {
    Ok(Drawable {
        name: name_at(res, at + 0xA8)?,
        sphere: (vector(res, at + 0x20)?, f32_at(res, at + 0x2C)?),
        bounds: (vector(res, at + 0x30)?, vector(res, at + 0x40)?),
        ..Default::default()
    })
}

/// The embedded collision at `bound`; one with no XML form is left out.
fn read_collision(res: &Resource, bound: u64, d: &mut Drawable) {
    if bound == 0 {
        return;
    }
    match bounds_xml_rdr2(res, bound, "Bounds") {
        Ok(xml) => d.collision = Some(xml),
        Err(_) => d.ignored.push("Bounds".into()),
    }
}

/// The drawable at `at` of a resource, as the XML describes it.
pub fn read_drawable(res: &Resource, at: u64) -> Result<Drawable> {
    let mut d = read_header(res, at)?;
    d.shaders = read_shaders(res, res.u64(at + 0x10)?)?;
    d.skeleton = super::skeleton::read_skeleton(res, res.u64(at + 0x18)?)?;
    read_levels(res, at, &mut d)?;
    read_collision(res, res.u64(at + 0xB8)?, &mut d);
    Ok(d)
}

/// The main drawable of a `.yft` and where it is. What else a fragment has is
/// listed in [`Drawable::ignored`].
pub fn read_fragment(res: &Resource) -> Result<(Drawable, u64)> {
    let at = fragment_drawable_rdr2(res)?;
    let mut drawable = read_drawable(res, at)?;
    let fragment = parse_fragment_rdr2(res)?;
    if !fragment.children.is_empty() {
        drawable.ignored.push("Children".into());
    }
    if !fragment.cloths.is_empty() {
        drawable.ignored.push("Cloths".into());
    }
    drawable.ignored.push("Physics".into());
    Ok((drawable, at))
}

/// The textures the drawable at `at` carries, `None` for one without any.
pub fn read_textures(res: &Resource, at: u64) -> Result<Option<TextureDictionary>> {
    let group = res.u64(at + 0x10)?;
    if group == 0 || res.u64(group + 0x08)? == 0 {
        return Ok(None);
    }
    ytd::parse_rdr2_at(res, res.u64(group + 0x08)?).map(Some)
}
