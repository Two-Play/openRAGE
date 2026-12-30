//! What the weapons of Red Dead Redemption 2 are made of. Their models have only grey pictures of their metal, whose
//! blue says where it is worn: the weapon's definition names a material for each section of the gun (its frame, its
//! grip, its barrel, …) and the row of a palette for its wood. A vertex says which section it belongs to. The
//! materials are listed in a file of their own, with their colour, roughness and metal and how much wear changes each.

use std::collections::HashMap;

use rage_core::hash::joaat;
use rage_formats::drawable::{Drawable, Mesh, param};
use rage_formats::texture::Texture;
use rage_formats::ytd::TextureDictionary;
use roxmltree::Node as Xml;

use super::files::File;
use crate::assets::gta6::{child, child_hash, items_of, list, value_hash};
use crate::palette::{dictionary, find_texture, keep_numbers, palette_at, picture, submesh};

/// The list of materials, as the ends of its paths: the base game's and the update's, which comes later.
pub(crate) const MATERIALS: [&str; 2] = ["/hash/bd766a89.ymt", "/hash/248608eb.ymt"];

/// Whether the file at this lower-case path may define weapons that came later: those files are among hundreds of others
/// that only a hash is known of.
pub(crate) fn may_have_looks(path: &str) -> bool {
    let mut parts = path.split('/');
    let folders = [parts.next(), parts.next()];
    folders[0].is_some_and(|archive| archive.ends_with(".rpf"))
        && folders[1] == Some("hash")
        && parts.next().is_some_and(|file| file.ends_with(".ymt"))
        && parts.next().is_none()
}

/// Whether it does: such a file (a PSO) names the type of a look.
pub(crate) fn has_looks(file: &File) -> bool {
    let kind = LOOKS.to_be_bytes();
    may_have_looks(&file.path.to_ascii_lowercase())
        && file.read().is_some_and(|data| data.windows(kind.len()).any(|bytes| bytes == kind))
}

/// In a weapon's definition: its look; in the list of looks: their type, and the row of a section's palette.
const LOOK: &str = "hash_E43C5504";
const LOOKS: u32 = 0x43A7_C8EC;
const ROW: &str = "hash_593B09B0";

/// The sections in the order of the numbers the vertices have.
const SECTIONS: [u32; 17] = [
    0xC82F_DC94,
    0x2001_C666,
    0x9057_B5AA,
    0x3EBE_1BCA,
    0x92A3_E8C4,
    0xFB1B_5CFA,
    0x6B4F_6DC8,
    0x44A1_C9D4,
    0x4733_E4F4,
    0x76E4_21A5,
    0x6013_135A,
    0x3996_B941,
    0x4611_D237,
    0x53E2_EDD9,
    0xBD23_8C93,
    0xA59E_F1F2,
    0xF571_B59D,
];

/// How much wear changes a value, by the grey of the picture of wear: from the middle on it is raised, below lowered.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Wear {
    raised: f32,
    lowered: f32,
    /// The picture counts the other way round.
    inverted: bool,
}

/// A material of the list.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Material {
    /// Its colour (sRGB, 0 to 1); without one, that of the picture or the palette shows.
    colour: Option<[f32; 3]>,
    roughness: f32,
    metal: f32,
    cloth: f32,
    worn_colour: Wear,
    worn_roughness: Wear,
    worn_metal: Wear,
}

/// What a section is made of: the material (its hash, 0 for the pictures' own) and the row of the palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Section {
    number: u8,
    material: u32,
    row: Option<u8>,
}

/// The materials, the looks that say where they are used, and which look a weapon has.
#[derive(Default)]
pub(crate) struct Looks {
    materials: HashMap<u32, Material>,
    looks: HashMap<u32, Vec<Section>>,
    of_weapon: HashMap<u32, u32>,
}

impl Looks {
    pub fn add_materials(&mut self, xml: &str) {
        let Ok(doc) = roxmltree::Document::parse(xml) else { return };
        for item in list(doc.root_element(), "SurfaceDefinitions") {
            let Some(name) = child(item, "Name").and_then(|n| n.text()) else { continue };
            self.materials.insert(joaat(&name.trim().to_ascii_lowercase()), material(item));
        }
    }

