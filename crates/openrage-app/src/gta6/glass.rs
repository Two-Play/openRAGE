//! GTA VI: glass with a colour, of lamps and of bottles.
//!
//! Its shaders have a palette ([`param::GLASS_PALETTE`]) with a column for each kind of glass. The red of
//! a second vertex colour says which. What the palette holds is no colour but how much of the light the
//! glass takes away: amber glass takes the blue, that of rear lights blue and green. The pixels are in four
//! rows; the third holds what a thin glass takes (the last the same for a thick one, the first two are
//! black almost everywhere). A shader can weaken it ([`Shader::absorbs`]).
//!
//! The lights of vehicles are drawn by one shader with what is behind the glass. There column 0 is what is
//! no glass.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use rage_formats::drawable::{Drawable, Mesh, Shader, param};
use rage_formats::shaders::{GTA6_LIGHTS, GTA6_PROP_GLASS};
use rage_formats::texture::Texture;

use super::surfaces::with_triangles;

/// The row of the palette that is used.
const THIN: usize = 2;
/// The most a vertex of a light's glass has: what is beyond is no kind of glass.
const LAST_LENS: u8 = 127;
/// White and see-through: the game's picture for glass without one of its own.
const CLEAR: &str = "bdd5994b03e7048d";

/// The palette of a glass: its pixels and its size.
struct Palette {
    rgba: Vec<u8>,
    width: usize,
    height: usize,
}

impl Palette {
    fn new(texture: &Texture) -> Option<Self> {
        let (width, height) = (texture.width as usize, texture.height as usize);
        let rgba = super::kits::pixels(texture).filter(|p| p.len() >= width * height * 4 && !p.is_empty())?;
        Some(Self { rgba, width, height })
    }

    /// The colour of the light that comes through the glass a vertex has.
    fn through(&self, of_vertex: u8, absorbs: [f32; 3]) -> [u8; 3] {
        let column = (2 * usize::from(of_vertex) + 1) * self.width / 512;
        let at = (THIN.min(self.height - 1) * self.width + column) * 4;
        std::array::from_fn(|c| 255 - (f32::from(self.rgba[at + c]) * absorbs[c].clamp(0.0, 1.0)).round() as u8)
    }
}

/// Whether triangles of this shader are glass with a palette.
fn has_palette(shader: &Shader) -> bool {
    (shader.name_hash == GTA6_LIGHTS || GTA6_PROP_GLASS.contains(&shader.name_hash)) && palette_of(shader).is_some()
}

fn palette_of(shader: &Shader) -> Option<&str> {
    shader.sampler(param::GLASS_PALETTE)
}

/// The triangles of a mesh by the glass of their vertices; those of lights that are no glass under `None`.
fn kinds(mesh: &Mesh, light: bool) -> BTreeMap<Option<u8>, Vec<u32>> {
    let mut found: BTreeMap<Option<u8>, Vec<u32>> = BTreeMap::new();
    for triangle in mesh.indices.as_chunks::<3>().0 {
        let kind = mesh.glass.get(triangle[0] as usize).copied();
        let kind = if light { kind.filter(|kind| (1..=LAST_LENS).contains(kind)) } else { Some(kind.unwrap_or(0)) };
        found.entry(kind).or_default().extend_from_slice(triangle);
    }
    found
}

/// Gives what is glass with a palette its colour, one shader for each.
fn colour_with(drawable: &mut Drawable, palettes: &HashMap<String, Palette>) {
    let mut own: HashMap<(u16, u8), u16> = HashMap::new();
    for mesh in std::mem::take(&mut drawable.meshes) {
        let shader = drawable.shaders.get(usize::from(mesh.shader)).filter(|shader| has_palette(shader));
        let palette = shader.and_then(|shader| Some((shader, palettes.get(palette_of(shader)?)?)));
        let Some((shader, palette)) = palette else {
            drawable.meshes.push(mesh);
            continue;
        };
        let shader = shader.clone();
        let light = shader.name_hash == GTA6_LIGHTS;
        for (kind, triangles) in kinds(&mesh, light) {
            let mut part = with_triangles(&mesh, &triangles);
            if let Some(kind) = kind {
                part.shader = *own.entry((mesh.shader, kind)).or_insert_with(|| {
                    let mut shader = shader.clone();
                    shader.glass = Some(palette.through(kind, shader.absorbs.unwrap_or_default()));
                    if light {
                        // Its picture is a normal map of the ribs.
                        shader.samplers.retain(|(name, _)| *name != param::DIFFUSE_TEX);
                        shader.samplers.insert(0, (param::DIFFUSE_TEX, CLEAR.to_owned()));
                        shader.textures = vec![CLEAR.to_owned()];
                    }
                    drawable.shaders.push(shader);
                    (drawable.shaders.len() - 1) as u16
                });
            }
            drawable.meshes.push(part);
        }
    }
}

