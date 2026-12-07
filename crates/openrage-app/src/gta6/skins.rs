//! GTA VI: the skin of people.
//!
//! A head, a hand or a foot does not name the picture of its skin: its
//! shader names a placeholder that no texture pool has. Which picture a
//! model wears is in the character kits. A kit lists *looks*: a model (the
//! 64-bit hash of its name) with the keys of its textures, the colour
//! picture first.
//!
//! - `character_kits_streamed.#mt` has the looks every person can wear:
//!   hands, feet, and per kind of head (`mr1`, `fr1`, …) one base head with
//!   the faces of that kind.
//! - A named character has a kit of its own (`CS_Raul.#kit`) with its face,
//!   again on the base head. `settings.#mt` names per head model its wrinkle
//!   texture; the look with the same wrinkles is that head's face.
//! - The compound texture lists (`character_textures_*.#mt`) give per
//!   texture its average colour. Hands and feet have no picture in the
//!   pools, so they are shown in that colour.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use rage_core::bytes::LeRead;
use rage_formats::meta::Meta;
use rage_formats::psin::Psin;
use rage_rpf::Rpf9;
use rage_rpf::rpf9::names::hash64;
use rage_rpf::vfs::Node;

const DATA: &str = "packs.rpf/packs/base/data";
const COMPOUNDS: &str = "packs.rpf/packs/base/compound_textures";

/// A kit: the struct of one state of an item, its member with the look, and
/// in the look the model, the colour picture and the textures by slot.
const STATE: u32 = 0x37E5_2277;
const LOOK: u32 = 0xE7CB_9E1B;
const LOOK_TYPE: u32 = 0x147F_DAB5;
const MODEL: u32 = 0x41AC_F8EB;
const ALBEDO: u32 = 0xEAD7_33FC;
const SLOTS: u32 = 0xB70A_22C1;
/// The slot of a head's wrinkles.
const WRINKLES: u32 = 0x2633_887D;
/// The settings: per model its wrinkles.
const MODEL_SETTINGS: u32 = 0x2C00_7EF7;
const MODEL_WRINKLES: u32 = 0x8C06_0170;
/// A compound texture list: per texture its average colour.
const TEXTURES: u32 = 0x4EEB_5CCD;
const AVERAGE: u32 = 0x8E92_61BB;

/// What both kinds of metadata file give: blocks by type, the layout of
/// their structs, and where a pointer leads.
trait Typed {
    fn blocks_of(&self, kind: u32) -> Vec<&[u8]>;
    fn struct_size(&self, kind: u32) -> Option<usize>;
    fn member_offset(&self, kind: u32, name: u32) -> Option<usize>;
    fn target(&self, pointer: u64) -> Option<&[u8]>;
}

macro_rules! typed {
    ($file:ty) => {
        impl Typed for $file {
            fn blocks_of(&self, kind: u32) -> Vec<&[u8]> {
                <$file>::blocks_of(self, kind)
            }
            fn struct_size(&self, kind: u32) -> Option<usize> {
                <$file>::struct_size(self, kind)
            }
            fn member_offset(&self, kind: u32, name: u32) -> Option<usize> {
                <$file>::member_offset(self, kind, name)
            }
            fn target(&self, pointer: u64) -> Option<&[u8]> {
                <$file>::target(self, pointer)
            }
        }
    };
}
typed!(Psin<'_>);
typed!(Meta);

/// A look of a kit: a model, its colour picture, and its wrinkles (0: none).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Look {
    model: u64,
    albedo: u64,
    wrinkles: u64,
}

/// The looks of a kit file, in its order.
fn looks(file: &dyn Typed) -> Vec<Look> {
    let offset = |name| file.member_offset(LOOK_TYPE, name);
    let layout = (file.struct_size(STATE), file.member_offset(STATE, LOOK), offset(MODEL), offset(ALBEDO));
    let (Some(size), Some(look), Some(model), Some(albedo)) = layout else { return Vec::new() };
    let mut found = Vec::new();
    for state in file.blocks_of(STATE).into_iter().flat_map(|block| block.chunks_exact(size.max(1))) {
        let Some(look) = state.get(look..) else { continue };
        let (Some(model), Some(albedo)) = (look.u64_at(model), look.u64_at(albedo)) else { continue };
        if model != 0 && albedo != 0 {
            let slots = offset(SLOTS).and_then(|at| look.get(at..));
            let wrinkles = slots.and_then(|map| slot(file, map, WRINKLES)).unwrap_or(0);
            found.push(Look { model, albedo, wrinkles });
        }
    }
    found
}

