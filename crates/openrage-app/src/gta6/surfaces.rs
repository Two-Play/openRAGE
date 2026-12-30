//! GTA VI: the colours of weapons and of clothes.
//!
//! The shader of a weapon's part or of most clothes has no picture of its colours. Each vertex
//! says which of eight material slots it belongs to: the green of its
//! shading is 2, 6, 10 … 30, a step of 4 for each slot. One of the shader's
//! pictures says the same for each pixel, in its red; most parts (724 of
//! 805) name one that is in no texture pool, so the vertices count where the
//! picture is missing. Which set of materials fills the slots is in the
//! weapon metadata, with the element of the model (see [`super::guns`]).
//!
//! `weapon_surface_presets.#mt` has the sets: the material of each slot and
//! colours that take the place of the material's own in a slot; and the
//! materials with their colours. A colour has a name, a layer (0 to 3; what
//! the others are for the files do not say) and a slot (255 in a material),
//! and is stored ABGR, like the palettes of the kits; the flare gun is
//! orange only that way round. The surface colour is the one named
//! `F574261B`, of layer 0.
//!
//! `pedgarmentpresets_v2.#mt` has the same for clothes; a kit's item names its
//! set (see [`super::kits`]). It is too large to be read as XML. The sets' colours
//! are those the items' tags say in words, and close to the average colours some
//! items have. The patterns that lie over them are in [`super::patterns`].

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use rage_core::bytes::LeRead;
use rage_formats::drawable::{Drawable, Mesh};
use rage_formats::psin::{self, Psin};
use rage_formats::texture::Texture;
use roxmltree::{Document, Node as Xml};

use super::patterns::Patterns;
use crate::assets::gta6::weapons::item_hash;
use crate::assets::gta6::{child, child_hash, list, name_hash};

const PRESETS: &str = "data.rpf/data/weapon_surface_presets.#mt";
const GARMENTS: &str = "data.rpf/data/pedgarmentpresets_v2.#mt";
const SETS: &str = "hash_FD540657";
const MATERIALS: &str = "hash_42FA4D39";
const SET_SLOTS: &str = "hash_4A1EBC36";
const COLOURS: &str = "hash_FC24D9C5";
const NUMBERS: &str = "hash_1652FCE8";
const TEXTURES: &str = "hash_0F208402";
const COLOUR_NAME: &str = "hash_ACEC22BE";
const COLOUR_VALUE: &str = "hash_F4E53011";
const COLOUR_LAYER: &str = "hash_3DBCF2F4";
const COLOUR_SLOT: &str = "hash_AADEB53E";
const SURFACE: u32 = 0xF574_261B;
/// The slot of a material's own colours.
const ANY: u8 = 255;
/// The shader parameter of the picture of the slots.
pub(crate) const SLOT_PICTURE: u32 = 0x8ADB_8480;
/// The pictures made are at most this wide and high.
const SIZE: usize = 256;
/// The colour of a slot whose material has none.
const UNKNOWN: [u8; 3] = [128, 128, 128];

/// The colour of each slot.
pub(crate) type Slots = [Option<[u8; 3]>; 8];

/// A value a set or a material has: which one, of what layer and in what slot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Said<T> {
    pub name: u32,
    pub layer: u8,
    pub slot: u8,
    pub value: T,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Colour {
    name: u32,
    rgb: [u8; 3],
    layer: u8,
    slot: u8,
}

fn colours(node: Xml) -> Vec<Colour> {
    let number = |item: Xml, name: &str| child(item, name)?.attribute("value")?.parse::<u64>().ok();
    let colour = |item: Xml| {
        let abgr = u32::try_from(number(item, COLOUR_VALUE)?).ok()?;
        let [r, g, b, _] = abgr.to_le_bytes();
        let small = |name| number(item, name).and_then(|n| u8::try_from(n).ok());
        Some(Colour {
            name: child_hash(item, COLOUR_NAME)?,
            rgb: [r, g, b],
            layer: small(COLOUR_LAYER)?,
            slot: small(COLOUR_SLOT)?,
        })
    };
    list(node, COLOURS).into_iter().filter_map(colour).collect()
}

/// What a set or a material (the struct `kind`) of a file read directly says in its list `of`: the name, layer
/// and slot of each value, and the value as `read` finds it.
fn stored<T>(
    file: &Psin,
    (kind, value): (u32, &[u8]),
    of: &str,
    read: impl Fn(&[u8], usize) -> Option<T>,
) -> Option<Vec<Said<T>>> {
    let all = file.items_of(kind, name_hash(of), value)?;
    let Some(item) = all.item_type else { return Some(Vec::new()) };
    let at = |name| file.member_offset(item, name_hash(name));
    let (name, value, layer, slot) = (at(COLOUR_NAME)?, at(COLOUR_VALUE)?, at(COLOUR_LAYER)?, at(COLOUR_SLOT)?);
    let said = |item: &&[u8]| {
        Some(Said {
            name: item.u32_at(name)?,
            layer: *item.get(layer)?,
            slot: *item.get(slot)?,
            value: read(item, value)?,
        })
    };
    Some(all.items.iter().filter_map(said).collect())
}

