//! Red Dead Redemption 2 drawables (`.ydr`) written from an XML description.
//!
//! The XML is the `RDR2Drawable` document that Blender's Sollumz add-on for
//! Red Dead Redemption 2 exports. Unlike [`crate::ydr_write`], which puts new
//! geometry on a drawable that exists, this builds the whole drawable: its
//! shaders with textures, samplers and constant values of your choice, the
//! detail levels and the vertex layout of each geometry.
//!
//! ```text
//! <RDR2Drawable version="1">
//!  <Name>…</Name>
//!  <BoundingSphereCenter x= y= z= /> <BoundingSphereRadius value= />
//!  <BoundingBoxMin x= y= z= />       <BoundingBoxMax x= y= z= />
//!  <LodDistHigh value= /> … <FlagsHigh value= />
//!  <ShaderGroup>
//!   <TextureDictionary><Textures><Item><Name>…</Name></Item></Textures></TextureDictionary>
//!   <Shaders><Item>
//!   <Name>standard</Name> <DrawBucket value= />
//!   <Parameters><BufferSizes>192</BufferSizes><Items>
//!    <Item type="Texture" name= index= texture= />
//!    <Item type="Sampler" name= index= sampler= />
//!    <Item type="CBuffer" name= buffer= offset= length= x= y= z= w= />
//!   </Items></Parameters>
//!  </Item></Shaders></ShaderGroup>
//!  <LodHigh><Models><Item><Geometries><Item>
//!   <ShaderID value= /> <VertexLayout><Semantics>PNXCTT</Semantics><Formats>399522</Formats></VertexLayout>
//!   <Vertices>one vertex a line, values separated by tabs</Vertices>
//!   <Indices>…</Indices>
//!  </Item></Geometries></Item></Models></LodHigh>
//! </RDR2Drawable>
//! ```
//!
//! Vertices have the values of the letters of their `Semantics` in order:
//! `P` position, `N` normal, `X` tangent, `C` colour, `T` texture coordinates
//! (and the blend weights `W` and indices `I` of skinned geometry); the digit of
//! `Formats` at the same place says how many values the letter has.
//!
//! A skinned model has `<HasSkin value="True" />` and `<BoneMapping>`, the tags
//! of the bones it moves with; the `I` values of its vertices are places in that
//! list. A `<Skeleton>` is written as the drawable's own; a part without one
//! uses the ped's bones.

mod build;
mod check;
mod dictionary;
mod fragment;
pub(crate) mod names;
mod parse;
mod read;
mod skeleton;
mod vertex;
mod write;

#[cfg(test)]
use build::{Out, write_drawable};

use crate::texture::Texture;

pub use build::{build_ydr_rdr2, skin_warnings};
pub use check::{check_ydd_xml, check_ydr_xml, check_yft_xml};
pub use dictionary::{Entry, build_ydd_rdr2, dictionary_drawables, parse_ydd_xml, read_dictionary};
pub use fragment::{parse_yft_xml, replace_yft_rdr2};
pub(crate) use names::name_of;
pub use parse::{parse_ydr_xml, vertex_layout_values};
pub use read::{read_drawable, read_fragment, read_textures};
pub use skeleton::{Bone, Skeleton};
pub use write::{ydd_xml, ydr_xml, yft_xml};

/// A parameter of a shader, as the XML lists them.
#[derive(Debug, Clone, PartialEq)]
pub enum Param {
    /// A texture slot, `texture` the name of the texture in the drawable's
    /// dictionary (or the game's), none for an empty slot.
    Texture { name: String, index: u32, texture: Option<String> },
    /// A sampler: its place and the number of the sampler state.
    Sampler { name: String, index: u32, sampler: u32 },
    /// A slot of a second kind that the game's files leave empty; Sollumz
    /// calls it `Unknown`.
    Unknown { name: String, index: u32 },
    /// A constant: `length` bytes at `offset` of constant buffer `buffer`,
    /// given as floats (more than four for an array).
    Constant { name: String, buffer: u32, offset: u32, length: u32, values: Vec<f32> },
}

impl Param {
    pub fn name(&self) -> &str {
        match self {
            Param::Texture { name, .. }
            | Param::Sampler { name, .. }
            | Param::Unknown { name, .. }
            | Param::Constant { name, .. } => name,
        }
    }
}

/// A shader with its parameters.
#[derive(Debug, Clone, PartialEq)]
pub struct Shader {
    pub name: String,
    pub draw_bucket: u32,
    /// The high bit of the bucket's byte (`DrawBucketFlag`).
    pub draw_bucket_flag: bool,
    /// Bytes of each constant buffer.
    pub buffer_sizes: Vec<u32>,
    pub params: Vec<Param>,
}

/// One kind of value of a vertex, with its place in the layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VertexElement {
    /// The letter of the semantics.
    pub letter: char,
    /// The number of the format (the digit of `Formats`).
    pub format: u8,
}

/// The vertices of a geometry: `values` holds [`Geometry::stride`] numbers for each one.
#[derive(Debug, Clone, PartialEq)]
pub struct Geometry {
    pub shader: u16,
    pub bounds: Option<([f32; 3], [f32; 3])>,
    /// Which colour slot the first colour goes to (`ColourSemantic`): 0, the first, or 1, the second.
    pub colour_semantic: u8,
    pub layout: Vec<VertexElement>,
    pub values: Vec<f32>,
    /// Three per triangle.
    pub indices: Vec<u32>,
}

impl Geometry {
    /// How many numbers one vertex has in `values`.
    pub fn stride(&self) -> usize {
        self.layout.iter().map(|e| vertex_layout_values(*e)).sum()
    }

    pub fn vertex_count(&self) -> usize {
        match self.stride() {
            0 => 0,
            stride => self.values.len() / stride,
        }
    }
}

/// A model: geometries drawn together.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Model {
    pub bounds: Option<([f32; 3], [f32; 3])>,
    pub geometries: Vec<Geometry>,
    /// The bone tags of a skinned model (`BoneMapping`), empty for a model that is not.
    pub bones: Vec<u16>,
    /// For a skinned model without a bone list, as the game's own are: how
    /// many bones it moves with (`BonesCount`).
    pub unlisted_bones: u8,
    /// The bone a model that is not skinned moves with (`BoneIndex`), 0 the root.
    pub bone: u8,
}

/// The drawable the XML describes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drawable {
    pub name: String,
    pub sphere: ([f32; 3], f32),
    pub bounds: ([f32; 3], [f32; 3]),
    /// High, medium, low and very low detail: switch distance and render flags.
    pub distances: [Option<f32>; 4],
    pub flags: [Option<u32>; 4],
    pub shaders: Vec<Shader>,
    /// The drawable's own bones (`<Skeleton>`); a ped part without one uses the ped's.
    pub skeleton: Option<Skeleton>,
    pub lods: [Vec<Model>; 4],
    /// Names of the textures the XML lists in the drawable's `TextureDictionary`.
    pub embedded: Vec<String>,
    /// The textures to embed: the XML has only their names, so the caller loads them.
    pub textures: Vec<Texture>,
    /// The `<Bounds>` element of the embedded collision, as XML text.
    pub collision: Option<String>,
    /// Elements of the XML the writer has no use for yet.
    pub ignored: Vec<String>,
}

#[cfg(test)]
mod tests;
