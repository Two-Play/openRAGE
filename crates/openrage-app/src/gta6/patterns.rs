//! GTA VI: the patterns on clothes: camouflage, flowers, stripes, checks.
//!
//! A set of materials of `pedgarmentpresets_v2.#mt` (see [`super::surfaces`]) or a material in one of its slots
//! can name a picture that repeats over the slot (`F4F6BFCC`). It lies on the second texture coordinates, which
//! are of the same size everywhere on a garment (1 is about 6 m): `79FFCE9A` says how often it repeats along each
//! (layer 0: across, 1: down), `105B83FA` where it begins and `64D0DF37` how it is turned. Which way round it is
//! turned, and whether before it is moved, the files do not say.
//!
//! Some pictures have their colours, others only say where one of three goes (`DC2F61DA`, layers 0 to 2): the
//! first where neither red nor blue is, the second where red is, the third where blue is. A flag's field and its
//! stripes, and a striped picture whose third colour is unset and which has no blue, show that order.
//! With them, 18 of the 20 clothes that also have an average colour in a kit come closer to it than in plain colours.
//! What else the sets say of a pattern (three more colours) is not used.

use std::collections::HashMap;

use rage_formats::drawable::{Drawable, param};
use rage_formats::texture::Texture;

use super::surfaces::{SLOT_PICTURE, Said, vertex_slot, with_triangles};

const PICTURE: u32 = 0xF4F6_BFCC;
const REPEATS: u32 = 0x79FF_CE9A;
const BEGINS: u32 = 0x105B_83FA;
const TURNED: u32 = 0x64D0_DF37;
const COLOURS: u32 = 0xDC2F_61DA;
/// How strong it is, it seems: most have 0.6 to 1 or do not say it.
const STRENGTH: u32 = 0xB3DD_EC4E;
/// The slot of what goes for all slots.
const ANY: u8 = 255;
/// A picture that only says where colours go has this green all over, more or less.
const GREEN: std::ops::RangeInclusive<u8> = 112..=144;

pub(super) fn is_picture(name: u32) -> bool {
    name == PICTURE
}

pub(super) fn is_number(name: u32) -> bool {
    [REPEATS, BEGINS, TURNED, STRENGTH].contains(&name)
}

pub(super) fn is_colour(name: u32) -> bool {
    name == COLOURS
}

/// What a set or a material says of patterns.
#[derive(Debug, Default)]
pub(super) struct Words {
    pub pictures: Vec<Said<u64>>,
    pub numbers: Vec<Said<f32>>,
    pub colours: Vec<Said<[u8; 4]>>,
}

/// A pattern over a slot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Pattern {
    pub picture: u64,
    pub repeats: [f32; 2],
    pub begins: [f32; 2],
    /// In radians.
    pub turned: f32,
    pub colours: [Option<[u8; 3]>; 3],
}

/// The pattern of each slot.
pub(crate) type Patterns = [Option<Pattern>; 8];

/// The patterns of a set's slots: as the set says it, else as the slot's material does.
pub(super) fn of_slots<'a>(own: &Words, materials: impl Iterator<Item = Option<&'a Words>>) -> Patterns {
    fn find<T: Copy>(all: &[Said<T>], name: u32, layer: Option<u8>, slot: u8) -> Option<T> {
        let of = |slot| all.iter().find(|s| s.name == name && s.slot == slot && layer.is_none_or(|l| s.layer == l));
        of(slot).or_else(|| of(ANY)).map(|said| said.value)
    }
    let mut patterns = [None; 8];
    for (i, material) in materials.take(8).enumerate() {
        let slot = i as u8;
        let number = |name, layer| {
            let of = |words: &Words| find(&words.numbers, name, layer, slot).filter(|n| n.is_finite());
            of(own).or_else(|| of(material?))
        };
        let colour = |layer| {
            let of = |words: &Words| find(&words.colours, COLOURS, Some(layer), slot);
            of(own).or_else(|| of(material?)).map(|[r, g, b, _]| [r, g, b])
        };
        let picture = find(&own.pictures, PICTURE, None, slot)
            .or_else(|| find(&material?.pictures, PICTURE, None, slot))
            .filter(|key| *key != 0);
        // Taken for one that is not there. That it is mixed with the colour below is not sure enough to do so.
        if number(STRENGTH, None) == Some(0.0) {
            continue;
        }
        // Without its size there is no telling what it looks like.
        let (Some(picture), Some(across), Some(down)) = (picture, number(REPEATS, Some(0)), number(REPEATS, Some(1)))
        else {
            continue;
        };
        patterns[i] = Some(Pattern {
            picture,
            repeats: [across, down],
            begins: [0, 1].map(|layer| number(BEGINS, Some(layer)).unwrap_or(0.0)),
            turned: number(TURNED, None).unwrap_or(0.0),
            colours: [0, 1, 2].map(colour),
        });
    }
    patterns
}