/// The colours of a set or a material of a file read directly.
fn stored_colours(file: &Psin, of: (u32, &[u8])) -> Option<Vec<Colour>> {
    let rgb = |item: &[u8], at: usize| {
        let [r, g, b, _] = item.u32_at(at)?.to_le_bytes();
        Some([r, g, b])
    };
    let all = stored(file, of, COLOURS, rgb)?;
    Some(all.into_iter().map(|c| Colour { name: c.name, rgb: c.value, layer: c.layer, slot: c.slot }).collect())
}

/// What a set or a material of clothes says of the patterns.
fn stored_patterns(file: &Psin, of: (u32, &[u8])) -> Option<super::patterns::Words> {
    use super::patterns::{Words, is_colour, is_number, is_picture};
    let mut words = Words {
        pictures: stored(file, of, TEXTURES, |item, at| item.u64_at(at))?,
        numbers: stored(file, of, NUMBERS, |item, at| item.u32_at(at).map(f32::from_bits))?,
        colours: stored(file, of, COLOURS, |item, at| item.u32_at(at).map(|abgr| abgr.to_le_bytes()))?,
    };
    words.pictures.retain(|said| is_picture(said.name));
    words.numbers.retain(|said| is_number(said.name));
    words.colours.retain(|said| is_colour(said.name));
    Some(words)
}

/// The surface colour among `colours` for `slot`.
fn surface(colours: &[Colour], slot: u8) -> Option<[u8; 3]> {
    colours.iter().find(|c| c.name == SURFACE && c.slot == slot && c.layer == 0).map(|c| c.rgb)
}

/// The colours of a set's slots: its own, else those of the materials it names.
fn slots(own: &[Colour], names: impl Iterator<Item = Option<u32>>, materials: &HashMap<u32, Vec<Colour>>) -> Slots {
    let mut slots: Slots = [None; 8];
    for (i, name) in names.take(8).enumerate() {
        let material = || surface(materials.get(&name?)?, ANY);
        slots[i] = surface(own, i as u8).or_else(material);
    }
    slots
}

/// The colours of the slots of each set of materials, by its name, and the patterns of those that have any.
#[derive(Default)]
pub(crate) struct Surfaces(HashMap<u32, Slots>, HashMap<u32, Patterns>);

impl Surfaces {
    fn parse(xml: &str) -> Surfaces {
        let Ok(doc) = Document::parse(xml) else { return Surfaces::default() };
        let root = doc.root_element();
        let entries = |name| {
            list(root, name).into_iter().filter_map(|item| Some((child_hash(item, "key")?, child(item, "value")?)))
        };
        let materials: HashMap<u32, Vec<Colour>> =
            entries(MATERIALS).map(|(key, value)| (key, colours(value))).collect();
        let set = |value| slots(&colours(value), list(value, SET_SLOTS).into_iter().map(item_hash), &materials);
        Surfaces(entries(SETS).map(|(key, value)| (key, set(value))).collect(), HashMap::new())
    }

    /// The sets of a file read directly.
    fn of_file(file: &Psin) -> Option<Surfaces> {
        let materials = file.root_map(name_hash(MATERIALS))?;
        let kind = materials.value_type?;
        let (mut plain, mut patterned) = (HashMap::new(), HashMap::new());
        for (key, value) in materials.pairs {
            plain.extend(stored_colours(file, (kind, value)).map(|colours| (key as u32, colours)));
            patterned.extend(stored_patterns(file, (kind, value)).map(|words| (key as u32, words)));
        }
        let sets = file.root_map(name_hash(SETS))?;
        let kind = sets.value_type?;
        let mut all = Surfaces::default();
        for (key, value) in sets.pairs {
            let key = key as u32;
            let Some(names) = file.items_of(kind, name_hash(SET_SLOTS), value) else { continue };
            let names = || names.items.iter().map(|name| name.u32_at(0));
            all.0.extend(stored_colours(file, (kind, value)).map(|own| (key, slots(&own, names(), &plain))));
            let own = stored_patterns(file, (kind, value)).unwrap_or_default();
            let patterns = super::patterns::of_slots(&own, names().map(|name| patterned.get(&name?)));
            if patterns.iter().any(Option::is_some) {
                all.1.insert(key, patterns);
            }
        }
        Some(all)
    }

