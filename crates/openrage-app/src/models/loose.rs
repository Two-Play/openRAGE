//! Ped parts of Red Dead Redemption 2 opened on their own (`coat_mr1_….ydd`): an outfit says which rows of which
//! palette colour a part, its file does not. A part is shown as most outfits wear it; one that no outfit wears
//! as most parts of its kind are worn.

use super::{TintedPart, texture_stem, tint_parts, use_tinted};
use crate::metaped::{Asset, AssetIndex, Look, most_frequent};
use crate::palette::dictionary;
use crate::rdr2::TextureIndex;
use rage_core::hash::joaat;
use rage_formats::drawable::Drawable;
use rage_formats::texture::Texture;
use rage_formats::ytd::TextureDictionary;
use std::path::Path;

/// What parts wear before the outfits have been read: the palette and rows that most clothes have.
const COMMON: (&str, [u8; 3]) = ("metaped_tint_generic", [21, 21, 21]);

/// Colours the tinted textures of a drawable dictionary's models. The outfits are only asked if they have been
/// read before, which takes half a minute.
pub(super) fn tint(
    game: &Path,
    drawables: &mut [(String, Drawable)],
    external: &mut Vec<(String, TextureDictionary)>,
    textures: Option<&TextureIndex>,
) {
    let tinted = crate::metaped::tinted_albedos(game);
    let is_doubtful = |name: &str| tinted.is_doubtful(joaat(&name.to_ascii_lowercase()), Some(name));
    let is_tinted = |name: &str| tinted.is_tinted(joaat(&name.to_ascii_lowercase()), Some(name)) || is_doubtful(name);
    if !drawables.iter().any(|(_, d)| colours(d).iter().any(|c| is_tinted(c))) {
        return;
    }
    let outfits = crate::metaped::index_if_built(game);
    let name_of = |hash| textures.and_then(|t| t.name_of(hash));
    let parts: Vec<TintedPart> = drawables
        .iter()
        .enumerate()
        .flat_map(|(at, (part, d))| colours(d).into_iter().map(move |name| (at, part, name)))
        .filter(|(_, _, name)| is_tinted(name))
        .map(|(at, part, name)| {
            let (palette, tints) = worn(outfits.as_deref(), hash_of(part), &name, &name_of);
            let look = Asset { drawable: 0, albedo: 0, normal: 0, material: 0, palette, tints };
            TintedPart { at, doubtful: is_doubtful(&name), name, look }
        })
        .collect();
    tint_parts(game, drawables, parts, external);
}

/// Parts name the first colour variant of their texture (`head_mr1_0086_c0_000_ab`), which the game does not always
/// have, as outfits name another: those get the one most outfits have, else the first there is. Returns what the file
/// names and what is shown instead, for [`keep_names`].
pub(super) fn use_variants(
    drawables: &mut [(String, Drawable)],
    external: &[(String, TextureDictionary)],
    index: &TextureIndex,
    outfits: Option<&AssetIndex>,
) -> Vec<(String, String)> {
    let mut replaced = Vec::new();
    for (part, d) in drawables {
        let has = |t: &TextureDictionary, name: &str| t.textures.iter().any(|t| t.name.eq_ignore_ascii_case(name));
        for name in colours(d) {
            let own = d.textures.iter().chain(external.iter().map(|(_, t)| t)).any(|t| has(t, &name));
            if own || index.find(&name).is_some() || !name.to_ascii_lowercase().ends_with("_ab") {
                continue;
            }
            let worn = outfits.and_then(|o| o.look(hash_of(part))).and_then(|l| index.name_of(l.albedo));
            let stem = texture_stem(&name);
            let variant = |tinted: bool| {
                index.first_like(&format!("{stem}_c"), if tinted { "9_ab" } else { "_ab" }).map(str::to_owned)
            };
            let other = worn.map(str::to_owned);
            let other = other.or_else(|| variant(name.to_ascii_lowercase().ends_with("9_ab")));
            if let Some(other) = other.or_else(|| variant(false)) {
                use_tinted(d, &name, &other);
                replaced.push((name, other));
            }
        }
    }
    replaced
}