impl Pattern {
    fn place(&self, [u, v]: [f32; 2]) -> [f32; 2] {
        let (sin, cos) = self.turned.sin_cos();
        let [u, v] = [u * self.repeats[0], v * self.repeats[1]];
        [u * cos - v * sin + self.begins[0], u * sin + v * cos + self.begins[1]]
    }

    fn name(&self) -> String {
        let mut name = format!("{:016x}", self.picture);
        for [r, g, b] in self.colours.iter().flatten() {
            name += &format!(" {r:02x}{g:02x}{b:02x}");
        }
        name + " (pattern)"
    }

    /// Its picture in its colours, named `name`; none if it shows nothing or lacks the colours it needs.
    fn coloured(&self, name: &str, stored: &Texture) -> Option<Texture> {
        let mut rgba = stored.to_rgba()?;
        rgba.truncate(stored.width as usize * stored.height as usize * 4);
        let pixels = rgba.as_chunks_mut::<4>().0;
        let seen = pixels.iter().filter(|p| p[3] >= 128).count();
        if seen == 0 {
            return None;
        }
        let places = pixels.iter().filter(|p| p[3] >= 128 && GREEN.contains(&p[1])).count();
        if places * 20 >= seen * 19 {
            let [first, second, third] = self.colours;
            let needs = |channel: usize| pixels.iter().any(|p| p[3] >= 128 && p[channel] >= 128);
            let first = first?;
            let second = if needs(0) { second? } else { first };
            let third = if needs(2) { third? } else { first };
            for p in pixels {
                let mix = |a: u8, b: u8, by: u8| (f32::from(b) - f32::from(a)) * f32::from(by) / 255.0 + f32::from(a);
                let of = |k: usize| mix(mix(first[k], second[k], p[0]).round() as u8, third[k], p[2]).round() as u8;
                [p[0], p[1], p[2]] = [of(0), of(1), of(2)];
            }
        }
        let mut texture = super::models::plain_texture(name, [0; 3]);
        (texture.width, texture.height, texture.data) = (stored.width, stored.height, rgba);
        Some(texture)
    }
}

/// Lays the patterns of a set over models whose slots have their colours. `stored` reads a texture of the pools.
/// The textures made for them.
pub(super) fn lay(
    stored: &dyn Fn(u64) -> Option<Texture>,
    patterns: &Patterns,
    drawables: &mut [(String, Drawable)],
) -> Vec<Texture> {
    let mut made: Vec<Texture> = Vec::new();
    let names = patterns.map(|pattern| {
        let pattern = pattern?;
        let name = pattern.name();
        if made.iter().all(|texture| texture.name != name) {
            made.push(pattern.coloured(&name, &stored(pattern.picture)?)?);
        }
        Some((pattern, name))
    });
    for (_, drawable) in drawables.iter_mut().filter(|_| !made.is_empty()) {
        let mut copies: HashMap<(u16, &str), u16> = HashMap::new();
        for mesh in std::mem::take(&mut drawable.meshes) {
            let n = mesh.positions.len();
            let shader = drawable.shaders.get(usize::from(mesh.shader));
            let has_slots = shader.is_some_and(|shader| shader.sampler(SLOT_PICTURE).is_some());
            let fits =
                mesh.shading.len() == n && mesh.uvs1.len() == n && mesh.indices.iter().all(|i| (*i as usize) < n);
            if !has_slots || !fits {
                drawable.meshes.push(mesh);
                continue;
            }
            let mut by_slot: std::collections::BTreeMap<Option<usize>, Vec<u32>> = Default::default();
            for triangle in mesh.indices.as_chunks::<3>().0 {
                let slot = vertex_slot(&mesh, triangle[0]).filter(|slot| names[*slot].is_some());
                by_slot.entry(slot).or_default().extend_from_slice(triangle);
            }
            for (slot, triangles) in by_slot {
                let mut part = with_triangles(&mesh, &triangles);
                if let Some((pattern, name)) = slot.and_then(|slot| names[slot].as_ref()) {
                    part.uvs1.iter_mut().for_each(|uv| *uv = pattern.place(*uv));
                    part.shader = *copies.entry((mesh.shader, name)).or_insert_with(|| {
                        let mut own = drawable.shaders[usize::from(mesh.shader)].clone();
                        // Some have the weave of the cloth there.
                        own.samplers.retain(|(parameter, _)| *parameter != param::DIFFUSE_TEX2);
                        own.samplers.push((param::DIFFUSE_TEX2, name.clone()));
                        own.textures.push(name.clone());
                        drawable.shaders.push(own);
                        (drawable.shaders.len() - 1) as u16
                    });
                }
                drawable.meshes.push(part);
            }
        }
    }
    made
}