/// The texture in a slot of a look. The slots are a sorted map: a pointer at
/// 8 and the count at 16; each pair is the slot's name and a pointer to a
/// struct with the texture's key at 8.
fn slot(file: &dyn Typed, map: &[u8], name: u32) -> Option<u64> {
    let count = usize::from(map.u16_at(16)?);
    let pairs = file.target(map.u64_at(8)?)?.get(..16 * count)?;
    let pair = pairs.as_chunks::<16>().0.iter().find(|pair| pair.u32_at(0) == Some(name))?;
    file.target(pair.u64_at(8)?)?.u64_at(8)
}

/// What a model's skin is shown with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skin {
    /// A texture of the pools, by its key.
    Texture(u64),
    /// The average colour of a texture that no pool has.
    Colour(u64, [u8; 3]),
}

/// The skins of a game.
#[derive(Default)]
pub struct Skins {
    /// Per model the colour pictures of its looks, the most used first.
    albedos: HashMap<u64, Vec<u64>>,
    /// Per head model its wrinkles.
    wrinkles: HashMap<u64, u64>,
    /// Per texture its average colour.
    colours: HashMap<u64, [u8; 3]>,
    /// The archive with the kits of the named characters.
    kits: Option<Arc<Rpf9>>,
}

/// The bytes of a file of a GTA VI archive.
fn read(game: &Path, vpath: &str) -> Option<Vec<u8>> {
    match rage_mods::resolve(game, vpath, None).ok()?.0 {
        Node::Rpf9File(rpf, i) => rpf.read_at(i).ok(),
        _ => None,
    }
}

impl Skins {
    fn build(game: &Path) -> Skins {
        let mut skins = Skins::default();
        if let Some(data) = read(game, &format!("{DATA}/character_kits_streamed.#mt"))
            && let Ok(kits) = rage_formats::psin::parse(&data)
        {
            skins.albedos = by_use(&looks(&kits));
        }
        if let Some(data) = read(game, &format!("{DATA}/settings.#mt"))
            && let Ok(settings) = rage_formats::psin::parse(&data)
        {
            skins.wrinkles = numbers(&settings, MODEL_SETTINGS, MODEL_WRINKLES, 8).collect();
        }
        if let Ok((Node::Rpf9Dir(rpf, dir), _)) = rage_mods::resolve(game, COMPOUNDS, None) {
            skins.read_colours(&rpf, &dir);
        }
        if let Ok((Node::Rpf9Dir(kits, _), _)) =
            rage_mods::resolve(game, &format!("{DATA}/character_kits_streamed.rpf"), None)
        {
            skins.kits = Some(kits);
        }
        skins
    }

    /// The average colours from the compound texture lists in `dir`.
    fn read_colours(&mut self, rpf: &Rpf9, dir: &str) {
        let Ok(entries) = rpf.entries() else { return };
        for (i, entry) in entries.iter().enumerate() {
            let name = rpf.entry_name(entry).to_ascii_lowercase();
            let listed = name.strip_prefix(dir).is_some_and(|rest| rest.starts_with('/') && rest.ends_with(".#mt"));
            let Some(data) = listed.then(|| rpf.read_at(i).ok()).flatten() else { continue };
            let Ok(list) = rage_formats::psin::parse(&data) else { continue };
            // Red, green, blue and an unused byte.
            let colours = numbers(&list, TEXTURES, AVERAGE, 4).map(|(key, colour)| {
                let [r, g, b, ..] = colour.to_le_bytes();
                (key, [r, g, b])
            });
            self.colours.extend(colours);
        }
    }

    /// What the skin of the model with this name (without extension) is
    /// shown with; `stored` says whether the pools have a texture. `None`
    /// for a model no kit has a look for.
    pub fn of(&self, model: &str, stored: &dyn Fn(u64) -> bool) -> Option<Skin> {
        let albedos = self.candidates(&model.to_ascii_lowercase());
        let texture = albedos.iter().find(|key| stored(**key)).map(|key| Skin::Texture(*key));
        texture.or_else(|| albedos.iter().find_map(|key| Some(Skin::Colour(*key, *self.colours.get(key)?))))
    }

    /// The colour pictures a model may wear, the best first: a named
    /// character's own face, the model's looks, and for a head the faces of
    /// the base head of its kind.
    fn candidates(&self, model: &str) -> Vec<u64> {
        let base = base_head(model).map(|base| hash64(base.as_bytes()));
        let defaults = base.and_then(|base| self.albedos.get(&base)).map(Vec::as_slice).unwrap_or_default();
        let mut found = Vec::new();
        if let (Some(character), Some(base)) = (character(model), base) {
            let wrinkles = self.wrinkles.get(&hash64(model.as_bytes())).copied().unwrap_or(0);
            found = own_faces(&self.character_looks(character), base, wrinkles, defaults);
        }
        found.extend(self.albedos.get(&hash64(model.as_bytes())).into_iter().flatten());
        found.extend(defaults);
        found
    }

