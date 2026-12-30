//! The liveries of GTA VI's vehicles.
//!
//! A livery is no picture of its own but a number of stickers: a company's name, a stripe, a
//! crest, each laid on some panels of the vehicle. The metadata of the vehicle says which
//! (`crate::assets::gta6::vehicles`), and per sticker its picture, up to three colours and a layout:
//!
//! * The *panels*: numbers a vertex has in the alpha of its second colour. They are not those of
//!   the vehicle's parts; the left and right half of a body are different ones.
//! * One of the vehicle's four *UV sets*, a scale, an offset and a turn. A point is on the
//!   sticker at `(uv - 0.5 + offset) * scale + 0.5`, turned before it is scaled; a negative
//!   scale mirrors. Found by laying out the 379 stickers of six vehicles: with these numbers all
//!   of the third set's are on their panels, with no others more than a fifth.
//!
//! A picture stored for colours (sRGB) is shown as it is. In all others red, green and blue say
//! how much of the first, second and third colour there is, each over the one before.
//!
//! A sticker is shown as a mesh of its own just above the body: the triangles of its panels, cut
//! off where the picture ends.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use rage_formats::drawable::{Drawable, Mesh, Shader, param};
use rage_formats::math;
use rage_formats::texture::{Dimension, Format, Texture};
use rayon::prelude::*;

use super::Surface;
use crate::assets::paint::Paint;
use crate::gta6_textures::{Catalog, catalog, dictionary};
use crate::models::{LoadedModel, Part};

/// The name of the part with the stickers and of their textures.
const PART: &str = "livery";
/// How far above the body the first sticker is, and each one above the one before (in metres).
const ABOVE: f32 = 0.001;
const APART: f32 = 0.000_1;

/// Where a sticker goes.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Layout {
    /// The UV set, from 1 on.
    pub set: u8,
    pub scale: [f32; 2],
    pub offset: [f32; 2],
    /// Its turn in degrees.
    pub turn: f32,
    pub panels: Vec<u8>,
}

impl Layout {
    fn uvs<'a>(&self, mesh: &'a Mesh) -> &'a [[f32; 2]] {
        match self.set {
            1 => &mesh.uvs,
            2 => &mesh.uvs1,
            3 => &mesh.uvs2,
            4 => &mesh.uvs3,
            _ => &[],
        }
    }

    /// Where a point of the UV set is on the picture.
    fn place(&self, uv: [f32; 2]) -> [f32; 2] {
        let [x, y] = [0, 1].map(|k| uv[k] - 0.5 + self.offset[k]);
        let (sin, cos) = self.turn.to_radians().sin_cos();
        [(x * cos - y * sin) * self.scale[0] + 0.5, (x * sin + y * cos) * self.scale[1] + 0.5]
    }
}

/// A sticker of a livery.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Sticker {
    /// The key of its picture.
    pub picture: u64,
    /// Its colours: linear, red in the lowest byte, the highest how opaque; 0 for none.
    pub colours: [u32; 3],
    /// Those of a higher layer lie over those of a lower.
    pub layer: u8,
    pub layout: Arc<Layout>,
}

impl Sticker {
    /// Whether anything of it is seen: some only make the paint worn or dirty and have no colours.
    pub fn is_seen(&self, catalog: &Catalog) -> bool {
        let coloured = self.colours.iter().any(|c| c >> 24 != 0);
        catalog.format(self.picture).is_some_and(|format| coloured || is_colour(format))
    }

    fn texture(&self) -> String {
        let [a, b, c] = self.colours;
        format!("livery_{:016x}_{a:08x}_{b:08x}_{c:08x}", self.picture)
    }
}

/// One way the vehicle is put on the road: its stickers and the colours it can have.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Livery {
    /// The name of the preset it is from.
    pub preset: u32,
    pub name: String,
    pub stickers: Vec<Sticker>,
    pub paints: Vec<Paint>,
    pub paint: Option<usize>,
}

/// The liveries of a vehicle, the one it is shown in first.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Wardrobe {
    pub game: PathBuf,
    pub liveries: Vec<Livery>,
    /// Models that belong on the vehicle: the bone each goes on and its path.
    pub fitted: Vec<(u32, String)>,
}

