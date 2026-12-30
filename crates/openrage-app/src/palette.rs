//! RDR2 palette shaders: the colours of a model come from a palette. The blue of a vertex colour (as a
//! byte) says which of them.
//!
//! Two kinds:
//!
//! - Vehicles ([`coats`]: `standard_vehicle_2lyr`, … with `vehTintPaletteTex`, `generic_wagon_palette`): the
//!   palette has one row per colour (named in `carcols.ymt`), its columns run from dark to light. In place of
//!   a colour texture there is a control map. A vehicle's variation (`carvariations.ymt`) gives each slot the
//!   row of its paint and of what is worn: the control map's green picks the column of the paint, its red that of the
//!   worn colour, its blue (scratches) how much of the latter shows. The slot also names what the two are made of
//!   (a list in `carcols.ymt`): the picture of the surface only says where between that one's two ends it is.
//! - All else ([`tint`]: props, buildings, weapons with `TintPaletteTex`, e.g. `w_repeater_cloth_strap01_pal`,
//!   256 × tints): column = slot, row = tint (0 here). The colour texture is multiplied with the palette's
//!   colour, which changes from vertex to vertex; where the shader says so, only as much as the alpha of its
//!   second material texture does.
//!
//! `Generic_skinned_pal`, which vehicles and others bind as `TintPaletteTex`, is a debug palette and not used here.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use rage_formats::drawable::{Drawable, Mesh, Origin, Shader, param};
use rage_formats::texture::{Format, Texture};
use rage_formats::ytd::TextureDictionary;

pub(crate) mod coats;
mod tint;
mod variations;
mod weapon;
pub use coats::Coats;
pub use variations::{Coat, Finish, Livery, Variations, Vehicle, VehicleSlot};
pub use variations::{carvariations, finishes, parse_carvariations, parse_finishes};

/// The game's debug palette.
const DEBUG_PALETTE: &str = "generic_skinned_pal";

/// One RGBA pixel of a palette, columns interpolated (`x` in pixels).
pub(crate) fn palette_at(palette: &[u8], width: usize, height: usize, row: usize, x: f32) -> [f32; 3] {
    let row = row.min(height.saturating_sub(1));
    let x = x.clamp(0.0, width.saturating_sub(1) as f32);
    let (x0, t) = (x.floor() as usize, x.fract());
    let x1 = (x0 + 1).min(width - 1);
    let px = |x: usize, c: usize| palette.get((row * width + x) * 4 + c).copied().unwrap_or(0) as f32;
    [0, 1, 2].map(|c| px(x0, c) * (1.0 - t) + px(x1, c) * t)
}

/// Colours a vehicle's control map (RGBA) with a slot's palette rows: green picks the column of the paint, red
/// that of the worn colour, blue how much of the latter shows.
pub fn bake_vehicle(control: &[u8], palette: &[u8], width: usize, height: usize, slot: VehicleSlot) -> Vec<u8> {
    if width == 0 || height == 0 {
        return control.to_vec();
    }
    // Each value of a channel is a colour of its own: looked up once.
    let ramp = |row: u8| -> Vec<[f32; 3]> {
        let at = |v: usize| palette_at(palette, width, height, usize::from(row), v as f32 / 255.0 * (width - 1) as f32);
        (0..256).map(at).collect()
    };
    let (paint, worn) = (ramp(slot.paint), ramp(slot.worn));
    let mut out = Vec::with_capacity(control.len());
    for [r, g, b, a] in control.as_chunks::<4>().0 {
        let (paint, worn, t) = (paint[usize::from(*g)], worn[usize::from(*r)], f32::from(*b) / 255.0);
        out.extend([0, 1, 2].map(|c| (paint[c] * (1.0 - t) + worn[c] * t).round().clamp(0.0, 255.0) as u8));
        out.push(*a);
    }
    out
}

/// What a vehicle's slot is made of, pixel by pixel, from the pictures of its paint and of its worn part (RGBA, with
/// their width): red says how much of a metal it is and green how rough between the two ends of their finish; the light
/// in the hollows (blue) and alpha stay. `control` is the control map, whose blue says how much of the worn part shows.
pub fn bake_finish(paint: (&[u8], usize), worn: (&[u8], usize), control: (&[u8], usize), of: [Finish; 2]) -> Vec<u8> {
    let size = |(pixels, width): (&[u8], usize)| (width.max(1), pixels.len() / 4 / width.max(1));
    let (width, height) = size(paint);
    // The pixel of another picture at the same place.
    let at = |picture: (&[u8], usize), x: usize, y: usize| -> [f32; 4] {
        let (w, h) = size(picture);
        let start = (y * h / height * w + x * w / width) * 4;
        [0, 1, 2, 3].map(|c| f32::from(picture.0.get(start + c).copied().unwrap_or(0)) / 255.0)
    };
    let mix = |a: f32, b: f32, t: f32| a * (1.0 - t) + b * t;
    let made =
        |[r, g, b, _]: [f32; 4], of: Finish| [mix(of.metal[0], of.metal[1], r), mix(of.rough[0], of.rough[1], g), b];
    let mut out = Vec::with_capacity(paint.0.len());
    for y in 0..height {
        for x in 0..width {
            let own = at(paint, x, y);
            let (painted, bare) = (made(own, of[0]), made(at(worn, x, y), of[1]));
            let shows = at(control, x, y)[2];
            out.extend([0, 1, 2].map(|c| (mix(painted[c], bare[c], shows) * 255.0).round() as u8));
            out.push((own[3] * 255.0).round() as u8);
        }
    }
    out
}

