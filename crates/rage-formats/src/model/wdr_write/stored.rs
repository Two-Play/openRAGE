//! The meshes of a model as its file has them, every vertex component
//! included: what openFormats files are written from and compared with.

use rage_resource::rsc5::Rsc5Editor;
use rage_resource::{Resource, ResourceError};

use super::source::{COLOUR, NORMAL, Original, TANGENT, UV};
use super::{children, drawable_at, entries, level_count, originals_at, put_textures};
use crate::math::Mat4;
use crate::model::wdr::{TYPE_FRAGMENT, pointer_list, ptr};
use crate::texture::Texture;
use crate::ydr_write::Place;

/// How many sets of texture coordinates are kept.
pub const UV_SETS: usize = 6;

/// A model of a detail level.
#[derive(Debug, Clone, Default)]
pub struct StoredModel {
    /// The bone in the file (byte `0x17`).
    pub number: u8,
    /// The skeleton bone its vertices are on.
    pub bone: usize,
    /// From its space to the drawable's, where they differ.
    pub place: Option<Mat4>,
    pub skinned: bool,
    /// The spheres around its geometries, the first around all of them when
    /// there are several. None for a skinned model.
    pub spheres: Vec<[f32; 4]>,
    pub geometries: Vec<StoredGeometry>,
}

/// The triangles of one shader.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StoredGeometry {
    pub shader: u16,
    pub indices: Vec<u16>,
    pub vertices: Vec<StoredVertex>,
}

/// A vertex; components the file's vertices do not have are zero.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct StoredVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub weights: [f32; 4],
    /// Bones of the skeleton.
    pub bones: [u16; 4],
    /// In the order of the file: blue, green, red, alpha.
    pub colour: [u8; 4],
    pub tangent: [f32; 4],
    pub uvs: [[f32; 2]; UV_SETS],
}

/// The detail levels of the drawable at `place`.
pub fn stored_at(res: &Resource, place: Place) -> Result<Vec<Vec<StoredModel>>, ResourceError> {
    let root = drawable_at(res, place)?;
    let mut levels: Vec<Vec<StoredModel>> = vec![Vec::new(); level_count(res, root)?];
    let mut last = None;
    for o in originals_at(res, place)? {
        let level = &mut levels[o.level];
        if last != Some((o.level, o.model)) {
            last = Some((o.level, o.model));
            level.push(model(res, &o)?);
        }
        if let Some(model) = level.last_mut() {
            model.geometries.push(geometry(&o));
        }
    }
    Ok(levels)
}

/// The model of `o`, still without its geometries.
fn model(res: &Resource, o: &Original) -> Result<StoredModel, ResourceError> {
    let count = pointer_list(res, o.model + 0x04)?.len() as u64;
    let at = ptr(res, o.model + 0x0C)?;
    let spheres = if at == 0 { 0 } else { count + u64::from(count > 1) };
    Ok(StoredModel {
        number: o.site.number,
        bone: o.site.bone,
        place: o.site.place,
        skinned: o.bones.is_some(),
        spheres: (0..spheres).map(|i| crate::drawable::floats(res, at + i * 16)).collect::<Result<_, _>>()?,
        geometries: Vec::new(),
    })
}

fn geometry(o: &Original) -> StoredGeometry {
    let vertices = (0..o.positions.len()).map(|i| vertex(o, i)).collect();
    StoredGeometry { shader: o.shader, indices: o.indices.clone(), vertices }
}

fn vertex(o: &Original, i: usize) -> StoredVertex {
    let v = o.vertex(i);
    let (bones, weights) = o.blend(i).unwrap_or_default();
    StoredVertex {
        position: o.positions[i],
        normal: o.layout.floats(v, NORMAL).unwrap_or_default(),
        weights: weights.map(|w| f32::from(w) / 255.0),
        bones,
        colour: o.layout.bytes(v, COLOUR).unwrap_or_default(),
        tangent: o.layout.floats(v, TANGENT).unwrap_or_default(),
        uvs: std::array::from_fn(|k| o.layout.floats(v, UV + k).unwrap_or_default()),
    }
}

/// The drawables of a file with meshes: their addresses and places.
pub(crate) fn places(res: &Resource) -> Result<Vec<(u64, Place)>, ResourceError> {
    if res.version == TYPE_FRAGMENT {
        let children = children(res)?;
        return Ok(children.iter().enumerate().map(|(i, c)| (c.drawable, Place::Child(i))).collect());
    }
    Ok(entries(res)?.into_iter().enumerate().map(|(i, (_, d))| (d, Place::Entry(i))).collect())
}

/// The file with other bytes at some addresses of its memory.
pub fn put_values(template: &Resource, flags: u32, values: &[(u64, Vec<u8>)]) -> Result<Vec<u8>, ResourceError> {
    let mut e = Rsc5Editor::new(template, flags)?;
    for (at, bytes) in values {
        e.resource.bytes_mut(*at, bytes.len())?.copy_from_slice(bytes);
    }
    e.build()
}

/// The `.wdr` with textures inside, added or in place of those of the same name.
pub fn put_embedded(template: &Resource, flags: u32, textures: Vec<Texture>) -> Result<Vec<u8>, ResourceError> {
    put_textures(template, flags, textures)
}
