//! What GTA V vehicles take from elsewhere: textures of the dictionaries
//! they inherit from (`txdRelationships`) and, where their own livery layer
//! is empty, the first livery of their mod parts (`…_livery1`).

use std::path::Path;
use std::sync::Arc;

use rage_crypto::GtaVKeys;
use rage_formats::drawable::{Drawable, param};
use rage_formats::ytd::TextureDictionary;
use rage_rpf::vfs::Node;

/// Adds the dictionaries `vehicle` inherits textures from that are not
/// loaded yet.
pub(super) fn add_inherited_textures(
    game_dir: &Path,
    keys: Option<Arc<GtaVKeys>>,
    vehicle: &str,
    external: &mut Vec<(String, TextureDictionary)>,
) {
    for path in crate::vehicle_mods::inherited_dictionaries(game_dir, keys.clone(), vehicle) {
        let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
        if external.iter().any(|(n, _)| n.eq_ignore_ascii_case(&name)) {
            continue;
        }
        let Ok((Node::ArchiveFile(rpf, id), _)) = rage_mods::resolve(game_dir, &path, keys.clone()) else { continue };
        if let Some(dict) = rpf.read_resource(id).ok().and_then(|r| rage_formats::ytd::parse(&r).ok()) {
            external.push((name, dict));
        }
    }
}

/// Whether a texture name stands for "no livery".
fn is_blank(name: &str) -> bool {
    name.eq_ignore_ascii_case("blank")
}

fn holds(dict: &TextureDictionary, name: &str) -> bool {
    dict.textures.iter().any(|t| t.name.eq_ignore_ascii_case(name))
}

/// Whether a drawable takes no livery: a livery mod part itself
/// (`polgreen_livery3`) or a wheel (`wheel_lf`), whose empty livery layer
/// stays empty in the game.
fn takes_no_livery(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.contains("_livery") || name.starts_with("wheel")
}

/// The livery layers that show nothing: `blank`, or a picture neither the
/// drawable nor `external` holds. Livery mod parts do not count.
pub(super) fn empty_liveries(
    drawables: &[(String, Drawable)],
    external: &[(String, TextureDictionary)],
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (_, d) in drawables.iter().filter(|(n, _)| !takes_no_livery(n)) {
        for name in d.shaders.iter().filter_map(|s| s.overlay_texture()) {
            let found =
                d.textures.as_ref().is_some_and(|t| holds(t, name)) || external.iter().any(|(_, t)| holds(t, name));
            if (is_blank(name) || !found) && !out.iter().any(|o| o == name) {
                out.push(name.to_owned());
            }
        }
    }
    out
}

/// The livery picture of the first livery mod part (`…_livery1`) and its
/// own textures.
fn first_livery(drawables: &[(String, Drawable)]) -> Option<(String, Option<TextureDictionary>)> {
    let (_, part) = drawables.iter().find(|(n, _)| n.to_ascii_lowercase().ends_with("livery1"))?;
    let texture = part.shaders.iter().filter_map(|s| s.overlay_texture()).find(|t| !is_blank(t))?;
    Some((texture.to_owned(), part.textures.clone()))
}

/// Puts the first livery on the empty livery layers (see [`empty_liveries`]).
pub(super) fn put_first_livery(drawables: &mut [(String, Drawable)], external: &mut Vec<(String, TextureDictionary)>) {
    let empty = empty_liveries(drawables, external);
    if empty.is_empty() {
        return;
    }
    let Some((texture, own)) = first_livery(drawables) else { return };
    set_livery(drawables, &empty, &texture);
    if let Some(dict) = own {
        external.push((format!("{texture}.ytd"), dict));
    }
}

/// Binds `texture` to the livery layers that name one of `empty`.
pub(super) fn set_livery(drawables: &mut [(String, Drawable)], empty: &[String], texture: &str) {
    let is_empty = |n: &str| empty.iter().any(|e| e == n);
    let bodies = drawables.iter_mut().filter(|(n, _)| !takes_no_livery(n));
    for s in bodies.flat_map(|(_, d)| &mut d.shaders) {
        let mut changed = false;
        for (h, name) in &mut s.samplers {
            if (*h == param::DIFFUSE_TEX2 || *h == param::DIFFUSE_SAMPLER2) && is_empty(name) {
                *name = texture.to_owned();
                changed = true;
            }
        }
        if changed {
            s.textures.iter_mut().filter(|n| is_empty(n)).for_each(|n| *n = texture.to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use rage_formats::drawable::Shader;

    use super::*;

    fn drawable(overlay: &str) -> Drawable {
        let shader = Shader {
            samplers: vec![
                (param::DIFFUSE_SAMPLER, "vehicle_generic_smallspecmap".into()),
                (param::DIFFUSE_SAMPLER2, overlay.into()),
            ],
            textures: vec!["vehicle_generic_smallspecmap".into(), overlay.into()],
            ..Shader::default()
        };
        Drawable { shaders: vec![shader], ..Drawable::default() }
    }

    #[test]
    fn an_empty_livery_layer_takes_the_first_livery() {
        let mut drawables = vec![
            ("polgreenwood".to_owned(), drawable("BLANK")),
            ("wheel_lf".to_owned(), drawable("BLANK")),
            ("polgreen_livery2".to_owned(), drawable("polgreenwood_livery2")),
            ("polgreen_livery1".to_owned(), drawable("polgreenwood_livery1")),
        ];
        let mut external = Vec::new();
        assert_eq!(empty_liveries(&drawables, &external).first().map(String::as_str), Some("BLANK"));
        put_first_livery(&mut drawables, &mut external);
        assert_eq!(drawables[0].1.shaders[0].overlay_texture(), Some("polgreenwood_livery1"));
        assert_eq!(drawables[0].1.shaders[0].textures[1], "polgreenwood_livery1");
        // Wheels stay without; the other livery parts keep theirs.
        assert_eq!(drawables[1].1.shaders[0].overlay_texture(), Some("BLANK"));
        assert_eq!(drawables[2].1.shaders[0].overlay_texture(), Some("polgreenwood_livery2"));
    }

    #[test]
    fn a_livery_that_is_there_stays() {
        let mut drawables = vec![("ambulance".to_owned(), drawable("ambulance_sign_1"))];
        let sign = rage_formats::texture::Texture {
            name: "ambulance_sign_1".into(),
            width: 1,
            height: 1,
            depth: 1,
            levels: 1,
            format: rage_formats::texture::Format::R8G8B8A8_UNORM,
            dimension: rage_formats::texture::Dimension::Texture2D,
            usage: 0,
            data: vec![255; 4],
        };
        let dict = crate::gta6::textures::dictionary(vec![sign]);
        let mut external = vec![("ambulance.ytd".to_owned(), dict)];
        assert!(empty_liveries(&drawables, &external).is_empty());
        put_first_livery(&mut drawables, &mut external);
        assert_eq!(drawables[0].1.shaders[0].overlay_texture(), Some("ambulance_sign_1"));
    }
}
