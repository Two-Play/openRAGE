//! Building the system segment of a drawable from [`super::Drawable`].
//!
//! Layout (measured on drawables that the game loads, see the module
//! documentation of `ydr_write::rdr2` for the geometry): the root first, then
//! every structure behind it, each 16-byte aligned. Shaders:
//! * shader group (0x40): `0x08` the embedded texture dictionary (laid out as
//!   a `.ytd`, its pixels in the graphics segment), `0x10` shader pointers,
//!   `0x18` count and capacity; a texture slot of a shader points straight at
//!   the dictionary's structure of a texture it holds;
//! * shader (0x40): `0x00` name hash, `0x04` the tag `meta`, `0x08` the
//!   constant buffers, `0x10` the texture slots, `0x18` the samplers, `0x20`
//!   the parameter table, `0x39` the draw bucket, `0x3A` (u16) the bytes the
//!   parameters take, `0x3C` the bucket as a bit, `0x3D` 0xFF;
//! * the memory of a shader's parameters is one block (its size is the u16
//!   at `0x3A`): a table of pointers to the constant buffers, one per buffer
//!   and each of four copies (the copies of a buffer one after the other), the
//!   copies themselves in the same order, four copies of the texture slots
//!   (a pointer per slot, the first copy is the one that is filled in, each a
//!   texture reference of 0x50 bytes with the name of the texture at `0x28`),
//!   the number of each sampler, one byte, and behind them (16-byte aligned) a
//!   second table of pointers and second copies of the buffers, which the size
//!   at `0x3A` does not count;
//! * parameter table: `0x00` number of buffers, `0x01` of textures, `0x03` of
//!   samplers, `0x04` number of parameters (u32), then a hash and a value for
//!   each: textures `4 × slot`, samplers `2 + 4 × slot`, constants
//!   `3 | buffer << 2 | offset << 8 | length × 16 << 16`;
//! * the drawable's name is a string at `0xA8` of the root.

use crate::collision::ybn_write::{Appender, append_bounds_xml_rdr2};
use roxmltree::Document;
use std::collections::{HashMap, HashSet};

use rage_core::hash::joaat;
use rage_resource::{Resource, ResourceError};

use super::skeleton::write_skeleton;
use super::vertex::{Stream, declaration_fields, streams};
use super::{Drawable, Geometry, Model, Param, Shader};
use crate::texture::ytd_rdr2::{embed, pad_to_page};
use crate::ydr_write::VERSION_YDR_RDR2;

const SYS: u64 = Resource::ROOT;
/// The drawable itself: 0xB0 bytes of the common part and the bounds and sampler dictionary after it.
const ROOT_SIZE: usize = 0xD0;
const PAGE: usize = 0x1_0000;
const NO_LOD_DISTANCE: f32 = 10000.0;
/// How often the game keeps the constants and texture slots of a shader.
const COPIES: usize = 4;
const MAX_VERTICES: usize = 0xFFFF;
/// The buffer of a constant has 6 bits in the parameter table.
const MAX_BUFFERS: usize = 64;
/// Offset and length of a constant have 12 bits each.
const MAX_CONSTANT: u32 = 0xFFF;

pub(super) fn bad(msg: impl Into<String>) -> ResourceError {
    ResourceError::Format(msg.into())
}

pub(super) fn put_u16(d: &mut [u8], at: usize, v: u16) {
    d[at..at + 2].copy_from_slice(&v.to_le_bytes());
}