/// Puts the name the file has for a texture before that of the variant shown (`<own>+<variant>`), as tinted textures
/// have it: exports name materials after it.
pub(super) fn keep_names(
    drawables: &mut [(String, Drawable)],
    external: &mut Vec<(String, TextureDictionary)>,
    replaced: &[(String, String)],
) {
    let mut named: Vec<Texture> = Vec::new();
    for (_, d) in drawables {
        for shown in colours(d) {
            let variant = shown.split('+').next().unwrap_or_default();
            let Some((own, _)) = replaced.iter().find(|(_, other)| other.eq_ignore_ascii_case(variant)) else {
                continue;
            };
            let is_it = |t: &&Texture| t.name.eq_ignore_ascii_case(&shown);
            let Some(texture) = external.iter().flat_map(|(_, t)| &t.textures).find(is_it) else { continue };
            let name = format!("{own}+{shown}");
            if !named.iter().any(|t| t.name == name) {
                named.push(Texture { name: name.clone(), ..texture.clone() });
            }
            use_tinted(d, &shown, &name);
        }
    }
    if !named.is_empty() {
        external.push(("colour variants".to_owned(), dictionary(named)));
    }
}

/// The names of the colour textures of a model.
fn colours(d: &Drawable) -> Vec<String> {
    let mut names: Vec<String> = d.shaders.iter().filter_map(|s| s.base_texture().map(str::to_owned)).collect();
    names.sort();
    names.dedup();
    names
}

fn hash_of(part: &str) -> u32 {
    let hash = part.strip_prefix("hash_").and_then(|h| u32::from_str_radix(h, 16).ok());
    hash.unwrap_or_else(|| joaat(&part.to_ascii_lowercase()))
}

/// The palette and its rows for a part with the colour texture `albedo`.
fn worn<'n>(
    outfits: Option<&AssetIndex>,
    part: u32,
    albedo: &str,
    name_of: &dyn Fn(u32) -> Option<&'n str>,
) -> (u32, [u8; 3]) {
    let kind = kind(albedo);
    let look = outfits.and_then(|outfits| {
        outfits.look(part).copied().filter(|l| l.palette != 0).or_else(|| {
            let tinted = outfits.looks().filter(|l| l.palette != 0);
            let alike = tinted.filter(|l| name_of(l.albedo).is_some_and(|n| self::kind(n) == kind));
            most_frequent(alike.map(|l| Look { albedo: 0, ..*l }))
        })
    });
    look.map_or((joaat(COMMON.0), COMMON.1), |l| (l.palette, l.tints))
}

/// The kind of garment a texture is for, and whose: `coat_mr1` of `mp_coat_mr1_022_open_c1_995_ab`.
fn kind(texture: &str) -> String {
    let lower = texture.to_ascii_lowercase();
    let own = lower.strip_prefix("mp_").unwrap_or(&lower);
    own.split('_').take_while(|t| t.len() != 3 || !t.bytes().all(|b| b.is_ascii_digit())).collect::<Vec<_>>().join("_")
}

#[cfg(test)]
mod tests {
    use super::*;
    use rage_formats::drawable::{Shader, param};
    use rage_formats::texture::{Dimension, Format};

    fn coloured(name: &str) -> Shader {
        Shader { samplers: vec![(param::DIFFUSE_TEX, name.to_owned())], ..Shader::default() }
    }

