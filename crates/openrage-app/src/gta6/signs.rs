//! GTA VI: the letters of road signs.
//!
//! A sign's letters, arrows and shields are flat pieces with a distance map: a picture whose
//! red says how far a point is from a letter's edge, a half on it and more inside. What lies
//! outside is not drawn. The colour is that of the sign's palette (see [`super::tints`]).

use rage_formats::drawable::Drawable;
use rage_formats::drawable::param::DIFFUSE_TEX;
use rage_formats::texture::{Format, Texture};

/// What shaders call their distance map: `distancemap` (`distance_map`, seen from afar), and the
/// parameter of the near ones, whose name is not known.
const DISTANCE_MAPS: [u32; 2] = [0xcdab_98a0, 0x0dbc_5a4e];

/// In front of a distance map's key: the picture made of it.
pub(super) const PREFIX: &str = "letters_";

/// Smaller pictures are stand-ins, no letters.
pub(super) const LEAST: u32 = 64;

/// Red to opacity: pictures are cut where less than 0.3 is left (a half here).
fn opacity(red: u8) -> u8 {
    (f32::from(red) * 0.6).round() as u8
}

/// The colour of a letter in front of its palette: that of the reflecting foil in the game.
const FOIL: u8 = 235;

/// A picture that shows the letters of a distance map; its largest level.
pub(super) fn letters(map: &Texture) -> Option<Texture> {
    let size = map.width as usize * map.height as usize * 4;
    let pixels = map.to_rgba()?;
    let data = pixels.get(..size)?.as_chunks::<4>().0.iter();
    let data = data.flat_map(|[red, ..]| [FOIL, FOIL, FOIL, opacity(*red)]).collect();
    let name = format!("{PREFIX}{}", map.name);
    Some(Texture { name, levels: 1, depth: 1, format: Format::R8G8B8A8_UNORM, data, ..map.clone() })
}

/// Whether a shader of the drawable names a distance map.
pub(super) fn has_map(drawable: &Drawable) -> bool {
    drawable.shaders.iter().any(|s| DISTANCE_MAPS.iter().any(|p| s.sampler(*p).is_some()))
}

/// Lets shaders with a distance map show its letters as their colour. `is_map` says whether a
/// key is that of one.
pub(super) fn bind(drawable: &mut Drawable, is_map: &dyn Fn(u64) -> bool) {
    for shader in &mut drawable.shaders {
        let map = DISTANCE_MAPS.iter().find_map(|p| shader.sampler(*p)).map(str::to_owned);
        let Some(map) = map.filter(|key| u64::from_str_radix(key, 16).is_ok_and(is_map)) else { continue };
        let name = format!("{PREFIX}{map}");
        shader.samplers.retain(|(parameter, _)| *parameter != DIFFUSE_TEX);
        shader.samplers.insert(0, (DIFFUSE_TEX, name.clone()));
        shader.textures = vec![name];
    }
}

#[cfg(test)]
mod tests {
    use rage_formats::drawable::Shader;

    use super::*;

    #[test]
    fn a_shader_with_a_distance_map_shows_its_letters() {
        let shader = |samplers: &[(u32, &str)]| Shader {
            samplers: samplers.iter().map(|(p, n)| (*p, (*n).to_owned())).collect(),
            ..Shader::default()
        };
        let mut d = Drawable {
            shaders: vec![
                shader(&[(DIFFUSE_TEX, "08"), (DISTANCE_MAPS[0], "0a")]),
                shader(&[(DISTANCE_MAPS[1], "0a")]),
                shader(&[(DIFFUSE_TEX, "08"), (DISTANCE_MAPS[0], "0b")]),
                shader(&[(DIFFUSE_TEX, "08")]),
            ],
            ..Drawable::default()
        };
        bind(&mut d, &|key| key == 10);
        let colours: Vec<_> = d.shaders.iter().map(|s| s.base_texture().unwrap()).collect();
        assert_eq!(colours, ["letters_0a", "letters_0a", "08", "08"]);
    }

    #[test]
    fn letters_are_cut_at_half_the_distance() {
        let map = Texture {
            name: "0a".into(),
            width: 2,
            height: 1,
            depth: 1,
            levels: 1,
            format: Format::R8G8B8A8_UNORM,
            dimension: rage_formats::texture::Dimension::Texture2D,
            usage: 0,
            data: vec![120, 0, 0, 255, 135, 0, 0, 255],
        };
        let picture = letters(&map).unwrap();
        assert_eq!((picture.name.as_str(), picture.data.len()), ("letters_0a", 8));
        // The viewers leave out what is below 77 of 255.
        assert!(picture.data[3] < 77 && picture.data[7] >= 77);
    }
}