/// Puts the first of the liveries on the vehicle and lets one choose the others.
pub(crate) fn offer(model: &mut LoadedModel, wardrobe: Wardrobe) {
    if wardrobe.liveries.iter().any(|l| !l.stickers.is_empty()) {
        model.drawables.push((PART.to_owned(), Drawable::default()));
        model.parts.push(Part {
            name: PART.to_owned(),
            group: String::new(),
            drawable: model.drawables.len() - 1,
            transform: math::IDENTITY,
            visible: true,
            bone: None,
        });
    }
    model.liveries.names = wardrobe.liveries.iter().map(|l| l.name.clone()).collect();
    model.liveries.stickers = Some(Arc::new(wardrobe));
    wear(model, 0);
}

/// Puts another livery on; false for the one shown and for none.
pub(crate) fn change(model: &mut LoadedModel, index: usize) -> bool {
    index != model.liveries.current && wear(model, index)
}

fn wear(model: &mut LoadedModel, index: usize) -> bool {
    let Some(wardrobe) = model.liveries.stickers.clone() else { return false };
    let Some(livery) = wardrobe.liveries.get(index) else { return false };
    model.liveries.current = index;
    model.paints.clone_from(&livery.paints);
    model.paint = livery.paint;
    if let Some(at) = model.drawables.iter().position(|(name, _)| name == PART) {
        let pictures = pictures(&wardrobe, &livery.stickers);
        let body: Vec<&Mesh> = model.drawables[..at].iter().flat_map(|(_, d)| body_of(d)).collect();
        let mut stickers = lay(&body, &livery.stickers, |s| pictures.contains_key(&s.texture()));
        stickers.skeleton.clone_from(&model.skeleton);
        model.drawables[at].1 = stickers;
        model.external.retain(|(name, _)| name != PART);
        model.external.push((PART.to_owned(), dictionary(pictures.into_values().collect())));
    }
    model.sort_materials();
    true
}

/// The meshes stickers can be on. One that wraps the whole vehicle names the panels of its windows
/// as well, but would hide them.
fn body_of(drawable: &Drawable) -> impl Iterator<Item = &Mesh> {
    let is_body = |shader: &Shader| {
        !super::is_unseen(shader.name_hash)
            && !matches!(Surface::of(shader), Some(Surface::Glass | Surface::Lens | Surface::Light))
    };
    drawable.meshes.iter().filter(move |m| drawable.shaders.get(usize::from(m.shader)).is_none_or(is_body))
}

/// The pictures of the stickers in their colours; without those that no texture pool has or
/// that show nothing.
fn pictures(wardrobe: &Wardrobe, stickers: &[Sticker]) -> HashMap<String, Texture> {
    let mut wanted: Vec<&Sticker> = Vec::new();
    for sticker in stickers {
        if !wanted.iter().any(|w| w.texture() == sticker.texture()) {
            wanted.push(sticker);
        }
    }
    if wanted.is_empty() {
        return HashMap::new();
    }
    let catalog = catalog(&wardrobe.game);
    let made = wanted.into_par_iter().filter_map(|s| Some((s.texture(), coloured(&catalog.texture(s.picture)?, s)?)));
    made.collect()
}

/// The picture of a sticker as it is seen.
fn coloured(picture: &Texture, sticker: &Sticker) -> Option<Texture> {
    let mut data = picture.to_rgba()?;
    data.truncate(picture.width as usize * picture.height as usize * 4);
    if !is_colour(picture.format) {
        colour(&mut data, sticker.colours);
    }
    // A picture without anything on it is not worth a mesh.
    data.as_chunks::<4>().0.iter().any(|p| p[3] != 0).then(|| Texture {
        name: sticker.texture(),
        width: picture.width,
        height: picture.height,
        depth: 1,
        levels: 1,
        format: Format::R8G8B8A8_UNORM,
        dimension: Dimension::Texture2D,
        usage: 0,
        data,
    })
}

