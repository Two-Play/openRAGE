//! Which textures a model uses and where each was found: the same search
//! [`LoadedModel::texture`] does for the renderer, with the place it found
//! the texture in.

use rage_formats::drawable::Drawable;
use rage_formats::texture::Texture;
use rage_formats::ytd::TextureDictionary;

use super::{ADDED_PREFIX, LoadedModel};

/// The game's built-in test pattern: shaders bind it where a model has no
/// map of its own (normal and specular maps of some weapons). No dictionary
/// holds it, so it is not a missing texture.
pub(super) const ENGINE_PLACEHOLDER: &str = "givemechecker";

/// Where [`LoadedModel::find_texture`] found a texture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Found {
    /// In the dictionary [`LoadedModel::external`]`[i]` the user added (in the viewer).
    Added(usize),
    /// In the drawable's own texture dictionary, inside the model file.
    Embedded,
    /// In the dictionary [`LoadedModel::external`]`[i]` loaded with the model
    /// (next to it, shared by vehicles, from another archive, …).
    External(usize),
    /// Among the textures shared with other models of a scene.
    Shared,
}

/// Where a texture of a model comes from, for showing it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextureOrigin {
    /// Embedded in the model file.
    Embedded,
    /// In a texture dictionary loaded with the model: its name, mostly the file
    /// name (`adder.ytd`, `vehshare.ytd`, `cs_name.wtd`).
    Dictionary(String),
    /// Added by the user in the viewer: the name of the file.
    Added(String),
    /// Shared with the other models of a scene.
    Shared,
}

/// A texture a model's shaders use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsedTexture {
    /// The texture's name as stored (as the shader names it when it is missing).
    pub name: String,
    /// The drawable that uses it first (to look it up again with [`LoadedModel::texture`]).
    pub drawable: usize,
    /// Where it was found; `None` when the model cannot find it.
    pub origin: Option<TextureOrigin>,
}

impl UsedTexture {
    /// Whether the model cannot find this texture.
    pub fn missing(&self) -> bool {
        self.origin.is_none()
    }
}

fn named<'a>(dict: &'a TextureDictionary, name: &str) -> Option<&'a Texture> {
    dict.textures.iter().find(|t| t.name.eq_ignore_ascii_case(name))
}

impl LoadedModel {
    /// Finds a texture by name and says where it was: what the user added
    /// first, then embedded in the drawable, then next to the model, then
    /// shared with other models.
    pub fn find_texture<'a>(&'a self, drawable: &'a Drawable, name: &str) -> Option<(&'a Texture, Found)> {
        let added = |(i, (n, d)): (usize, &'a (String, TextureDictionary))| {
            n.starts_with(ADDED_PREFIX).then(|| named(d, name)).flatten().map(|t| (t, Found::Added(i)))
        };
        let external =
            |(i, (_, d)): (usize, &'a (String, TextureDictionary))| named(d, name).map(|t| (t, Found::External(i)));
        self.external
            .iter()
            .enumerate()
            .find_map(added)
            .or_else(|| drawable.textures.as_ref().and_then(|d| named(d, name)).map(|t| (t, Found::Embedded)))
            .or_else(|| self.external.iter().enumerate().find_map(external))
            .or_else(|| self.shared_texture(name).map(|t| (&**t, Found::Shared)))
    }

    /// What [`Found`] means for showing it: the dictionaries by name.
    pub fn origin(&self, found: Found) -> TextureOrigin {
        let name = |i: usize| self.external.get(i).map(|(n, _)| n.clone()).unwrap_or_default();
        match found {
            Found::Added(i) => TextureOrigin::Added(name(i).trim_start_matches(ADDED_PREFIX).to_owned()),
            Found::Embedded => TextureOrigin::Embedded,
            Found::External(i) => TextureOrigin::Dictionary(name(i)),
            Found::Shared => TextureOrigin::Shared,
        }
    }

    /// Every texture the shaders of the model's drawables use, each name
    /// once: missing ones first, then by name.
    pub fn used_textures(&self) -> Vec<UsedTexture> {
        let mut out: Vec<UsedTexture> = Vec::new();
        for (k, (_, d)) in self.drawables.iter().enumerate() {
            let names = d.shaders.iter().filter(|s| !s.is_unseen()).flat_map(|s| s.textures.iter());
            for name in names.filter(|n| !n.eq_ignore_ascii_case(ENGINE_PLACEHOLDER)) {
                if out.iter().any(|u| u.name.eq_ignore_ascii_case(name)) {
                    continue;
                }
                out.push(self.used_texture(k, d, name));
            }
        }
        out.sort_by_cached_key(|u| (!u.missing(), u.name.to_ascii_lowercase()));
        out
    }

    fn used_texture(&self, k: usize, d: &Drawable, name: &str) -> UsedTexture {
        match self.find_texture(d, name) {
            Some((t, found)) => UsedTexture { name: t.name.clone(), drawable: k, origin: Some(self.origin(found)) },
            None => UsedTexture { name: name.to_owned(), drawable: k, origin: None },
        }
    }
}
