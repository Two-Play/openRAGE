//! Preview pictures of assets, made ahead of time from their models
//! (`openrage-gui --thumbs`, GPU studio light). OpenRAGE ships a set of them;
//! pictures the user makes later go to the cache folder and come first.

use std::path::{Path, PathBuf};

use std::collections::HashMap;

use anyhow::Result;

use rage_formats::drawable::Skeleton;
use rage_formats::math;

use super::Category;
use crate::models::LoadedModel;
use crate::render::View;

/// Width and height of a preview picture.
pub const SIZE: (u32, u32) = (256, 192);

/// The size of the rendered picture before it is cropped to the model and
/// scaled down (smooth edges).
pub const RENDER: (u32, u32) = (1024, 768);

/// Free border around the model, in picture pixels.
pub const MARGIN: u32 = 8;

/// Where a picture lies below a thumbnail folder: `gta5/vehicles/adder.webp`.
pub fn relative_path(game: &str, category: Category, name: &str) -> PathBuf {
    Path::new(game).join(category.key()).join(format!("{}.webp", name.to_ascii_lowercase()))
}

/// The folder of pictures made on this computer (after a game update).
pub fn cache_root() -> Option<PathBuf> {
    static CHECKED: std::sync::Once = std::sync::Once::new();
    let root = crate::paths::cache_dir()?.join("thumbs");
    CHECKED.call_once(|| drop_outdated(&root));
    Some(root)
}

/// How the models of a game are drawn: counted up when those of the categories look different than
/// before. The pictures in these folders are all made on this computer, and those of an older version
/// are made again.
const LOOKS: [(&str, &str, &[Category]); 3] = [
    // 2: vehicles with their signs and liveries; 3: with the extras of one vehicle, peds without a
    // second pair of legs.
    ("gta4", "3", &[Category::Vehicles, Category::Peds]),
    ("gta5", "1", &Category::ALL),
    ("gta6", "6", &Category::ALL),
];

/// The same for RDR2, whose pictures also depend on its indexes (see [`drop_outdated_rdr2`]).
/// 2: surfaces as rough as their pictures say, weapons of their materials.
/// 3: vehicles with the finishes of their slots, clear glass.
const RDR2_LOOK: &str = "3";

/// Removes the pictures that show the models as an older version drew them.
pub(super) fn drop_outdated(root: &Path) {
    for (game, look, categories) in LOOKS {
        for pictures in [root.join(game), root.join(MODDED).join(game)] {
            drop_older(&pictures, look, categories);
        }
    }
}

/// Removes the pictures of `categories` below a game's folder, unless they were made with `look`.
fn drop_older(pictures: &Path, look: &str, categories: &[Category]) {
    let mark = pictures.join("look");
    if pictures.is_dir() && std::fs::read_to_string(&mark).ok().as_deref() != Some(look) {
        for category in categories {
            let _ = std::fs::remove_dir_all(pictures.join(category.key()));
        }
        let _ = std::fs::write(mark, look);
    }
}

/// Removes RDR2's pictures of an older version, and those made with another index: which textures a model has comes
/// from there. While the indexes are not there, the pictures stay.
pub(super) fn drop_outdated_rdr2(game_dir: &Path) {
    let (Some(root), Some(stamp)) = (cache_root(), crate::rdr2::index_stamp(game_dir)) else { return };
    let look = format!("{RDR2_LOOK} {stamp}");
    for pictures in [root.join("rdr2"), root.join(MODDED).join("rdr2")] {
        // The look is noted down before the first picture: they belong to this index.
        let _ = std::fs::create_dir_all(&pictures);
        drop_older(&pictures, &look, &Category::ALL);
    }
}

/// Below the thumbnail folder: see [`modded_root`].
const MODDED: &str = "modded";

/// The folder of pictures rendered again for assets a mod changes; they are
/// shown instead of the others while the mod is there.
pub fn modded_root() -> Option<PathBuf> {
    Some(cache_root()?.join(MODDED))
}

/// The camera of a category's preview pictures: vehicles and props from the
/// front left, a little from above (they face +Y); peds (facing -Y) nearly
/// from the front; weapons (along +X) from their left side.
pub fn view(category: Category) -> View {
    match category {
        Category::Vehicles | Category::Props => View { yaw: 2.3, pitch: 0.3, zoom: 1.0 },
        Category::Peds => View { yaw: -1.25, pitch: 0.1, zoom: 1.0 },
        Category::Weapons => View { yaw: 1.57, pitch: 0.12, zoom: 1.0 },
    }
}