/// Whether pictures of this format are colours, and not how much there is of some.
fn is_colour(format: Format) -> bool {
    matches!(
        format,
        Format::BC1_UNORM_SRGB | Format::BC3_UNORM_SRGB | Format::BC7_UNORM_SRGB | Format::R8G8B8A8_UNORM_SRGB
    )
}

/// Turns how much there is of each colour into a picture.
fn colour(data: &mut [u8], colours: [u32; 3]) {
    let colours = colours.map(|c| c.to_le_bytes().map(|b| f32::from(b) / 255.0));
    let Some(first) = colours.iter().find(|c| c[3] > 0.0) else {
        return data.as_chunks_mut::<4>().0.iter_mut().for_each(|p| *p = [0; 4]);
    };
    for pixel in data.as_chunks_mut::<4>().0 {
        // Where nothing is, the edges of what is there must not get dark.
        let (mut rgb, mut opaque) = ([first[0], first[1], first[2]], 0.0);
        for (amount, colour) in pixel.iter().zip(&colours).filter(|(amount, c)| **amount > 0 && c[3] > 0.0) {
            let over = f32::from(*amount) / 255.0 * colour[3];
            let whole = over + opaque * (1.0 - over);
            for (k, value) in rgb.iter_mut().enumerate() {
                *value = (colour[k] * over + *value * opaque * (1.0 - over)) / whole;
            }
            opaque = whole;
        }
        let [r, g, b] = rgb.map(crate::assets::paint::encoded);
        *pixel = [r, g, b, (opaque * 255.0).round() as u8];
    }
}

/// The stickers as a drawable: a shader and at most a mesh per body mesh for each that `shown` has.
fn lay(body: &[&Mesh], stickers: &[Sticker], shown: impl Fn(&Sticker) -> bool) -> Drawable {
    let mut ordered: Vec<&Sticker> = stickers.iter().filter(|s| shown(s)).collect();
    ordered.sort_by_key(|s| s.layer);
    let shader = |texture: String| Shader {
        name_hash: rage_core::hash::joaat("vehicle_decal"),
        samplers: vec![(param::DIFFUSE_TEX, texture.clone())],
        textures: vec![texture],
        ..Shader::default()
    };
    let mut drawable = Drawable::default();
    for (k, sticker) in ordered.into_iter().enumerate() {
        let above = ABOVE + APART * k as f32;
        let cut = body.par_iter().filter_map(|mesh| cut(mesh, &sticker.layout, above));
        let meshes: Vec<Mesh> = cut.map(|mesh| Mesh { shader: drawable.shaders.len() as u16, ..mesh }).collect();
        if !meshes.is_empty() {
            drawable.meshes.extend(meshes);
            drawable.shaders.push(shader(sticker.texture()));
        }
    }
    if drawable.shaders.is_empty() {
        // The material stays in the list, whichever livery is shown.
        drawable.shaders.push(shader(String::new()));
    }
    drawable
}

/// A corner of a cut triangle: where it is on the picture, and how much it has of each corner of the
/// whole triangle.
type Corner = ([f32; 2], [f32; 3]);

/// What of a body mesh a sticker covers.
fn cut(mesh: &Mesh, layout: &Layout, above: f32) -> Option<Mesh> {
    let (n, uvs) = (mesh.positions.len(), layout.uvs(mesh));
    if n == 0 || [mesh.panels.len(), uvs.len(), mesh.normals.len()] != [n; 3] {
        return None;
    }
    let mut out = Mesh { bone_tags: mesh.bone_tags.clone(), bone_hashes: mesh.bone_hashes.clone(), ..Mesh::default() };
    let mut whole: HashMap<u32, u32> = HashMap::new();
    for triangle in mesh.indices.as_chunks::<3>().0 {
        let Some(at) = on_picture(mesh, layout, uvs, triangle) else { continue };
        if at.iter().flatten().all(|v| (0.0..=1.0).contains(v)) {
            for (i, uv) in triangle.iter().zip(at) {
                let new =
                    *whole.entry(*i).or_insert_with(|| add(&mut out, mesh, [*i; 3], ([1.0, 0.0, 0.0], uv), above));
                out.indices.push(new);
            }
        } else {
            add_clipped(&mut out, mesh, *triangle, at, above);
        }
    }
    (!out.indices.is_empty()).then_some(out)
}