/// A dictionary of textures made here (not read from a file).
pub(crate) fn dictionary(textures: Vec<Texture>) -> TextureDictionary {
    TextureDictionary {
        textures,
        errors: Vec::new(),
        layout: rage_formats::ytd::Layout::Rdr2,
        version: 0,
        root: Vec::new(),
        stored: Vec::new(),
    }
}

/// A texture by name: from the drawable's own dictionary, else from the external ones.
pub(crate) fn find_texture<'a>(
    own: Option<&'a TextureDictionary>,
    external: &'a [(String, TextureDictionary)],
    name: &str,
) -> Option<&'a Texture> {
    let find = |t: &'a TextureDictionary| t.textures.iter().find(|x| x.name.eq_ignore_ascii_case(name));
    own.and_then(find).or_else(|| external.iter().find_map(|(_, t)| find(t)))
}

/// A picture made here (RGBA).
pub(crate) fn picture(name: String, like: &Texture, data: Vec<u8>) -> Texture {
    Texture {
        name,
        width: like.width.max(1),
        height: like.height.max(1),
        depth: 1,
        levels: 1,
        format: Format::R8G8B8A8_UNORM,
        dimension: like.dimension,
        usage: like.usage,
        data,
    }
}

/// A mesh with only the given triangles (indices into `mesh`'s vertices).
pub(crate) fn submesh(mesh: &Mesh, indices: &[u32]) -> Mesh {
    let n = mesh.positions.len();
    let mut out = Mesh { shader: mesh.shader, bone_tags: mesh.bone_tags.clone(), ..Default::default() };
    let mut map: HashMap<u32, u32> = HashMap::new();
    for &i in indices {
        let k = *map.entry(i).or_insert_with(|| {
            let v = i as usize;
            fn copy<T: Copy>(dst: &mut Vec<T>, src: &[T], n: usize, v: usize) {
                if src.len() == n
                    && let Some(x) = src.get(v)
                {
                    dst.push(*x);
                }
            }
            copy(&mut out.positions, &mesh.positions, n, v);
            copy(&mut out.normals, &mesh.normals, n, v);
            copy(&mut out.uvs, &mesh.uvs, n, v);
            copy(&mut out.uvs1, &mesh.uvs1, n, v);
            copy(&mut out.uvs2, &mesh.uvs2, n, v);
            copy(&mut out.shading, &mesh.shading, n, v);
            copy(&mut out.tints, &mesh.tints, n, v);
            copy(&mut out.colors, &mesh.colors, n, v);
            copy(&mut out.bone_indices, &mesh.bone_indices, n, v);
            copy(&mut out.bone_weights, &mesh.bone_weights, n, v);
            out.positions.len() as u32 - 1
        });
        out.indices.push(k);
    }
    out
}

/// Has the shaders, and the copies made of them, say which of the file they are.
pub(crate) fn keep_numbers(d: &mut Drawable) {
    for (i, s) in d.shaders.iter_mut().enumerate() {
        s.origin.get_or_insert_with(|| Origin { number: i as u16, slots: Vec::new() });
    }
}

/// The palette slot of a vertex.
fn slot_of(mesh: &Mesh, v: u32) -> u8 {
    mesh.colors.get(v as usize).map_or(0, slot_in)
}

/// The palette slot a vertex colour stands for (its blue as a byte).
pub(crate) fn slot_in(colour: &[f32; 4]) -> u8 {
    (colour[2] * 255.0).round().clamp(0.0, 255.0) as u8
}

/// Colours the palette shaders of `drawables`: vehicles' in their first coat, for which `vehicles`, `finishes` and what
/// `open` gives (the dictionary of a livery by its name) are asked, others' in the first row of their palettes. `model`
/// names the vehicle. Pictures made for it are added to `external`. The coats, if a vehicle has any.
pub fn apply(
    (vehicles, finishes): (&Variations, &Arc<Vec<Finish>>),
    model: &str,
    drawables: &mut [(String, Drawable)],
    external: &mut Vec<(String, TextureDictionary)>,
    open: coats::Open,
) -> Option<Coats> {
    tint::apply(drawables, external);
    weapon::apply(drawables, external);
    coats::apply(variations::vehicle(vehicles, model), Arc::clone(finishes), drawables, external, open)
}

/// Removes the shaders `replaced` that no mesh uses any more, so exports carry no unused materials.
fn drop_replaced(d: &mut Drawable, replaced: &[bool]) {
    let used = |i: usize| d.meshes.iter().any(|m| m.shader as usize == i);
    let keep: Vec<bool> = (0..d.shaders.len()).map(|i| !replaced.get(i).is_some_and(|r| *r) || used(i)).collect();
    if keep.iter().all(|k| *k) {
        return;
    }
    let mut new_index = Vec::with_capacity(keep.len());
    let mut next = 0u16;
    for &k in &keep {
        new_index.push(next);
        next += u16::from(k);
    }
    for m in &mut d.meshes {
        m.shader = new_index.get(m.shader as usize).copied().unwrap_or(m.shader);
    }
    let mut k = keep.iter();
    d.shaders.retain(|_| *k.next().unwrap_or(&true));
}

#[cfg(test)]
mod behaviour;