/// [`view`] for a model of the category: peds of GTA IV are built facing
/// either way, as the bones of their feet tell, and are seen from the front.
pub fn view_of(category: Category, skeleton: Option<&Skeleton>) -> View {
    let mut view = view(category);
    if category == Category::Peds && skeleton.is_some_and(faces_back) {
        view.yaw += std::f32::consts::PI;
    }
    view
}

/// [`view_of`] for a model: a sign or poster that shows its back to that camera is seen from
/// its other side.
pub fn view_for(category: Category, model: &LoadedModel) -> View {
    let mut view = view_of(category, model.skeleton.as_ref());
    if category == Category::Props && shows_its_back(model, [view.yaw.cos(), view.yaw.sin()]) {
        view.yaw = -view.yaw;
    } else if category == Category::Props
        && let Some(axis) = plain_side(model, [view.yaw.cos(), view.yaw.sin()])
    {
        view.yaw = if axis == 0 { std::f32::consts::PI - view.yaw } else { -view.yaw };
    }
    view
}

/// The colours a side of a model shows: their number, sum and sum of squares, by brightness and by how
/// warm they are.
#[derive(Default, Clone, Copy)]
struct Seen {
    count: f32,
    sums: [f32; 2],
    squares: [f32; 2],
}

impl Seen {
    fn add(&mut self, [r, g, b]: [f32; 3], weight: f32) {
        self.count += weight;
        for (k, value) in [(r + g + b) / 3.0, r - b].into_iter().enumerate() {
            self.sums[k] += value * weight;
            self.squares[k] += value * value * weight;
        }
    }

    /// How far its colours are apart (0 to 1).
    fn contrast(&self) -> f32 {
        let of = |k: usize| self.squares[k] / self.count - (self.sums[k] / self.count).powi(2);
        if self.count > 0.0 { of(0).max(of(1)).max(0.0).sqrt() / 255.0 } else { 0.0 }
    }
}

/// GTA VI: the axis (0: X, 1: Y) along which a flat model turns a plain side to `towards` while the other one
/// has a picture: a board whose back is as solid as its front.
fn plain_side(model: &LoadedModel, towards: [f32; 2]) -> Option<usize> {
    /// So much of the surface looks along the axis, at least.
    const FLAT: f32 = 0.5;
    /// It is at most so deep, of its width.
    const THIN: f32 = 0.35;
    /// How much more contrast a picture has than a plain side, and how much at least.
    const MORE: f32 = 1.6;
    const PICTURE: f32 = 0.08;
    let mut pictures: HashMap<&str, Option<Pixels>> = HashMap::new();
    let mut sides = [[Seen::default(); 2]; 2];
    let mut extent = [[f32::MAX, f32::MIN]; 2];
    let mut whole = 0.0;
    for (part, d) in model.shown(&model.default_visibility()) {
        for mesh in d.meshes.iter().filter(|m| m.normals.len() == m.positions.len() && m.uvs.len() == m.positions.len())
        {
            let shader = d.shaders.get(usize::from(mesh.shader));
            let name = shader.and_then(|s| s.base_texture());
            let Some(name) = name.filter(|name| rage_formats::drawable6::is_texture_name(name)) else { continue };
            let picture = pictures.entry(name).or_insert_with(|| {
                let texture = model.texture(d, name)?;
                let (w, h) = (texture.width as usize, texture.height as usize);
                texture.to_rgba().filter(|rgba| w * h > 0 && rgba.len() >= w * h * 4).map(|rgba| (w, h, rgba))
            });
            let tint = shader.and_then(|s| s.tint).map_or([255; 3], |tint| tint.colour);
            for triangle in mesh.indices.as_chunks::<3>().0 {
                let Some(corners) = triangle_of(&mesh.positions, triangle) else { continue };
                let size = size_of(&corners);
                if !size.is_finite() {
                    continue;
                }
                whole += size;
                for corner in corners.map(|corner| math::transform_point(&part.transform, corner)) {
                    for (extent, at) in extent.iter_mut().zip(corner) {
                        *extent = [extent[0].min(at), extent[1].max(at)];
                    }
                }
                let normal = math::transform_dir(&part.transform, mesh.normals[triangle[0] as usize]);
                let Some(axis) = [0, 1].into_iter().find(|axis| normal[*axis].abs() > 0.8) else { continue };
                let side = &mut sides[axis][usize::from(normal[axis] * towards[axis] < 0.0)];
                let uvs = triangle.map(|i| mesh.uvs[i as usize]);
                for colour in picture.iter().flat_map(|picture| samples(picture, &uvs)) {
                    let colour = std::array::from_fn(|k| f32::from(colour[k]) * f32::from(tint[k]) / 255.0);
                    side.add(colour, size / SAMPLES as f32);
                }
            }
        }
    }
    let share = |axis: usize| (sides[axis][0].count + sides[axis][1].count) / whole;
    let axis = usize::from(share(1) > share(0));
    let [near, far] = sides[axis].map(|side| side.contrast());
    let [deep, wide] = [axis, 1 - axis].map(|axis| extent[axis][1] - extent[axis][0]);
    let flat =
        whole > 0.0 && share(axis) > FLAT && deep < wide * THIN && sides[axis].iter().all(|side| side.count > 0.0);
    (flat && far > PICTURE && far > near * MORE).then_some(axis)
}