    #[test]
    fn a_part_is_worn_as_by_the_outfits_else_as_those_of_its_kind() {
        let text = "openrage-rdr2-metapeds 2\nC\t00000001\t0000000a\t00000005\t1\t2\t3\n\
                    C\t00000002\t0000000b\t00000006\t4\t5\t6\nC\t00000003\t0000000b\t00000006\t4\t5\t6\n";
        let outfits = AssetIndex::from_text(text).unwrap();
        let names = |hash| match hash {
            0xa => Some("coat_mr1_000_c0_999_ab"),
            0xb => Some("hat_mr1_004_c0_999_ab"),
            _ => None,
        };
        let worn = |part, albedo| worn(Some(&outfits), part, albedo, &names);
        assert_eq!(worn(1, "hat_mr1_000_c0_999_ab"), (5, [1, 2, 3]));
        assert_eq!(worn(9, "MP_Hat_MR1_777_c0_990_ab"), (6, [4, 5, 6]));
        assert_eq!(worn(9, "hat_fr1_777_c0_990_ab").0, joaat(COMMON.0), "a woman's hat is another kind");
        assert_eq!(super::worn(None, 1, "hat_mr1_000_c0_999_ab", &names), (joaat(COMMON.0), COMMON.1));
    }

    #[test]
    fn a_colour_variant_the_game_lacks_is_replaced_by_one_it_has() {
        let text = "openrage-rdr2-textures 2\nD\ta.rpf\t00000001\nT\thead_01_c0_002_ab\t0\nT\thead_01_c0_001_ab\t0\n\
                    T\thead_01_c0_001_nm\t0\nT\thead_02_c0_001_ab\t0\nT\that_c1_999_ab\t0\n";
        let index = TextureIndex::from_text(text).unwrap();
        let shown = |name: &str| {
            let shader = coloured(name);
            let mut drawables = [(String::new(), Drawable { shaders: vec![shader], ..Drawable::default() })];
            use_variants(&mut drawables, &[], &index, None);
            drawables[0].1.shaders[0].base_texture().unwrap().to_owned()
        };
        assert_eq!(shown("Head_01_c0_000_ab"), "head_01_c0_001_ab");
        assert_eq!(shown("head_02_c0_001_ab"), "head_02_c0_001_ab");
        assert_eq!(shown("Hat_c0_999_ab"), "hat_c1_999_ab");
        assert_eq!(shown("coat_c0_000_ab"), "coat_c0_000_ab", "there is none");
        let text =
            format!("openrage-rdr2-metapeds 2\nC\t{:08x}\t{:08x}\t0\t0\t0\t0\n", joaat(""), joaat("hat_c1_999_ab"));
        let outfits = AssetIndex::from_text(&text).unwrap();
        let shader = coloured("coat_c0_000_ab");
        let mut worn = [(String::new(), Drawable { shaders: vec![shader], ..Drawable::default() })];
        let replaced = use_variants(&mut worn, &[], &index, Some(&outfits));
        assert_eq!(worn[0].1.shaders[0].base_texture(), Some("hat_c1_999_ab"), "what the outfits say goes first");
        // Tinted, it still begins with the file's own name, which exports write.
        use_tinted(&mut worn[0].1, "hat_c1_999_ab", "hat_c1_999_ab+1_2_3");
        let tinted = Texture {
            name: "hat_c1_999_ab+1_2_3".to_owned(),
            width: 1,
            height: 1,
            depth: 1,
            levels: 1,
            format: Format::R8_UNORM,
            dimension: Dimension::Texture2D,
            usage: 0,
            data: vec![7],
        };
        let mut external = vec![("baked".to_owned(), dictionary(vec![tinted]))];
        keep_names(&mut worn, &mut external, &replaced);
        let name = "coat_c0_000_ab+hat_c1_999_ab+1_2_3";
        assert_eq!(worn[0].1.shaders[0].base_texture(), Some(name));
        let copy = &external[1].1.textures[0];
        assert_eq!((copy.name.as_str(), copy.data.as_slice()), (name, &[7][..]));
    }

    #[test]
    fn a_parts_name_may_be_a_hash() {
        assert_eq!(hash_of("hash_0000002A"), 42);
        assert_eq!(hash_of("Coat_MR1_000"), joaat("coat_mr1_000"));
    }
}