    fn read_garments(game: &Path) -> Option<Surfaces> {
        let (rage_rpf::vfs::Node::Rpf9File(rpf, i), _) = rage_mods::resolve(game, GARMENTS, None).ok()? else {
            return None;
        };
        Surfaces::of_file(&psin::parse(&rpf.read_at(i).ok()?).ok()?)
    }

    fn read(game: &Path) -> Surfaces {
        crate::metadata::load(game, None, PRESETS).map(|xml| Surfaces::parse(&xml.text)).unwrap_or_default()
    }

    pub fn slots(&self, set: u32) -> Option<&Slots> {
        self.0.get(&set)
    }

    /// The patterns that lie over the colours of a set's slots.
    pub fn patterns(&self, set: u32) -> Option<&Patterns> {
        self.1.get(&set)
    }
}

/// The sets of materials of a game; read on first use and kept.
pub(crate) fn surfaces(game: &Path) -> Arc<Surfaces> {
    static KNOWN: super::cache::PerGame<Surfaces> = super::cache::PerGame::new();
    KNOWN.get(game, || rage_rpf::in_own_threads(|| Surfaces::read(game)), |s| !s.0.is_empty())
}

/// The sets of materials of a game's clothes; read on first use and kept.
pub(crate) fn garments(game: &Path) -> Arc<Surfaces> {
    static CLOTHES: super::cache::PerGame<Surfaces> = super::cache::PerGame::new();
    let read = || rage_rpf::in_own_threads(|| Surfaces::read_garments(game)).unwrap_or_default();
    CLOTHES.get(game, read, |s| !s.0.is_empty())
}

/// The picture of a part's colours, named `name`: each pixel of the picture
/// of the slots (`slot_picture`) in the colour of its slot. Made smaller when
/// it is larger than [`SIZE`].
pub(crate) fn picture(name: &str, slot_picture: &Texture, slots: &Slots) -> Option<Texture> {
    let (width, height) = (slot_picture.width as usize, slot_picture.height as usize);
    let rgba = slot_picture.to_rgba()?;
    if width == 0 || height == 0 || rgba.len() < width * height * 4 {
        return None;
    }
    let step = width.max(height).div_ceil(SIZE).max(1);
    let (w, h) = (width.div_ceil(step), height.div_ceil(step));
    let mut data = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let red = rgba[((y * step) * width + x * step) * 4];
            let slot = usize::from(red / 4).min(slots.len() - 1);
            let [r, g, b] = slots[slot].unwrap_or(UNKNOWN);
            data.extend([r, g, b, 255]);
        }
    }
    let mut texture = super::models::plain_texture(name, UNKNOWN);
    (texture.width, texture.height, texture.data) = (w as u32, h as u32, data);
    Some(texture)
}

/// The slot of a vertex, if it says one.
pub(super) fn vertex_slot(mesh: &Mesh, vertex: u32) -> Option<usize> {
    mesh.shading.get(vertex as usize).map(|shading| usize::from(shading[1] / 4).min(7))
}

/// A mesh with only the given triangles (indices into `mesh`'s vertices).
pub(super) fn with_triangles(mesh: &Mesh, triangles: &[u32]) -> Mesh {
    let n = mesh.positions.len();
    let mut out = Mesh {
        shader: mesh.shader,
        bone_tags: mesh.bone_tags.clone(),
        bone_hashes: mesh.bone_hashes.clone(),
        ..Mesh::default()
    };
    let mut new: HashMap<u32, u32> = HashMap::new();
    fn copy<T: Copy>(to: &mut Vec<T>, from: &[T], n: usize, v: usize) {
        if from.len() == n {
            to.push(from[v]);
        }
    }
    for &i in triangles {
        let k = *new.entry(i).or_insert_with(|| {
            let v = i as usize;
            copy(&mut out.positions, &mesh.positions, n, v);
            copy(&mut out.normals, &mesh.normals, n, v);
            copy(&mut out.uvs, &mesh.uvs, n, v);
            copy(&mut out.uvs1, &mesh.uvs1, n, v);
            copy(&mut out.uvs2, &mesh.uvs2, n, v);
            copy(&mut out.uvs3, &mesh.uvs3, n, v);
            copy(&mut out.panels, &mesh.panels, n, v);
            copy(&mut out.colors, &mesh.colors, n, v);
            copy(&mut out.layer_weights, &mesh.layer_weights, n, v);
            copy(&mut out.glass, &mesh.glass, n, v);
            copy(&mut out.segments, &mesh.segments, n, v);
            copy(&mut out.layer_blend, &mesh.layer_blend, n, v);
            copy(&mut out.bone_indices, &mesh.bone_indices, n, v);
            copy(&mut out.bone_weights, &mesh.bone_weights, n, v);
            copy(&mut out.shading, &mesh.shading, n, v);
            out.positions.len() as u32 - 1
        });
        out.indices.push(k);
    }
    out
}