/// A picture: its width, height and pixels.
type Pixels = (usize, usize, Vec<u8>);

/// So many points of a triangle are looked at.
const SAMPLES: usize = 300;

/// The colours of a picture inside a triangle of texture coordinates; without what is cut out.
fn samples<'a>((w, h, rgba): &'a Pixels, uvs: &'a [[f32; 2]; 3]) -> impl Iterator<Item = [u8; 3]> + 'a {
    let (w, h) = (*w, *h);
    (0..SAMPLES).filter_map(move |i| {
        // Points spread evenly by two irrational steps; those beyond the diagonal are folded back.
        let (a, b) = ((i as f32 * 0.754_877_7).fract(), (i as f32 * 0.569_840_3).fract());
        let (a, b) = if a + b > 1.0 { (1.0 - a, 1.0 - b) } else { (a, b) };
        let at = |k: usize| uvs[0][k] + a * (uvs[1][k] - uvs[0][k]) + b * (uvs[2][k] - uvs[0][k]);
        let pixel = |v: f32, side: usize| ((v - v.floor()) * side as f32) as usize % side;
        let i = (pixel(at(1), h) * w + pixel(at(0), w)) * 4;
        let [r, g, b, a] = *rgba.get(i..i + 4)?.as_array()?;
        (a >= 77).then_some([r, g, b])
    })
}

/// Whether most of a model's surface faces away from `towards` (a direction in the plane). The
/// sides of a body cancel each other out: only what is open or flat can.
fn shows_its_back(model: &LoadedModel, towards: [f32; 2]) -> bool {
    const MOST: f32 = 0.4;
    let (mut facing, mut whole) = (0.0, 0.0);
    for (part, d) in model.shown(&model.default_visibility()) {
        for mesh in d.meshes.iter().filter(|m| m.normals.len() == m.positions.len()) {
            for triangle in model.triangles(part, mesh).as_chunks::<3>().0 {
                let Some(corners) = triangle_of(&mesh.positions, triangle) else { continue };
                let size = size_of(&corners);
                let normal = math::transform_dir(&part.transform, mesh.normals[triangle[0] as usize]);
                if size.is_finite() {
                    facing += size * (normal[0] * towards[0] + normal[1] * towards[1]);
                    whole += size;
                }
            }
        }
    }
    facing < -MOST * whole
}

fn triangle_of(positions: &[[f32; 3]], triangle: &[u32; 3]) -> Option<[[f32; 3]; 3]> {
    let [a, b, c] = triangle.map(|i| positions.get(i as usize).copied());
    Some([a?, b?, c?])
}

/// Twice the area of a triangle.
fn size_of([a, b, c]: &[[f32; 3]; 3]) -> f32 {
    let (u, v): ([f32; 3], [f32; 3]) = (std::array::from_fn(|k| b[k] - a[k]), std::array::from_fn(|k| c[k] - a[k]));
    let cross = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    cross.iter().map(|x| x * x).sum::<f32>().sqrt()
}

/// Whether a GTA IV ped faces +Y: its toes lie that way from its foot.
fn faces_back(skeleton: &Skeleton) -> bool {
    // `Char_L_Toe0` in most skeletons, `Char_L_Toe` in some.
    let toe = skeleton.find_name("Char_L_Toe0").or_else(|| skeleton.find_name("Char_L_Toe"));
    let Some((foot, toe)) = skeleton.find_name("Char_L_Foot").zip(toe) else { return false };
    let at = skeleton.world_transforms();
    at[toe][13] > at[foot][13]
}