pub(super) fn put_u32(d: &mut [u8], at: usize, v: u32) {
    d[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

pub(super) fn put_u64(d: &mut [u8], at: usize, v: u64) {
    d[at..at + 8].copy_from_slice(&v.to_le_bytes());
}

pub(super) fn put_f32(d: &mut [u8], at: usize, v: f32) {
    d[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

/// Appends blocks to the system segment.
pub(super) struct Out {
    system: Vec<u8>,
    graphics: Vec<u8>,
    strings: HashMap<String, u64>,
}

impl Out {
    pub(super) fn new() -> Self {
        Out { system: Vec::new(), graphics: Vec::new(), strings: HashMap::new() }
    }

    /// Writes on after the system segment of a resource that exists.
    pub(super) fn after(system: Vec<u8>) -> Self {
        Out { system, graphics: Vec::new(), strings: HashMap::new() }
    }

    /// The system segment, filled up to one page.
    pub(super) fn into_system(mut self) -> Vec<u8> {
        let len = one_page(self.system.len());
        self.system.resize(len, 0);
        self.system
    }

    /// The 16 bytes and more from address `at` on, which [`Out::add`] gave.
    pub(super) fn from(&self, at: u64) -> &[u8] {
        &self.system[(at - SYS) as usize..]
    }

    /// The finished resource: each segment filled up to one page.
    pub(super) fn finish(mut self) -> Resource {
        let mut graphics = std::mem::take(&mut self.graphics);
        pad_to_page(&mut graphics);
        Resource { version: VERSION_YDR_RDR2, system: self.into_system(), graphics }
    }

    /// Overwrites the bytes at address `at`, which [`Out::add`] gave.
    pub(super) fn patch(&mut self, at: u64, data: &[u8]) {
        let start = (at - SYS) as usize;
        self.system[start..start + data.len()].copy_from_slice(data);
    }

    /// The number of graphics pages, for the pages info.
    pub(super) fn graphics_pages(&self) -> u8 {
        u8::from(!self.graphics.is_empty())
    }

    pub(super) fn add(&mut self, data: &[u8]) -> u64 {
        while !self.system.len().is_multiple_of(16) {
            self.system.push(0);
        }
        let at = SYS + self.system.len() as u64;
        self.system.extend_from_slice(data);
        at
    }

    /// The address the next block gets.
    fn next(&self) -> u64 {
        SYS + self.system.len().next_multiple_of(16) as u64
    }

    pub(super) fn string(&mut self, s: &str) -> u64 {
        if let Some(at) = self.strings.get(s) {
            return *at;
        }
        let mut bytes = s.as_bytes().to_vec();
        bytes.push(0);
        let at = self.add(&bytes);
        self.strings.insert(s.to_string(), at);
        at
    }
}

/// Appends the embedded collision, from its `<Bounds>` element.
fn write_collision(out: &mut Out, xml: &str) -> Result<u64, ResourceError> {
    let document = Document::parse(xml).map_err(|e| bad(format!("Bounds: {e}")))?;
    let mut appender = Appender { system: std::mem::take(&mut out.system) };
    let at = append_bounds_xml_rdr2(document.root_element(), &mut appender);
    out.system = appender.system;
    at
}

/// The hash of a parameter's name: names the game's tools have no word for are
/// written `<text>_0x<hash>`.
pub(super) fn name_hash(name: &str) -> u32 {
    name.rsplit_once("_0x")
        .filter(|(_, hex)| hex.len() == 8)
        .and_then(|(_, hex)| u32::from_str_radix(hex, 16).ok())
        .unwrap_or_else(|| joaat(name))
}

/// A texture reference: a texture without data, found by its name.
fn texture_reference(out: &mut Out, name: &str) -> u64 {
    let name = out.string(name);
    let mut data = vec![0u8; 0x50];
    put_u32(&mut data, 0x00, 0x4091_00B0);
    put_u32(&mut data, 0x04, 1);
    put_u32(&mut data, 0x10, 0x1000_0000);
    put_u16(&mut data, 0x1C, 1);
    put_u16(&mut data, 0x1E, 1);
    data[0x20] = 0xFF;
    put_u16(&mut data, 0x26, 1);
    put_u64(&mut data, 0x28, name);
    out.add(&data)
}

/// Where each kind of parameter of `shader` goes.
struct Counts {
    textures: usize,
    unknowns: usize,
    samplers: usize,
}

fn counts(shader: &Shader) -> Result<Counts, ResourceError> {
    if shader.buffer_sizes.len() > MAX_BUFFERS {
        return Err(bad(format!("{}: more than {MAX_BUFFERS} constant buffers", shader.name)));
    }
    let mut taken = Taken::default();
    for p in &shader.params {
        check_param(shader, p, &mut taken)?;
    }
    let slots = |taken: &HashSet<u32>| taken.iter().max().map_or(0, |&i| i as usize + 1);
    let c =
        Counts { textures: slots(&taken.textures), unknowns: slots(&taken.unknowns), samplers: slots(&taken.samplers) };
    check_parameter_size(shader, &c)?;
    Ok(c)
}

/// The slots that parameters use, by kind.
#[derive(Default)]
struct Taken {
    textures: HashSet<u32>,
    unknowns: HashSet<u32>,
    samplers: HashSet<u32>,
}

fn check_param(shader: &Shader, param: &Param, taken: &mut Taken) -> Result<(), ResourceError> {
    match param {
        Param::Texture { index, .. } => take_slot(&mut taken.textures, shader, *index, "textures"),
        Param::Unknown { index, .. } => take_slot(&mut taken.unknowns, shader, *index, "unknown parameters"),
        Param::Sampler { index, sampler, .. } => {
            if *sampler > u32::from(u8::MAX) {
                return Err(bad(format!("{}: sampler number {sampler} is above 255", shader.name)));
            }
            take_slot(&mut taken.samplers, shader, *index, "samplers")
        }
        Param::Constant { buffer, offset, length, .. } => check_constant(shader, *buffer, *offset, *length),
    }
}

/// Marks a texture or sampler slot as used; their number is kept in one byte.
fn take_slot(taken: &mut HashSet<u32>, shader: &Shader, index: u32, kind: &str) -> Result<(), ResourceError> {
    if index >= u32::from(u8::MAX) {
        return Err(bad(format!("{}: slot {index} of the {kind} is above 254", shader.name)));
    }
    if !taken.insert(index) {
        return Err(bad(format!("{}: two {kind} share slot {index}", shader.name)));
    }
    Ok(())
}

/// A constant has to lie inside its buffer, with an offset and a length that
/// fit the 12 bits each has in the parameter table.
fn check_constant(shader: &Shader, buffer: u32, offset: u32, length: u32) -> Result<(), ResourceError> {
    let Some(&size) = shader.buffer_sizes.get(buffer as usize) else {
        return Err(bad(format!("{}: there is no constant buffer {buffer}", shader.name)));
    };
    if offset > MAX_CONSTANT || length > MAX_CONSTANT {
        return Err(bad(format!(
            "{}: offset {offset} and length {length} of a constant are at most {MAX_CONSTANT}",
            shader.name
        )));
    }
    if offset + length > size {
        return Err(bad(format!(
            "{}: constant of {length} bytes at {offset} is outside buffer {buffer} ({size} bytes)",
            shader.name
        )));
    }
    Ok(())
}

/// The size of the parameters is kept in 16 bits.
fn check_parameter_size(shader: &Shader, c: &Counts) -> Result<(), ResourceError> {
    let sum: u64 = shader.buffer_sizes.iter().map(|&s| u64::from(s)).sum();
    let slots = shader.buffer_sizes.len() + c.textures + c.unknowns;
    let size = (COPIES * 8 * slots + c.samplers) as u64 + COPIES as u64 * sum;
    if size > u64::from(u16::MAX) {
        return Err(bad(format!("{}: the parameters take {size} bytes, at most 65535 fit", shader.name)));
    }
    Ok(())
}

/// The bytes of each constant buffer, with the values the parameters give.
fn buffer_contents(shader: &Shader) -> Vec<Vec<u8>> {
    let mut buffers: Vec<Vec<u8>> = shader.buffer_sizes.iter().map(|&s| vec![0; s as usize]).collect();
    for p in &shader.params {
        if let Param::Constant { buffer, offset, length, values, .. } = p {
            let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
            let n = (*length as usize).min(bytes.len());
            let at = *offset as usize;
            buffers[*buffer as usize][at..at + n].copy_from_slice(&bytes[..n]);
        }
    }
    buffers
}

/// The memory a shader's parameters take, in one block: the constant buffers
/// (a table of pointers, then the copies), four copies of the texture slots
/// and the sampler numbers.
fn parameter_memory(out: &mut Out, shader: &Shader, c: &Counts, references: &[u64]) -> ([u64; 3], u64) {
    let contents = buffer_contents(shader);
    let (buffers, sum) = (contents.len(), contents.iter().map(Vec::len).sum::<usize>());
    let base = out.next();
    let textures_at = buffers * COPIES * 8 + COPIES * sum;
    let unknowns_at = textures_at + COPIES * c.textures * 8;
    let samplers_at = unknowns_at + COPIES * c.unknowns * 8;
    // The game keeps a second set of the buffers behind the sampler numbers.
    let second_at = (samplers_at + c.samplers).next_multiple_of(16);
    // The second set takes as much room as the first block.
    let mut memory = vec![0u8; 2 * second_at];
    for set in [0, second_at] {
        let mut at = buffers * COPIES * 8;
        for frame in 0..COPIES {
            for (b, data) in contents.iter().enumerate() {
                put_u64(&mut memory, set + (frame * buffers + b) * 8, base + (set + at) as u64);
                memory[set + at..set + at + data.len()].copy_from_slice(data);
                at += data.len();
            }
        }
    }
    for (i, r) in references.iter().enumerate() {
        put_u64(&mut memory, textures_at + i * 8, *r);
    }
    for p in &shader.params {
        if let Param::Sampler { index, sampler, .. } = p {
            memory[samplers_at + *index as usize] = *sampler as u8;
        }
    }
    let placed = out.add(&memory);
    debug_assert_eq!(placed, base);
    // The shader points at the slots after the textures; the sampler numbers follow them.
    ([base, base + textures_at as u64, base + unknowns_at as u64], base + (samplers_at + c.samplers) as u64)
}

/// A texture dictionary the shaders can use: its address and where each of its
/// textures is, by their name in lower case.
#[derive(Default)]
pub(super) struct Dictionary {
    pub(super) at: u64,
    pub(super) textures: HashMap<String, u64>,
}

/// Writes the drawable's own textures.
fn write_textures(out: &mut Out, drawable: &Drawable) -> Result<Dictionary, ResourceError> {
    let loaded = |name: &String| drawable.textures.iter().any(|t| t.name.eq_ignore_ascii_case(name));
    if let Some(name) = drawable.embedded.iter().find(|n| !loaded(n)) {
        return Err(bad(format!("{name} is in the drawable's TextureDictionary but has no pixels")));
    }
    if drawable.textures.is_empty() {
        return Ok(Dictionary::default());
    }
    let written = embed(&drawable.textures, &mut out.system, &mut out.graphics)?;
    let names = drawable.textures.iter().map(|t| t.name.to_lowercase());
    Ok(Dictionary { at: written.root, textures: names.zip(written.textures).collect() })
}

/// What the shader's slots point at, 0 for a slot without texture: a texture of
/// the dictionary, else a reference by name.
fn texture_references(out: &mut Out, shader: &Shader, slots: usize, dictionary: &Dictionary) -> Vec<u64> {
    let mut references = vec![0u64; slots];
    for p in &shader.params {
        if let Param::Texture { index, texture: Some(texture), .. } = p {
            let own = dictionary.textures.get(&texture.to_lowercase()).copied();
            references[*index as usize] = own.unwrap_or_else(|| texture_reference(out, texture));
        }
    }
    references
}

fn parameter_table(out: &mut Out, shader: &Shader, c: &Counts) -> u64 {
    let mut table = vec![0u8; 8 + shader.params.len() * 8];
    table[0] = shader.buffer_sizes.len() as u8;
    table[1] = c.textures as u8;
    table[2] = c.unknowns as u8;
    table[3] = c.samplers as u8;
    put_u32(&mut table, 4, shader.params.len() as u32);
    let mut ordered: Vec<&Param> = shader.params.iter().collect();
    ordered.sort_by_key(|p| match p {
        Param::Texture { .. } => 0,
        Param::Unknown { .. } => 1,
        Param::Sampler { .. } => 2,
        Param::Constant { .. } => 3,
    });
    for (i, p) in ordered.into_iter().enumerate() {
        let at = 8 + i * 8;
        put_u32(&mut table, at, name_hash(p.name()));
        match p {
            Param::Texture { index, .. } => put_u32(&mut table, at + 4, index * 4),
            Param::Unknown { index, .. } => put_u32(&mut table, at + 4, 1 + index * 4),
            Param::Sampler { index, .. } => put_u32(&mut table, at + 4, 2 + index * 4),
            Param::Constant { buffer, offset, length, .. } => {
                // The buffer in bits 2 and up, the offset from bit 8, the length (in 16ths) from bit 16.
                put_u32(&mut table, at + 4, 3 | buffer << 2 | offset << 8 | (length * 16) << 16);
            }
        }
    }
    out.add(&table)
}

fn write_shader(out: &mut Out, shader: &Shader, dictionary: &Dictionary) -> Result<u64, ResourceError> {
    let c = counts(shader)?;
    let references = texture_references(out, shader, c.textures, dictionary);
    let ([buffers, textures, samplers], end) = parameter_memory(out, shader, &c, &references);
    let table = parameter_table(out, shader, &c);
    let mut data = vec![0u8; 0x40];
    put_u32(&mut data, 0x00, name_hash(&shader.name));
    put_u32(&mut data, 0x04, 0x6D65_7461);
    put_u64(&mut data, 0x08, buffers);
    put_u64(&mut data, 0x10, textures);
    put_u64(&mut data, 0x18, samplers);
    put_u64(&mut data, 0x20, table);
    let bucket = shader.draw_bucket.min(7);
    data[0x39] = bucket as u8 | u8::from(shader.draw_bucket_flag) << 7;
    let size = (end - buffers) as usize;
    put_u16(&mut data, 0x3A, size.min(0xFFFF) as u16);
    data[0x3C] = 1 << bucket;
    data[0x3D] = 0xFF;
    Ok(out.add(&data))
}

fn write_shader_group(out: &mut Out, shaders: &[Shader], dictionary: &Dictionary) -> Result<u64, ResourceError> {
    let mut pointers = Vec::new();
    for shader in shaders {
        pointers.push(write_shader(out, shader, dictionary)?);
    }
    let mut list = vec![0u8; (pointers.len() * 8).next_multiple_of(16).max(16)];
    pointers.iter().enumerate().for_each(|(i, p)| put_u64(&mut list, i * 8, *p));
    let mut group = vec![0u8; 0x40];
    put_u64(&mut group, 0x08, dictionary.at);
    put_u64(&mut group, 0x10, out.add(&list));
    put_u16(&mut group, 0x18, pointers.len() as u16);
    put_u16(&mut group, 0x1A, pointers.len() as u16);
    Ok(out.add(&group))
}

/// A buffer object, which the game fills in when it loads the buffer.
fn buffer_object(out: &mut Out) -> u64 {
    let mut data = vec![0u8; 0x20];
    put_u32(&mut data, 0x00, 0x4091_0080);
    put_u32(&mut data, 0x04, 1);
    put_u32(&mut data, 0x10, 0x104);
    put_u32(&mut data, 0x18, 5);
    out.add(&data)
}

fn declaration(out: &mut Out, streams: &[Stream], vertices: usize) -> u64 {
    let (offsets, sizes, formats, stride) = declaration_fields(streams);
    let mut data = vec![0u8; 0x140];
    for (slot, offset) in offsets.iter().enumerate() {
        put_u32(&mut data, slot * 4, *offset);
    }
    data[208..260].copy_from_slice(&sizes);
    data[260..312].copy_from_slice(&formats);
    put_u64(&mut data, 0x138, ((vertices as u64 * 4) << 8) | ((stride as u64 / 4) << 4) | 1);
    out.add(&data)
}

type BoxCorners = ([f32; 3], [f32; 3]);

/// The game's own clothes give some weights this index, which names no bone.
const NO_BONE: usize = 255;

/// A skinned model's vertices have weights and indices. The indices are kept
/// as they are: the game's own clothes have some past their bone list, and its
/// cloth has them in models that are not skinned.
fn check_skin(g: &Geometry, skinned: bool) -> Result<(), ResourceError> {
    if !skinned {
        return Ok(());
    }
    let has = |letter| g.layout.iter().any(|e| e.letter == letter);
    if !has('W') || !has('I') {
        return Err(bad("a skinned model has vertices without blend weights (W) or indices (I)"));
    }
    let count = |letter| g.layout.iter().filter(|e| e.letter == letter).count();
    if count('W') != count('I') {
        return Err(bad("a skinned model needs as many blend weights (W) as indices (I)"));
    }
    if g.layout.iter().any(|e| matches!(e.letter, 'W' | 'I') && !matches!(e.format, 5 | 6)) {
        return Err(bad("blend weights (W) and indices (I) take four bytes each (formats 5 and 6)"));
    }
    Ok(())
}

/// The geometry's indices with a weight that are past a list of `bones`.
fn has_past_bones(g: &Geometry, bones: usize) -> bool {
    // The values of the first W and I, then of the second ones, at their places in a vertex.
    let places = |letter| {
        let mut at = 0;
        let mut found = Vec::new();
        for e in &g.layout {
            if e.letter == letter {
                found.push(at);
            }
            at += super::vertex_layout_values(*e);
        }
        found
    };
    let past = |index: f32| index as usize >= bones && index as usize != NO_BONE;
    places('W')
        .into_iter()
        .zip(places('I'))
        .any(|(w, i)| g.values.chunks_exact(g.stride()).any(|v| (0..4).any(|k| v[w + k] > 0.0 && past(v[i + k]))))
}

/// What of a model's skin is written but looks like a mistake.
fn model_skin_warning(model: &Model) -> Option<String> {
    let weighted = |g: &Geometry| g.layout.iter().any(|e| matches!(e.letter, 'W' | 'I'));
    if model.bones.is_empty() && model.unlisted_bones == 0 {
        let loose = model.geometries.iter().any(weighted);
        return loose.then(|| "a model without HasSkin has blend weights or indices".to_string());
    }
    let bones = model.bones.len();
    let past = bones != 0 && model.geometries.iter().any(|g| has_past_bones(g, bones));
    past.then(|| format!("a vertex moves with a bone past the {bones} of BoneMapping"))
}

/// Skins that are written as they are, because some of the game's clothes and
/// cloth are like that, but that a model made by hand should not have.
pub fn skin_warnings(drawable: &Drawable) -> Vec<String> {
    let mut found: Vec<String> = drawable.lods.iter().flatten().filter_map(model_skin_warning).collect();
    found.sort();
    found.dedup();
    found
}

fn write_geometry(out: &mut Out, g: &Geometry, model: &Model) -> Result<(u64, BoxCorners), ResourceError> {
    let bones = model.bones.len().max(usize::from(model.unlisted_bones));
    let (count, stride) = (g.vertex_count(), g.stride());
    if count == 0 || g.indices.is_empty() || !g.indices.len().is_multiple_of(3) {
        return Err(bad("a geometry has no triangles"));
    }
    if count > MAX_VERTICES || g.indices.iter().any(|&i| i as usize >= count) {
        return Err(bad(format!(
            "a geometry has {count} vertices and indices past them (at most {MAX_VERTICES} fit one geometry)"
        )));
    }
    let streams = streams(g).map_err(bad)?;
    check_skin(g, bones != 0)?;
    let data: Vec<u8> = streams.iter().flat_map(|s| s.data.iter().copied()).collect();
    let vertex_data = out.add(&data);
    let index_data: Vec<u8> = g.indices.iter().flat_map(|&i| (i as u16).to_le_bytes()).collect();
    let index_data = out.add(&index_data);
    let declaration = declaration(out, &streams, count);
    let size: usize = streams.iter().map(|s| usize::from(s.size)).sum();
    let mut vb = vec![0u8; 0x40];
    put_u32(&mut vb, 0x00, 0x4091_2400);
    put_u32(&mut vb, 0x04, 1);
    put_u32(&mut vb, 0x08, count as u32);
    put_u32(&mut vb, 0x0C, size as u32);
    put_u32(&mut vb, 0x10, 0x0020_9000);
    put_u64(&mut vb, 0x18, vertex_data);
    put_u64(&mut vb, 0x30, buffer_object(out));
    put_u64(&mut vb, 0x38, declaration);
    let mut ib = vec![0u8; 0x40];
    put_u32(&mut ib, 0x00, 0x4091_23E0);
    put_u32(&mut ib, 0x04, 1);
    put_u32(&mut ib, 0x08, g.indices.len() as u32);
    put_u32(&mut ib, 0x0C, 2);
    put_u32(&mut ib, 0x10, 0x0020_A000);
    put_u64(&mut ib, 0x18, index_data);
    put_u64(&mut ib, 0x30, buffer_object(out));
    let mut geometry = vec![0u8; 0x40];
    put_u64(&mut geometry, 0x08, out.add(&vb));
    put_u64(&mut geometry, 0x10, out.add(&ib));
    put_u32(&mut geometry, 0x2C, bones as u32);
    debug_assert!(stride > 0);
    Ok((out.add(&geometry), geometry_bounds(g, &streams)))
}

/// The box around a geometry's positions.
fn geometry_bounds(g: &Geometry, streams: &[Stream]) -> BoxCorners {
    if let Some(bounds) = g.bounds {
        return bounds;
    }
    let positions = streams.iter().find(|s| s.slot == 0).map(|s| s.data.as_slice()).unwrap_or(&[]);
    let (mut min, mut max) = ([f32::MAX; 3], [f32::MIN; 3]);
    for v in positions.chunks(12).filter(|v| v.len() == 12) {
        for k in 0..3 {
            let x = f32::from_le_bytes(v[k * 4..k * 4 + 4].try_into().unwrap_or_default());
            min[k] = min[k].min(x);
            max[k] = max[k].max(x);
        }
    }
    (min, max)
}

/// Writes a box as the game stores it: min, `w` = min x, max, `w` = max x.
fn put_box(d: &mut [u8], at: usize, (min, max): ([f32; 3], [f32; 3])) {
    for k in 0..3 {
        put_f32(d, at + k * 4, min[k]);
        put_f32(d, at + 16 + k * 4, max[k]);
    }
    put_f32(d, at + 12, min[0]);
    put_f32(d, at + 28, max[0]);
}

fn union(boxes: &[([f32; 3], [f32; 3])]) -> ([f32; 3], [f32; 3]) {
    let mut all = ([f32::MAX; 3], [f32::MIN; 3]);
    for (min, max) in boxes {
        for k in 0..3 {
            all.0[k] = all.0[k].min(min[k]);
            all.1[k] = all.1[k].max(max[k]);
        }
    }
    all
}

/// A model with its geometries; gives the model's address.
fn write_model(out: &mut Out, model: &Model, shaders: usize) -> Result<u64, ResourceError> {
    let n = model.geometries.len();
    if n == 0 {
        return Err(bad("a model has no geometry"));
    }
    let mut pointers = vec![0u8; (8 * n).max(16)];
    let mut boxes = vec![0u8; 32 * if n > 1 { n + 1 } else { 1 }];
    let mut mapping = vec![0u8; (2 * n).div_ceil(16) * 16];
    let mut written = Vec::new();
    for (i, g) in model.geometries.iter().enumerate() {
        if usize::from(g.shader) >= shaders {
            return Err(bad(format!("a geometry uses shader {}, the drawable has {shaders}", g.shader)));
        }
        let (geometry, bounds) = write_geometry(out, g, model)?;
        put_u64(&mut pointers, i * 8, geometry);
        put_u16(&mut mapping, i * 2, g.shader);
        put_box(&mut boxes, 32 * (i + usize::from(n > 1)), bounds);
        written.push(bounds);
    }
    if n > 1 {
        put_box(&mut boxes, 0, model.bounds.unwrap_or_else(|| union(&written)));
    }
    let mut data = vec![0u8; 0x40];
    put_u32(&mut data, 0x00, 0x4061_0A98);
    put_u32(&mut data, 0x04, 1);
    put_u64(&mut data, 0x08, out.add(&pointers));
    put_u16(&mut data, 0x10, n as u16);
    put_u16(&mut data, 0x12, n as u16);
    put_u64(&mut data, 0x18, out.add(&boxes));
    put_u64(&mut data, 0x20, out.add(&mapping));
    data[0x33] = model.bone;
    data[0x34] = 0xFF;
    put_u16(&mut data, 0x36, n as u16);
    write_binding(out, &mut data, model)?;
    Ok(out.add(&data))
}

/// How many bones a skinned model moves with, that it is skinned, and the
/// list of their tags if it has one.
fn write_binding(out: &mut Out, data: &mut [u8], model: &Model) -> Result<(), ResourceError> {
    let listed = u8::try_from(model.bones.len()).map_err(|_| bad("a model moves with more than 255 bones"))?;
    let count = listed.max(model.unlisted_bones);
    if count == 0 {
        return Ok(());
    }
    if listed != 0 {
        let mut tags = vec![0u8; (2 * model.bones.len()).next_multiple_of(16)];
        model.bones.iter().enumerate().for_each(|(i, &t)| put_u16(&mut tags, i * 2, t));
        put_u64(data, 0x28, out.add(&tags));
    }
    put_u32(data, 0x30, u32::from(count) | 0x100);
    data[0x35] = 1;
    Ok(())
}

/// A list of the models of one level; gives its address.
fn write_level(out: &mut Out, models: &[Model], shaders: usize) -> Result<u64, ResourceError> {
    let mut pointers = vec![0u8; (8 * models.len()).max(16)];
    for (i, m) in models.iter().enumerate() {
        put_u64(&mut pointers, i * 8, write_model(out, m, shaders)?);
    }
    let mut list = vec![0u8; 16];
    put_u64(&mut list, 0, out.add(&pointers));
    put_u16(&mut list, 8, models.len() as u16);
    put_u16(&mut list, 10, models.len() as u16);
    Ok(out.add(&list))
}

fn write_root(root: &mut [u8], d: &Drawable, lists: &[Option<u64>; 4], (group, pages, name): (u64, u64, u64)) {
    put_u64(root, 0x08, pages);
    put_u64(root, 0xA8, name);
    put_u64(root, 0x10, group);
    for k in 0..3 {
        put_f32(root, 0x20 + k * 4, d.sphere.0[k]);
        put_f32(root, 0x30 + k * 4, d.bounds.0[k]);
        put_f32(root, 0x40 + k * 4, d.bounds.1[k]);
    }
    put_f32(root, 0x2C, d.sphere.1);
    let flags = d.flags.iter().flatten().next().copied().unwrap_or(0);
    for (k, list) in lists.iter().enumerate() {
        if let Some(list) = *list {
            put_u64(root, 0x50 + k * 8, list);
            put_u32(root, 0x80 + k * 4, 0xFF00 | d.flags[k].unwrap_or(flags));
        }
        put_f32(root, 0x70 + k * 4, d.distances[k].unwrap_or(NO_LOD_DISTANCE));
    }
}

/// The size to fill a system segment of `len` bytes up to, so that it is one page.
fn one_page(len: usize) -> usize {
    if len <= PAGE { len.next_multiple_of(16) } else { len.next_multiple_of(PAGE) }
}

/// A Red Dead Redemption 2 drawable (resource version 162) as `drawable` describes it.
pub fn build_ydr_rdr2(drawable: &Drawable) -> Result<Resource, ResourceError> {
    let mut out = Out::new();
    write_drawable(&mut out, drawable)?;
    Ok(out.finish())
}

/// Appends a drawable (its root, shaders and models) to `out` and returns the
/// address of its root. The first drawable of an empty `out` is the root of a
/// `.ydr`; a dictionary or a fragment writes several.
pub(super) fn write_drawable(out: &mut Out, drawable: &Drawable) -> Result<u64, ResourceError> {
    // Without a skeleton only the root is there, as in the game's files.
    let bones = drawable.skeleton.as_ref().map_or(1, |s| s.bones.len());
    write_drawable_for(out, drawable, bones, None)
}

/// Like [`write_drawable`] for a drawable whose models move with the `bones`
/// bones of a skeleton, its own or one that is there already. Shader slots that
/// name a texture of `dictionary` point at it; without one the drawable's own
/// textures are written and used.
pub(super) fn write_drawable_for(
    out: &mut Out,
    drawable: &Drawable,
    bones: usize,
    dictionary: Option<&Dictionary>,
) -> Result<u64, ResourceError> {
    if drawable.lods.iter().all(Vec::is_empty) {
        return Err(bad("the drawable has no model in any detail level"));
    }
    if drawable.shaders.is_empty() {
        return Err(bad("the drawable has no shaders"));
    }
    if let Some(m) = drawable.lods.iter().flatten().find(|m| usize::from(m.bone) >= bones) {
        return Err(bad(format!("a model moves with bone {} (BoneIndex), the drawable has {bones}", m.bone)));
    }
    let at = out.add(&[0u8; ROOT_SIZE]);
    let own;
    let dictionary = match dictionary {
        Some(there) => there,
        None => {
            own = write_textures(out, drawable)?;
            &own
        }
    };
    let group = write_shader_group(out, &drawable.shaders, dictionary)?;
    let skeleton = drawable.skeleton.as_ref().map(|s| write_skeleton(out, s)).transpose()?;
    let mut lists = [None; 4];
    for (k, models) in drawable.lods.iter().enumerate().filter(|(_, m)| !m.is_empty()) {
        lists[k] = Some(write_level(out, models, drawable.shaders.len())?);
    }
    let collision = drawable.collision.as_deref().map(|xml| write_collision(out, xml)).transpose()?;
    let mut pages = vec![0u8; 0x30];
    pages[8] = 1;
    pages[9] = out.graphics_pages();
    let pages = out.add(&pages);
    let mut root = vec![0u8; ROOT_SIZE];
    let name = out.string(&drawable.name);
    write_root(&mut root, drawable, &lists, (group, pages, name));
    put_u64(&mut root, 0x18, skeleton.unwrap_or(0));
    put_u64(&mut root, 0xB8, collision.unwrap_or(0));
    out.patch(at, &root);
    Ok(at)
}