    /// The looks of a file with weapons' definitions, and those of `weapons`.
    pub fn add_looks<'a, 'i: 'a>(
        &mut self,
        doc: &'a roxmltree::Document<'i>,
        weapons: impl Iterator<Item = Xml<'a, 'i>>,
    ) {
        for item in items_of(doc, LOOKS) {
            if let Some(name) = child_hash(item, "Name") {
                self.looks.insert(name, list(item, "components").into_iter().filter_map(section).collect());
            }
        }
        for weapon in weapons {
            if let (Some(name), Some(look)) = (child_hash(weapon, "Name"), child_hash(weapon, LOOK)) {
                self.of_weapon.insert(name, look);
            }
        }
    }

    pub fn of(&self, weapon: u32) -> Option<&[Section]> {
        self.looks.get(self.of_weapon.get(&weapon)?).map(Vec::as_slice).filter(|sections| !sections.is_empty())
    }
}

fn section(item: Xml) -> Option<Section> {
    let id = child_hash(item, "id")?;
    let row = child(item, ROW).and_then(|n| n.attribute("value")).and_then(|v| v.parse().ok());
    Some(Section {
        number: SECTIONS.iter().position(|s| *s == id)? as u8,
        material: child(item, "material").and_then(|n| n.text()).map_or(0, |t| value_hash(t.trim())),
        row: row.filter(|row| *row != 255),
    })
}

fn material(item: Xml) -> Material {
    let number = |name: &str| -> f32 {
        let value = child(item, name).and_then(|n| n.attribute("value")).unwrap_or_default();
        value
            .strip_prefix("0x")
            .map_or_else(|| value.parse().unwrap_or(0.0), |hex| u32::from_str_radix(hex, 16).unwrap_or(0) as f32)
    };
    let uses_wear = number("UseMatMods") > 0.0;
    let wear = |of: &str| Wear {
        raised: if uses_wear { number(&format!("{of}ModScreen")) } else { 0.0 },
        lowered: if uses_wear { number(&format!("{of}ModMultiply")) } else { 0.0 },
        inverted: number(&format!("Invert{of}Mods")) > 0.0,
    };
    let colour = child(item, "AlbedoMetalRGB").and_then(|n| {
        let part = |name| n.attribute(name)?.parse().ok();
        Some([part("x")?, part("y")?, part("z")?])
    });
    Material {
        colour,
        roughness: number("Roughness"),
        metal: number("Metalness"),
        cloth: number("Sheen"),
        worn_colour: wear("Albedo"),
        worn_roughness: wear("Roughness"),
        worn_metal: wear("Metalness"),
    }
}

impl Wear {
    /// How far the picture's grey is from the middle (-1 to 1), and how much that counts.
    fn at(&self, grey: f32) -> (f32, f32) {
        let away = (if self.inverted { 1.0 - grey } else { grey }) * 2.0 - 1.0;
        (away, if away < 0.0 { self.lowered } else { self.raised }.clamp(0.0, 1.0))
    }

    /// `value` (0 to 1) changed by the wear, as the game's shader does it.
    fn on(&self, value: f32, grey: f32) -> f32 {
        let (away, amount) = self.at(grey);
        let worn = if away < 0.0 { value * (1.0 + away) } else { 1.0 - (1.0 - away) * (1.0 - value) };
        value + (worn - value) * amount
    }

    /// The same for a colour (linear), of which only the brightness changes.
    fn on_colour(&self, colour: [f32; 3], grey: f32) -> [f32; 3] {
        let bright = colour[0] * 0.3 + colour[1] * 0.59 + colour[2] * 0.11;
        if bright <= 0.0 {
            return colour;
        }
        let by = self.on(bright, grey) / bright;
        colour.map(|c| c * by)
    }
}

fn linear(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

fn byte_of_linear(v: f32) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let v = if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
    (v * 255.0).round() as u8
}

fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// A decoded picture.
struct Pixels {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

impl Pixels {
    fn of(texture: &Texture) -> Option<Self> {
        let (width, height) = (texture.width.max(1) as usize, texture.height.max(1) as usize);
        let rgba = texture.to_rgba()?;
        (rgba.len() >= width * height * 4).then_some(Self { width, height, rgba })
    }

    /// The pixel at the place that `x`, `y` have in a picture of `width` × `height`.
    fn at(&self, x: usize, y: usize, (width, height): (usize, usize)) -> [u8; 4] {
        let at = (y * self.height / height * self.width + x * self.width / width) * 4;
        [0, 1, 2, 3].map(|c| self.rgba[at + c])
    }
}

/// The pictures a section is made from.
struct Sources {
    colour: Pixels,
    /// Metal, roughness, light in hollows, how little it is cloth.
    surface: Option<Pixels>,
    /// The blue is the wear.
    wear: Option<Pixels>,
    palette: Option<Pixels>,
}

/// The pictures of a section's colour and of its surface, as large as the finest of its sources.
fn bake(from: &Sources, material: &Material, row: Option<u8>) -> ((usize, usize), Vec<u8>, Vec<u8>) {
    let all = [Some(&from.colour), from.surface.as_ref(), from.wear.as_ref()];
    let size = all.into_iter().flatten().map(|p| (p.width, p.height)).max_by_key(|(w, h)| w * h).unwrap_or((1, 1));
    let (width, height) = size;
    let mut colours = Vec::with_capacity(width * height * 4);
    let mut surfaces = Vec::with_capacity(width * height * 4);
    let plain = material.colour.map(|c| c.map(linear));
    // Each shade of green is a colour of its own: looked up once.
    let shades: Option<Vec<[f32; 3]>> = from.palette.as_ref().zip(row).filter(|_| plain.is_none()).map(|(p, row)| {
        let at = |v: usize| {
            let x = (v as f32 / 255.0 * p.width as f32 - 0.5).max(0.0);
            palette_at(&p.rgba, p.width, p.height, usize::from(row), x).map(|c| linear(c / 255.0))
        };
        (0..256).map(at).collect()
    });
    for y in 0..height {
        for x in 0..width {
            let own = from.colour.at(x, y, size);
            let grey = from.wear.as_ref().map_or(0.5, |p| f32::from(p.at(x, y, size)[2]) / 255.0);
            let colour = match (&plain, &shades) {
                (Some(plain), _) => *plain,
                (None, Some(shades)) => shades[usize::from(own[1])],
                _ => [own[0], own[1], own[2]].map(|c| linear(f32::from(c) / 255.0)),
            };
            colours.extend(material.worn_colour.on_colour(colour, grey).map(byte_of_linear));
            colours.push(255);
            let hollow = from.surface.as_ref().map_or(255, |p| p.at(x, y, size)[2]);
            surfaces.push(byte(material.worn_metal.on(material.metal, grey)));
            surfaces.push(byte(material.worn_roughness.on(material.roughness, grey)));
            surfaces.push(hollow);
            surfaces.push(byte(1.0 - material.cloth));
        }
    }
    (size, colours, surfaces)
}

/// The section a triangle is of: the green of its first vertex.
fn section_of(mesh: &Mesh, triangle: &[u32]) -> u8 {
    let colour = triangle.first().and_then(|v| mesh.colors.get(*v as usize));
    colour.map_or(0, |c| (c[1] * 255.0).round().clamp(0.0, 255.0) as u8)
}

/// Gives the sections of a weapon and its parts the colours and surfaces of their materials. What none is named for
/// keeps the pictures of the model.
pub(crate) fn dress(
    looks: &Looks,
    sections: &[Section],
    drawables: &mut [(String, Drawable)],
    external: &mut Vec<(String, TextureDictionary)>,
) {
    let mut made: Vec<Texture> = Vec::new();
    for (_, d) in drawables {
        if !d.shaders.iter().any(|s| s.sampler(param::WEAR_TEX).is_some()) {
            continue;
        }
        keep_numbers(d);
        // The shader made for each shader and section.
        let mut dressed: HashMap<(u16, u8), u16> = HashMap::new();
        let mut meshes = Vec::with_capacity(d.meshes.len());
        for mesh in std::mem::take(&mut d.meshes) {
            let mut by_section: Vec<(u8, Vec<u32>)> = Vec::new();
            for triangle in mesh.indices.as_chunks::<3>().0 {
                let number = section_of(&mesh, triangle);
                match by_section.iter_mut().find(|(n, _)| *n == number) {
                    Some((_, indices)) => indices.extend_from_slice(triangle),
                    None => by_section.push((number, triangle.to_vec())),
                }
            }
            for (number, indices) in by_section {
                let mut part = submesh(&mesh, &indices);
                if let Some(section) = sections.iter().find(|s| s.number == number) {
                    let known = dressed.get(&(mesh.shader, number)).copied();
                    let shader = known.or_else(|| {
                        let shader = dress_shader(looks, *section, d, mesh.shader, external, &mut made)?;
                        dressed.insert((mesh.shader, number), shader);
                        Some(shader)
                    });
                    part.shader = shader.unwrap_or(mesh.shader);
                }
                meshes.push(part);
            }
        }
        d.meshes = meshes;
    }
    if !made.is_empty() {
        external.push(("weapon materials (baked)".to_owned(), dictionary(made)));
    }
}

/// A copy of the shader with the pictures of the section, as its number in the drawable.
fn dress_shader(
    looks: &Looks,
    section: Section,
    d: &mut Drawable,
    shader: u16,
    external: &[(String, TextureDictionary)],
    made: &mut Vec<Texture>,
) -> Option<u16> {
    let material = looks.materials.get(&section.material)?;
    let source = d.shaders.get(usize::from(shader))?;
    source.sampler(param::WEAR_TEX)?;
    let texture = |name: Option<&str>| find_texture(d.textures.as_ref(), external, name?);
    let base = texture(source.base_texture())?;
    let surface = texture(source.specular_texture());
    let wear = texture(source.sampler(param::WEAR_TEX));
    let palette = texture(source.sampler(param::ALBEDO_PALETTE_TEX));
    // What the pictures are made from is their name: the same are made once.
    let part = |t: Option<&Texture>| t.map_or("", |t| t.name.as_str()).to_owned();
    let row = section.row.map_or_else(String::new, |row| format!("+{row}"));
    let name = format!(
        "{}+{}+{}+{:08X}{row}",
        base.name,
        part(wear),
        part(palette.filter(|_| section.row.is_some() && material.colour.is_none())),
        section.material
    );
    let names = [name.clone(), format!("{name}+{}", part(surface))];
    if !names.iter().all(|name| made.iter().any(|t| t.name == *name)) {
        let from = Sources {
            colour: Pixels::of(base)?,
            surface: surface.and_then(Pixels::of),
            wear: wear.and_then(Pixels::of),
            palette: palette.and_then(Pixels::of),
        };
        let ((width, height), colours, surfaces) = bake(&from, material, section.row);
        for (name, data) in names.iter().zip([colours, surfaces]) {
            if !made.iter().any(|t| t.name == *name) {
                let made_one = picture(name.clone(), base, data);
                made.push(Texture { width: width as _, height: height as _, ..made_one });
            }
        }
    }
    let mut dressed = source.clone();
    let [colour, surface] = names;
    let old = dressed.base_texture().map(str::to_owned);
    for (parameter, name) in &mut dressed.samplers {
        if param::BASE.contains(parameter) && old.as_deref() == Some(name) {
            *name = colour.clone();
        } else if param::MATERIAL.contains(parameter) {
            *name = surface.clone();
        }
    }
    dressed.textures.extend([colour, surface]);
    // The palette is in the colours now.
    dressed.samplers.retain(|(parameter, _)| *parameter != param::ALBEDO_PALETTE_TEX);
    d.shaders.push(dressed);
    u16::try_from(d.shaders.len() - 1).ok()
}

#[cfg(test)]
mod tests;