/// Where the corners of a triangle are on the sticker's picture; `None` when it is on another panel or
/// beside the picture.
fn on_picture(mesh: &Mesh, layout: &Layout, uvs: &[[f32; 2]], triangle: &[u32; 3]) -> Option<[[f32; 2]; 3]> {
    let on = |i: &u32| mesh.panels.get(*i as usize).is_some_and(|p| layout.panels.contains(p));
    if !triangle.iter().all(on) {
        return None;
    }
    let at = triangle.map(|i| layout.place(uvs[i as usize]));
    let outside = |k: usize| at.iter().all(|p| p[k] <= 0.0) || at.iter().all(|p| p[k] >= 1.0);
    let beside = outside(0) || outside(1) || at.iter().flatten().any(|v| !v.is_finite());
    (!beside).then_some(at)
}

/// Adds what of a triangle is within the picture; `at`: where its corners are on it.
fn add_clipped(out: &mut Mesh, mesh: &Mesh, triangle: [u32; 3], at: [[f32; 2]; 3], above: f32) {
    let corners = [0, 1, 2].map(|k| (at[k], std::array::from_fn(|j| if j == k { 1.0 } else { 0.0 })));
    let cut = within(corners.to_vec());
    let first = out.positions.len() as u32;
    for (uv, parts) in &cut {
        add(out, mesh, triangle, (*parts, *uv), above);
    }
    out.indices.extend((2..cut.len() as u32).flat_map(|k| [first, first + k - 1, first + k]));
}

/// What of a polygon is within the picture.
fn within(mut corners: Vec<Corner>) -> Vec<Corner> {
    for (axis, sign) in [(0, 1.0), (0, -1.0), (1, 1.0), (1, -1.0)] {
        // Not negative inside: from 0 on, or up to 1.
        let inside = |c: &Corner| if sign > 0.0 { c.0[axis] } else { 1.0 - c.0[axis] };
        let mut kept = Vec::with_capacity(corners.len() + 1);
        for (k, b) in corners.iter().enumerate() {
            let a = &corners[(k + corners.len() - 1) % corners.len()];
            let (from, to) = (inside(a), inside(b));
            if (from < 0.0) != (to < 0.0) {
                let t = from / (from - to);
                let mix = |a: f32, b: f32| a + (b - a) * t;
                let mut uv = [0, 1].map(|k| mix(a.0[k], b.0[k]));
                uv[axis] = uv[axis].clamp(0.0, 1.0);
                kept.push((uv, [0, 1, 2].map(|k| mix(a.1[k], b.1[k]))));
            }
            if to >= 0.0 {
                kept.push(*b);
            }
        }
        corners = kept;
    }
    corners
}

/// Adds a vertex between three of `mesh`, moved outwards; its number.
fn add(out: &mut Mesh, mesh: &Mesh, of: [u32; 3], (parts, uv): ([f32; 3], [f32; 2]), above: f32) -> u32 {
    let of = of.map(|i| i as usize);
    let mix =
        |from: &[[f32; 3]]| -> [f32; 3] { std::array::from_fn(|k| (0..3).map(|c| from[of[c]][k] * parts[c]).sum()) };
    let normal = mix(&mesh.normals);
    let length = normal.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-6);
    let normal = normal.map(|v| v / length);
    let position = mix(&mesh.positions);
    out.positions.push(std::array::from_fn(|k| position[k] + normal[k] * above));
    out.normals.push(normal);
    out.uvs.push(uv);
    // Panels are stiff: the bones of the nearest corner do.
    let nearest = (0..3).max_by(|a, b| parts[*a].total_cmp(&parts[*b])).map_or(of[0], |c| of[c]);
    if let (Some(bones), Some(weights)) = (mesh.bone_indices.get(nearest), mesh.bone_weights.get(nearest)) {
        out.bone_indices.push(*bones);
        out.bone_weights.push(*weights);
    }
    out.positions.len() as u32 - 1
}

#[cfg(test)]
mod tests;