    /// The looks in the kit of a named character (`cs_raul`).
    fn character_looks(&self, character: &str) -> Vec<Look> {
        let file = format!("{character}.#kit");
        let read = || {
            let kits = self.kits.as_ref()?;
            let entries = kits.entries().ok()?;
            let named = |e| kits.entry_name(e).rsplit('/').next().is_some_and(|name| name.eq_ignore_ascii_case(&file));
            let (system, graphics) = crate::rpf9::resource(kits, entries.iter().position(named)?).ok()?;
            let version = rage_formats::meta::VERSION_RDR2;
            let kit = rage_formats::meta::parse(&rage_resource::Resource { version, system, graphics }).ok()?;
            Some(looks(&kit))
        };
        read().unwrap_or_default()
    }
}

/// The colour pictures per model, the most used first (of equally used ones
/// the first in the file).
fn by_use(looks: &[Look]) -> HashMap<u64, Vec<u64>> {
    let mut counted: HashMap<u64, Vec<(u64, usize)>> = HashMap::new();
    for look in looks {
        let albedos = counted.entry(look.model).or_default();
        match albedos.iter_mut().find(|(albedo, _)| *albedo == look.albedo) {
            Some((_, uses)) => *uses += 1,
            None => albedos.push((look.albedo, 1)),
        }
    }
    let ordered = counted.into_iter().map(|(model, mut albedos)| {
        albedos.sort_by_key(|(_, uses)| std::cmp::Reverse(*uses));
        (model, albedos.into_iter().map(|(albedo, _)| albedo).collect())
    });
    ordered.collect()
}

/// The faces of a named character from the looks of its kit: the one with
/// the wrinkles of the head (`wrinkles`, 0: unknown), then the others on the
/// base head that are not the faces everyone can wear (`defaults`).
fn own_faces(looks: &[Look], base: u64, wrinkles: u64, defaults: &[u64]) -> Vec<u64> {
    let matching = looks.iter().filter(|look| wrinkles != 0 && look.wrinkles == wrinkles);
    let others = looks.iter().filter(|look| look.model == base && !defaults.contains(&look.albedo));
    let mut faces: Vec<u64> = matching.chain(others).map(|look| look.albedo).collect();
    let mut seen = Vec::new();
    faces.retain(|face| {
        !seen.contains(face) && {
            seen.push(*face);
            true
        }
    });
    faces
}

/// A number of `size` bytes per pair of a map of the root struct: the
/// member `member` of the pair's value.
fn numbers<'a>(file: &'a Psin<'a>, map: u32, member: u32, size: usize) -> impl Iterator<Item = (u64, u64)> + 'a {
    let map = file.root_map(map).unwrap_or_default();
    let at = map.value_type.and_then(|kind| file.member_offset(kind, member));
    map.pairs.into_iter().filter_map(move |(key, value)| {
        let value = value.get(at?..)?;
        Some((key, if size == 8 { value.u64_at(0)? } else { u64::from(value.u32_at(0)?) }))
    })
}

/// The named character a model belongs to: `cs_raul` for
/// `cs_raul_head_mr1_lat_000_m_full`.
fn character(model: &str) -> Option<&str> {
    model.starts_with("cs_").then(|| model.find("_head_")).flatten().map(|at| &model[..at])
}

/// The base head of a head's kind: `head_mr1_base_000_m_full` for
/// `head_mr1_cau_116_m_full` and for `cs_raul_head_mr1_lat_000_m_full`.
fn base_head(model: &str) -> Option<String> {
    let rest = model.strip_prefix("head_").or_else(|| model.split_once("_head_").map(|(_, rest)| rest))?;
    let kind = rest.split('_').next().filter(|kind| !kind.is_empty())?;
    Some(format!("head_{kind}_base_000_m_full"))
}

/// The skins of a game; read on first use and kept.
pub fn skins(game: &Path) -> Arc<Skins> {
    static KNOWN: OnceLock<Mutex<HashMap<PathBuf, Arc<Skins>>>> = OnceLock::new();
    let mut known = KNOWN.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    Arc::clone(
        known.entry(game.to_path_buf()).or_insert_with(|| Arc::new(rage_rpf::in_own_threads(|| Skins::build(game)))),
    )
}

#[cfg(test)]
mod tests;