/// Turns premultiplied RGBA (as the GPU renders) into straight RGBA.
pub fn from_premultiplied(rgba: &mut [u8]) {
    for px in rgba.as_chunks_mut::<4>().0 {
        *px = unpremultiply(*px);
    }
}

/// The smallest rectangle holding every visible pixel: x, y, width, height.
pub fn opaque_bounds(rgba: &[u8], w: u32, h: u32) -> Option<(u32, u32, u32, u32)> {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for (i, px) in rgba.as_chunks::<4>().0.iter().enumerate() {
        if px[3] > 0 {
            let (x, y) = (i as u32 % w, i as u32 / w);
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
    }
    (x0 <= x1 && y1 < h).then(|| (x0, y0, x1 - x0 + 1, y1 - y0 + 1))
}

/// Crops a picture of `from` size to what is visible and scales it into
/// the middle of a picture of `to` size, keeping its proportions.
pub fn fit(rgba: &[u8], from: (u32, u32), to: (u32, u32), margin: u32) -> Vec<u8> {
    let Some((x, y, w, h)) = opaque_bounds(rgba, from.0, from.1) else {
        return vec![0; (to.0 * to.1 * 4) as usize];
    };
    let (room_w, room_h) = (to.0.saturating_sub(2 * margin).max(1), to.1.saturating_sub(2 * margin).max(1));
    let scale = (room_w as f32 / w as f32).min(room_h as f32 / h as f32);
    let (sw, sh) = (((w as f32 * scale).round() as u32).max(1), ((h as f32 * scale).round() as u32).max(1));
    let mut crop = image::RgbaImage::new(w, h);
    for (cx, cy, px) in crop.enumerate_pixels_mut() {
        let i = (((y + cy) * from.0 + x + cx) * 4) as usize;
        *px = premultiply(&rgba[i..i + 4]);
    }
    let scaled = image::imageops::resize(&crop, sw, sh, image::imageops::FilterType::Triangle);
    let mut out = image::RgbaImage::new(to.0, to.1);
    image::imageops::replace(&mut out, &scaled, i64::from((to.0 - sw) / 2), i64::from((to.1 - sh) / 2));
    out.pixels().flat_map(|p| unpremultiply(p.0)).collect()
}

fn premultiply(p: &[u8]) -> image::Rgba<u8> {
    let a = u16::from(p[3]);
    let m = |c: u8| ((u16::from(c) * a + 127) / 255) as u8;
    image::Rgba([m(p[0]), m(p[1]), m(p[2]), p[3]])
}

fn unpremultiply(p: [u8; 4]) -> [u8; 4] {
    if p[3] == 0 {
        return [0; 4];
    }
    let a = u16::from(p[3]);
    let m = |c: u8| ((u16::from(c) * 255 + a / 2) / a).min(255) as u8;
    [m(p[0]), m(p[1]), m(p[2]), p[3]]
}

/// An RGBA picture as WebP (lossless: sharp edges, about a third smaller than PNG).
pub fn encode_webp(rgba: &[u8], w: u32, h: u32) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    image::codecs::webp::WebPEncoder::new_lossless(&mut out).encode(rgba, w, h, image::ExtendedColorType::Rgba8)?;
    Ok(out)
}

/// An RGBA picture as PNG.
pub fn encode_png(rgba: &[u8], w: u32, h: u32) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::High);
    encoder.write_header()?.write_image_data(rgba)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pictures_of_an_older_look_are_removed() {
        let root = std::env::temp_dir().join(format!("openrage-thumbs-look-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let picture = |game, category| root.join(relative_path(game, category, "mule"));
        let draw = |game, category| {
            let file = picture(game, category);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, b"webp").unwrap();
        };
        for category in [Category::Vehicles, Category::Peds, Category::Props] {
            draw("gta4", category);
            draw("rdr2", category);
        }
        drop_outdated(&root);
        assert!(!picture("gta4", Category::Vehicles).exists());
        assert!(!picture("gta4", Category::Peds).exists());
        assert!(picture("gta4", Category::Props).exists());
        assert!(picture("rdr2", Category::Vehicles).exists());
        // Those made since stay.
        draw("gta4", Category::Vehicles);
        drop_outdated(&root);
        assert!(picture("gta4", Category::Vehicles).exists());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