#[cfg(test)]
mod tests {
    use super::*;
    use rage_formats::drawable::{Mesh, Shader};

    fn said<T>(name: u32, layer: u8, slot: u8, value: T) -> Said<T> {
        Said { name, layer, slot, value }
    }

    fn words(slot: u8, picture: u64, repeats: f32) -> Words {
        Words {
            pictures: vec![said(PICTURE, 255, slot, picture)],
            numbers: vec![said(REPEATS, 0, slot, repeats), said(REPEATS, 1, slot, repeats)],
            colours: vec![said(COLOURS, 0, slot, [9, 8, 7, 255])],
        }
    }

    fn pattern(colours: [Option<[u8; 3]>; 3]) -> Pattern {
        Pattern { picture: 5, repeats: [2.0, 4.0], begins: [0.5, 0.0], turned: 0.0, colours }
    }

    fn texture(pixels: &[[u8; 4]]) -> Texture {
        let mut texture = super::super::models::plain_texture("stored", [0; 3]);
        (texture.width, texture.height, texture.data) = (pixels.len() as u32, 1, pixels.concat());
        texture
    }

    #[test]
    fn a_set_has_its_say_before_the_material_of_the_slot() {
        let material = words(ANY, 7, 30.0);
        let patterns = of_slots(&words(1, 5, 20.0), [Some(&material), Some(&material), None].into_iter());
        let [first, second, third, ..] = patterns.map(|p| p.map(|p| (p.picture, p.repeats, p.colours[0])));
        assert_eq!(first, Some((7, [30.0; 2], Some([9, 8, 7]))));
        assert_eq!(second, Some((5, [20.0; 2], Some([9, 8, 7]))));
        assert_eq!(third, None);
        let unsized_one = Words { numbers: Vec::new(), ..words(0, 5, 1.0) };
        assert_eq!(of_slots(&unsized_one, [None].into_iter()), [None; 8]);
        // A strength of 0 takes away that of the material.
        let without = Words { numbers: vec![said(STRENGTH, 255, 0, 0.0)], ..Words::default() };
        assert_eq!(of_slots(&without, [Some(&material)].into_iter()), [None; 8]);
    }

    #[test]
    fn a_picture_of_places_gets_its_three_colours_and_another_keeps_its_own() {
        let three = pattern([Some([10; 3]), Some([20; 3]), Some([30; 3])]);
        let places = [[0, 128, 0, 255], [255, 128, 0, 255], [0, 128, 255, 255], [0, 0, 0, 0]];
        let data = three.coloured("p", &texture(&places)).unwrap().data;
        assert_eq!(data.as_chunks::<4>().0[..3], [[10, 10, 10, 255], [20, 20, 20, 255], [30, 30, 30, 255]]);
        assert_eq!(data[15], 0);
        let own = [[200, 10, 10, 255], [10, 200, 10, 255]];
        assert_eq!(three.coloured("p", &texture(&own)).unwrap().data, own.concat());
        let one = pattern([Some([10; 3]), None, None]);
        assert!(one.coloured("p", &texture(&places)).is_none());
        assert!(one.coloured("p", &texture(&places[..1])).is_some());
        assert!(three.coloured("p", &texture(&[[255; 4], [255, 255, 255, 0]][1..])).is_none());
    }

    #[test]
    fn a_pattern_lies_over_its_slot_only() {
        let mesh = Mesh {
            positions: vec![[0.0; 3]; 6],
            uvs1: vec![[1.0, 0.25]; 6],
            shading: [[0, 2, 0, 0], [0, 6, 0, 0]].into_iter().flat_map(|c| [c; 3]).collect(),
            indices: (0..6).collect(),
            ..Mesh::default()
        };
        let shader = Shader { samplers: vec![(SLOT_PICTURE, "slots".into())], ..Shader::default() };
        let drawable = Drawable { meshes: vec![mesh], shaders: vec![shader], ..Drawable::default() };
        let mut drawables = [("shirt".to_owned(), drawable)];
        let mut patterns: Patterns = [None; 8];
        patterns[1] = Some(pattern([None; 3]));
        let made = lay(&|key| (key == 5).then(|| texture(&[[200, 10, 10, 255]])), &patterns, &mut drawables);
        let [(_, drawable)] = &drawables;
        assert_eq!(
            drawable.meshes.iter().map(|m| (m.shader, m.uvs1[0])).collect::<Vec<_>>(),
            [(0, [1.0, 0.25]), (1, [2.5, 1.0])]
        );
        assert_eq!(drawable.shaders[0].overlay_texture(), None);
        assert_eq!(drawable.shaders[1].overlay_texture(), Some(made[0].name.as_str()));
    }
}