/// Gives the meshes of `shader` the colours of their vertices' slots: each
/// slot a copy of the shader with a plain colour, meshes split where they
/// mix slots. The textures it made are added to `made`.
fn colour_vertices(drawable: &mut Drawable, shader: u16, slots: &Slots, made: &mut Vec<Texture>) {
    let mut copies: HashMap<usize, u16> = HashMap::new();
    let mut meshes = Vec::with_capacity(drawable.meshes.len());
    for mesh in std::mem::take(&mut drawable.meshes) {
        let n = mesh.positions.len() as u32;
        let fits = mesh.shading.len() == mesh.positions.len() && mesh.indices.iter().all(|i| *i < n);
        if mesh.shader != shader || !fits {
            meshes.push(mesh);
            continue;
        }
        let mut by_slot: std::collections::BTreeMap<usize, Vec<u32>> = Default::default();
        for triangle in mesh.indices.chunks(3) {
            by_slot.entry(vertex_slot(&mesh, triangle[0]).unwrap_or(0)).or_default().extend_from_slice(triangle);
        }
        for (slot, triangles) in &by_slot {
            let copy = *copies.entry(*slot).or_insert_with(|| {
                let [r, g, b] = slots[*slot].unwrap_or(UNKNOWN);
                let name = format!("{r:02x}{g:02x}{b:02x} (material)");
                if made.iter().all(|texture| texture.name != name) {
                    made.push(super::models::plain_texture(&name, [r, g, b]));
                }
                let mut own = drawable.shaders[usize::from(shader)].clone();
                super::models::put_colours(&mut own, &name);
                drawable.shaders.push(own);
                (drawable.shaders.len() - 1) as u16
            });
            let mut part = if by_slot.len() == 1 { mesh.clone() } else { with_triangles(&mesh, triangles) };
            part.shader = copy;
            meshes.push(part);
        }
    }
    drawable.meshes = meshes;
    // What is left without a mesh is not to be taken for a shader that lacks its colours.
    if let Some((_, copy)) = copies.iter().min()
        && drawable.meshes.iter().all(|mesh| mesh.shader != shader)
    {
        drawable.shaders[usize::from(shader)] = drawable.shaders[usize::from(*copy)].clone();
    }
}

/// Paints weapon models in the colours of the set of materials `set`. The
/// textures made for them.
pub(crate) fn wear(game: &Path, set: u32, drawables: &mut [(String, Drawable)]) -> Vec<Texture> {
    let all = surfaces(game);
    let Some(slots) = all.slots(set) else { return Vec::new() };
    let catalog = crate::gta6_textures::catalog(game);
    paint_slots(&|key| catalog.texture(key), (set, slots), drawables)
}

/// Paints models in the colours of a set of materials (its name and the colours of its slots), where
/// their shaders have slots. `stored` reads a texture of the pools. The textures made for them.
pub(crate) fn paint_slots(
    stored: &dyn Fn(u64) -> Option<Texture>,
    (set, slots): (u32, &Slots),
    drawables: &mut [(String, Drawable)],
) -> Vec<Texture> {
    let mut made: Vec<Texture> = Vec::new();
    for (_, drawable) in drawables.iter_mut() {
        let count = drawable.shaders.len();
        for index in 0..count {
            let shader = &drawable.shaders[index];
            let Some((_, key)) = shader.samplers.iter().find(|(p, _)| *p == SLOT_PICTURE) else { continue };
            let name = format!("{key} {set:08x} (materials)");
            let known = made.iter().any(|texture| texture.name == name);
            let painted = known
                || u64::from_str_radix(key, 16)
                    .ok()
                    .and_then(stored)
                    .and_then(|texture| picture(&name, &texture, slots))
                    .map(|picture| made.push(picture))
                    .is_some();
            if painted {
                super::models::put_colours(&mut drawable.shaders[index], &name);
            } else {
                colour_vertices(drawable, index as u16, slots, &mut made);
            }
        }
    }
    made
}

/// Paints the weapon model at `vpath` in the colours of its materials, if
/// the weapon metadata gives it a set. The textures made for it.
pub(crate) fn wear_model(game: &Path, vpath: &str, drawables: &mut [(String, Drawable)]) -> Vec<Texture> {
    let set = super::guns::guns(game).materials(vpath);
    set.map(|set| wear(game, set, drawables)).unwrap_or_default()
}

#[cfg(test)]
mod tests;