/// Gives the coloured glass of these drawables its colours.
pub(crate) fn colour(game: &Path, drawables: &mut [(String, Drawable)]) {
    let shaders = drawables.iter().flat_map(|(_, d)| &d.shaders).filter(|shader| has_palette(shader));
    let mut palettes = HashMap::new();
    for name in shaders.filter_map(palette_of) {
        if !palettes.contains_key(name) {
            let texture =
                u64::from_str_radix(name, 16).ok().and_then(|key| crate::gta6_textures::catalog(game).texture(key));
            if let Some(palette) = texture.as_ref().and_then(Palette::new) {
                palettes.insert(name.to_owned(), palette);
            }
        }
    }
    if !palettes.is_empty() {
        drawables.iter_mut().for_each(|(_, drawable)| colour_with(drawable, &palettes));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rage_formats::texture::{Dimension, Format};

    /// Four kinds of glass in four rows; in the third, the second kind takes all blue and half the green.
    fn palettes() -> HashMap<String, Palette> {
        let mut data = vec![0; 4 * 4 * 4];
        data[(2 * 4 + 1) * 4..][..4].copy_from_slice(&[0, 128, 255, 255]);
        let texture = Texture {
            name: "p".to_owned(),
            width: 4,
            height: 4,
            depth: 1,
            levels: 1,
            format: Format::R8G8B8A8_UNORM,
            dimension: Dimension::Texture2D,
            usage: 0,
            data,
        };
        HashMap::from([("p".to_owned(), Palette::new(&texture).unwrap())])
    }

    fn drawable(shader: u32, absorbs: Option<[f32; 3]>, glass: Vec<u8>) -> Drawable {
        let samplers = vec![(param::DIFFUSE_TEX, "ribs".to_owned()), (param::GLASS_PALETTE, "p".to_owned())];
        let n = glass.len() as u32;
        Drawable {
            shaders: vec![Shader { name_hash: shader, samplers, absorbs, ..Default::default() }],
            meshes: vec![Mesh {
                positions: vec![[0.0; 3]; glass.len()],
                glass,
                indices: (0..n).collect(),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    #[test]
    fn the_glass_of_a_lamp_is_parted_from_what_is_behind_it() {
        // 0 is no glass and neither is 255; 70 of 256 is in the second column of four.
        let mut d = drawable(GTA6_LIGHTS, Some([1.0; 3]), vec![0, 0, 0, 70, 70, 70, 255, 255, 255]);
        colour_with(&mut d, &palettes());
        let of = |mesh: &Mesh| d.shaders[usize::from(mesh.shader)].glass;
        assert_eq!(
            d.meshes.iter().map(|m| (m.indices.len(), of(m))).collect::<Vec<_>>(),
            [(6, None), (3, Some([255, 127, 0]))]
        );
        assert_eq!(d.shaders[0].base_texture(), Some("ribs"));
        assert_eq!(d.shaders[1].base_texture(), Some(CLEAR));
    }

    #[test]
    fn the_glass_of_a_bottle_takes_as_much_as_its_shader_says() {
        let mut d = drawable(GTA6_PROP_GLASS[0], Some([1.0, 0.5, 500.0]), vec![70; 3]);
        colour_with(&mut d, &palettes());
        assert_eq!(d.shaders[usize::from(d.meshes[0].shader)].glass, Some([255, 191, 0]));
        assert_eq!(d.shaders[1].base_texture(), Some("ribs"));
        // Without a colour for its vertices: the first.
        let mut d = drawable(GTA6_PROP_GLASS[1], None, vec![0; 3]);
        d.meshes[0].glass.clear();
        colour_with(&mut d, &palettes());
        assert_eq!(d.shaders[usize::from(d.meshes[0].shader)].glass, Some([255; 3]));
    }

    #[test]
    fn what_has_no_palette_stays() {
        let mut d = drawable(1, None, vec![70; 3]);
        colour_with(&mut d, &palettes());
        assert_eq!((d.shaders.len(), d.shaders[0].glass), (1, None));
        let mut d = drawable(GTA6_LIGHTS, None, vec![70; 3]);
        colour_with(&mut d, &HashMap::new());
        assert_eq!((d.shaders.len(), d.shaders[0].glass), (1, None));
    }
}
