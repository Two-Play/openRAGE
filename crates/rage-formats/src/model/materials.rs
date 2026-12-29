//! The materials of a model: its shaders with their textures and numbers, read and changed the same way in
//! GTA IV, GTA V (Legacy, Enhanced), Red Dead Redemption 2 and, as far as its files are known, GTA VI.
//!
//! A change moves nothing that is in the file. Numbers are written over the old ones. A texture name is written
//! over the old one if it fits there and nothing else points at it; else the slot gets a new reference in memory
//! added behind the rest. A slot that is to show a texture the model carries itself points at that texture.
//!
//! Where the parts are:
//!
//! * GTA IV: see [`crate::wdr`]; of the shader also the draw bucket (`0x09`) and the preset's file name (`0x48`).
//!   The number at `0x54` stays: the game's own files have up to four different ones for the same preset, so it
//!   is not what the game finds it by;
//! * GTA V Legacy, shader (`0x30` bytes): `0x00` parameters (16 bytes each: type, 0 a texture, else how many times
//!   four floats; pointer at `0x08`; the name hashes follow the last parameter's numbers), `0x08` name,
//!   `0x10` parameter count, `0x11` draw bucket, `0x18` hash of the preset's file name, `0x20` bucket mask;
//! * Enhanced and Red Dead Redemption 2, shader (`0x40` bytes): `0x00` name, `0x08` pointers to the constant
//!   buffers, `0x10` texture slots, `0x20` list of the parameters (`0x00` how many buffers and texture slots,
//!   `0x04` parameters, then name hash and place of each), `0x39` draw bucket, `0x3A` size of the block that
//!   starts with the pointers, `0x3C` bucket mask. Buffers and slots are there several times: twelve times in
//!   Enhanced, whose files leave all slots but the first ones empty, four times in Red Dead Redemption 2, which
//!   keeps a second set of the buffers behind the block. Every copy that held the old value gets the new one. The
//!   preset is not kept;
//! * GTA VI: like Enhanced, but a texture (80 bytes) points at `0x30` to what has the key of the picture in the
//!   texture pools at `0x08`. That key stands for the name here; it is changed where it is, never moved.

use rage_core::hash::joaat;
use rage_resource::{Resource, ResourceError};

use crate::model::{drawable, wdr};
use crate::ytd;

mod names;
mod read;
mod write;

pub use names::unknown_preset;
pub use read::read;
pub use write::{Output, apply};

fn bad(msg: impl Into<String>) -> ResourceError {
    ResourceError::Format(msg.into())
}

/// How a model's shaders are stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    Gta4,
    /// GTA V Legacy.
    Legacy,
    /// GTA V Enhanced.
    Enhanced,
    Rdr2,
    Gta6,
}

/// A shader of a model.
#[derive(Debug, Clone, PartialEq)]
pub struct Material {
    /// Name of the shader (`normal_spec`), `hash_XXXXXXXX` when it is not known.
    pub shader: String,
    /// Name of its preset (`.sps`) without the extension, where the file keeps it.
    pub preset: Option<String>,
    /// When it is drawn: 0 solid, 1 see-through, 2 decals, 3 cutouts, …
    pub bucket: u8,
    pub params: Vec<Param>,
    /// Where the shader is in the file.
    pub(crate) at: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    pub name: String,
    pub value: Value,
    /// Where the number starts, or the slot that points at the texture; first the one that is read, then copies.
    pub(crate) places: Vec<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Numbers(Vec<f32>),
    /// The texture's name, none for an empty slot.
    Texture {
        name: Option<String>,
        /// Whether the model carries this texture itself.
        inside: bool,
    },
}

/// The shaders of one drawable. Parts of a model that share them are one group.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub materials: Vec<Material>,
    /// The textures the drawable carries: name and place.
    pub(crate) textures: Vec<(String, u64)>,
}

impl Group {
    /// The other materials that have their parameters in the same place of the file as `material`: what changes for
    /// one of them changes for all. Models of Red Dead Redemption 2 save room this way.
    pub fn sharing(&self, material: usize) -> Vec<usize> {
        let place = |m: &Material| m.params.iter().find_map(|p| p.places.first().copied());
        let Some(own) = self.materials.get(material).and_then(place) else { return Vec::new() };
        let others = self.materials.iter().enumerate();
        others.filter(|(i, m)| *i != material && place(m) == Some(own)).map(|(i, _)| i).collect()
    }
}

/// What a material gets.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// Other numbers for the parameter with this place in the list, as many as it has.
    Numbers(usize, Vec<f32>),
    /// Another texture for it, none to empty the slot.
    Texture(usize, Option<String>),
    /// When it is drawn.
    Bucket(u8),
    /// Another preset, and the bucket that comes with it. It has to be one of the same shader, which only the
    /// game's preset files tell.
    Preset(String, u8),
}

/// A [`Change`] and the material it is for.
#[derive(Debug, Clone, PartialEq)]
pub struct Edit {
    pub group: usize,
    pub material: usize,
    pub change: Change,
}

/// The shader groups of a model (`ext`: `ydr`, `yft`, `ydd`, `wdr`, `wft`, `wdd`; GTA VI's say what they are), each once.
fn shader_groups(res: &Resource, layout: Layout, ext: &str) -> Result<Vec<u64>, ResourceError> {
    let owners = match layout {
        Layout::Gta4 => crate::wdr_write::drawable_addresses(res, ext)?,
        Layout::Rdr2 => drawable::model_drawables_rdr2(res, ext)?,
        Layout::Gta6 => crate::drawable6::edit::addresses(&res.system).map_err(|e| bad(e.to_string()))?,
        Layout::Legacy | Layout::Enhanced => drawable::model_drawables(res, ext)?,
    };
    let mut groups = Vec::new();
    for d in owners.into_iter().filter(|&d| d != 0) {
        let group = if layout == Layout::Gta4 {
            wdr::ptr(res, d + 0x08).ok().filter(|&g| wdr::valid(res, g)).unwrap_or(0)
        } else {
            res.u64(d + 0x10)?
        };
        if group != 0 && !groups.contains(&group) {
            groups.push(group);
        }
    }
    Ok(groups)
}

/// The layout of a model file: `version` is that of its resource, `rsc` the first bytes of the file.
pub fn layout_of(res: &Resource, rsc: &[u8]) -> Result<Layout, ResourceError> {
    match rsc.get(..4) {
        Some(b"RSC\x05") => Ok(Layout::Gta4),
        Some(b"RSC7") => Ok(if drawable::is_enhanced(res.version)? { Layout::Enhanced } else { Layout::Legacy }),
        Some(b"RSC8") => Ok(Layout::Rdr2),
        _ => Err(bad("not a model of GTA IV, GTA V or Red Dead Redemption 2")),
    }
}

/// The hash presets are known by in GTA V: that of the file name.
pub fn preset_hash(name: &str) -> u32 {
    joaat(&format!("{name}.sps"))
}

#[cfg(test)]
mod tests;
