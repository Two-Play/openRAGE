//! The parts a gun is put together from. The weapon's definition (`weapons.ymt`) has a list of components for each
//! place of the gun and says which of them it comes with; the item of that name in the game's catalogue of items has
//! the component's model. Weapons only the online game has are defined in files that only say here what they are
//! made of ([`finish`]): their components are found by the names of the models, which count the choices for a place (`…_grip1`, `…_grip2`).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use rage_core::hash::joaat;
use rage_formats::drawable::{Drawable, Skeleton};
use rage_formats::ytd::TextureDictionary;
use rayon::prelude::*;
use roxmltree::Node as Xml;

use super::files;
use super::finish::{self, Looks};
use crate::assets::gta6::{child, child_hash, list, value_hash};
use crate::gta6::cache::PerGame;
use crate::gta6::guns::{Placed, place};

/// The weapons' definitions, the catalogues of items (story, online) and the archives with the models, as the end
/// of their paths: the base game and the updates have one each.
pub(crate) const DEFINITIONS: &str = "/packs/base/data/ai/weapons.ymt";
const ITEMS: [&str; 2] = ["/catalog_sp.ymt", "/catalog_mp.ymt"];
const MODELS: &str = "/packs/base/models/weapons.rpf";
/// The online catalogue lies in an archive only its hash is known of.
const ONLINE: &str = "/hash/fdeca54d.rpf";

/// Where else weapons have their models: below the first folder, in archives of the second.
const OTHERS: [(&str, &str); 2] = [("/levels/rdr3/props/", ".rpf"), ("/dlcpacks/", "/hash/")];

/// The type of an item of the catalogue and its field with the model.
const ITEM: &str = "<Item type=\"hash_EDD9A017\"";
const ITEM_MODEL: &str = "model";
/// The group of the items that are weapons.
const WEAPON: &str = "weapon";

/// Every bone a part sits on starts so, and the first bone of the part itself.
const PLACES: (&str, &str) = ("AAP", "WAP");
/// Leather around the stock: nothing a gun comes with.
const EXTRAS: [&str; 1] = ["wrap"];

/// What the game knows of its weapons.
#[derive(Default)]
pub(crate) struct Weapons {
    /// The model of every item by the hash of its name.
    pub items: HashMap<u32, u32>,
    /// The items that are weapons, in the order of the catalogue.
    pub weapons: Vec<u32>,
    /// The components each weapon comes with and the bones they sit on.
    defaults: HashMap<u32, Vec<(u32, u32)>>,
    /// What each is made of.
    looks: Looks,
    /// The files of the weapon models by the hash of their name, in the order the game reads them.
    pub models: HashMap<u32, Vec<String>>,
}

/// The weapons of a game; read on first use and kept.
pub(crate) fn weapons(game: &Path) -> Arc<Weapons> {
    static KNOWN: PerGame<Weapons> = PerGame::new();
    KNOWN.get(game, || Weapons::read(game), |w| !w.models.is_empty())
}

impl Weapons {
    fn read(game: &Path) -> Self {
        let inside = |path: &str| path.ends_with(MODELS) || path.ends_with("/catalog_sp.rpf") || path.ends_with(ONLINE);
        let is_materials = |path: &str| finish::MATERIALS.iter().any(|end| path.ends_with(end));
        let wanted = |path: &str| {
            finish::may_have_looks(path)
                || path.ends_with(DEFINITIONS)
                || ITEMS.iter().any(|end| path.ends_with(end))
                || is_materials(path)
                || is_model(path)
        };
        let mut out = Self::default();
        let found = files::find(game, &inside, &wanted);
        let look: Vec<bool> = found.par_iter().map(finish::has_looks).collect();
        for (file, has_looks) in found.into_iter().zip(look) {
            let lower = file.path.to_ascii_lowercase();
            if has_looks {
                file.xml().into_iter().for_each(|xml| out.add_looks(&xml));
            } else if finish::may_have_looks(&lower) && !is_materials(&lower) {
                // One of the many files only a hash is known of.
                continue;
            } else if is_model(&lower) {
                out.models.entry(hash_of(&lower)).or_default().push(file.path);
            } else if let Some(xml) = file.xml() {
                if lower.ends_with(DEFINITIONS) {
                    out.add_defaults(&xml);
                } else if is_materials(&lower) {
                    out.looks.add_materials(&xml);
                } else {
                    out.add_items(&xml);
                }
            }
        }
        out.find_other_models(game);
        out
    }

    /// Lanterns, cameras and what the online game added later are among the props and in the packs' own archives.
    fn find_other_models(&mut self, game: &Path) {
        let models = self.weapons.iter().filter_map(|weapon| self.items.get(weapon));
        let missing: HashSet<u32> = models.filter(|model| !self.models.contains_key(model)).copied().collect();
        if missing.is_empty() {
            return;
        }
        let inside = |path: &str| OTHERS.iter().any(|(pack, folder)| path.contains(pack) && path.contains(folder));
        let wanted = |path: &str| has_model_ending(path) && missing.contains(&hash_of(path));
        for file in files::find(game, &inside, &wanted) {
            self.models.entry(hash_of(&file.path)).or_default().push(file.path);
        }
    }

    /// The items of a catalogue. It has tens of thousands of lines for each thing needed here: it is not read as a document.
    fn add_items(&mut self, xml: &str) {
        for item in xml.split(ITEM).skip(1) {
            let text = |tag: &str| {
                let (_, rest) = item.split_once(&format!("<{tag}>"))?;
                Some(rest.split_once('<')?.0.trim())
            };
            let Some(key) = text("key").map(value_hash) else { continue };
            if text("group").map(value_hash) == Some(joaat(WEAPON)) && !self.weapons.contains(&key) {
                self.weapons.push(key);
            }
            // An item without a model has an empty element.
            let own = item.find("</Item>\n   <Item").map_or(item, |end| &item[..end]);
            // The XML has the field as `hash_6C42F444`, or `MODEL` once some file of the game is known by that name.
            let model = own
                .split("\n    <")
                .filter_map(|field| field.split_once('>'))
                .find(|(tag, _)| value_hash(tag) == joaat(ITEM_MODEL));
            if let Some((model, _)) = model.and_then(|(_, rest)| rest.split_once('<')) {
                self.items.insert(key, value_hash(model.trim()));
            }
        }
    }

    fn add_looks(&mut self, xml: &str) {
        if let Ok(doc) = roxmltree::Document::parse(xml) {
            self.looks.add_looks(&doc, definitions(&doc));
        }
    }

    fn add_defaults(&mut self, xml: &str) {
        let Ok(doc) = roxmltree::Document::parse(xml) else { return };
        self.looks.add_looks(&doc, definitions(&doc));
        for weapon in definitions(&doc) {
            if let Some(name) = child_hash(weapon, "Name") {
                self.defaults.insert(
                    name,
                    components(weapon).filter(|c| c.default).map(|c| (c.name, value_hash(&c.bone))).collect(),
                );
            }
        }
    }

    /// The names (as hashes) of the models of the parts the weapon comes with, and the bones they sit on; 0 where
    /// only the part itself says it.
    fn parts_of(&self, weapon: u32, model: u32) -> Vec<(u32, u32)> {
        match self.defaults.get(&weapon) {
            Some(parts) => parts.iter().filter_map(|(part, bone)| Some((*self.items.get(part)?, *bone))).collect(),
            None => self.numbered(model).into_iter().map(|part| (part, 0)).collect(),
        }
    }

    /// The first of the models for each place of a gun, by their names.
    fn numbered(&self, model: u32) -> Vec<u32> {
        let stem = |hash: &u32| self.models.get(hash).and_then(|m| m.last()).map(|path| stem(path));
        let Some(gun) = stem(&model) else { return Vec::new() };
        let mut first: BTreeMap<String, (String, u32)> = BTreeMap::new();
        for hash in self.models.keys() {
            let Some(name) = stem(hash) else { continue };
            let Some(part) = name.strip_prefix(&format!("{gun}_")) else { continue };
            let place = part.trim_end_matches(|c: char| c.is_ascii_digit()).to_owned();
            if EXTRAS.contains(&place.as_str()) || is_other_size(&name) {
                continue;
            }
            let chosen = first.entry(place).or_insert_with(|| (name.clone(), *hash));
            if name < chosen.0 {
                *chosen = (name, *hash);
            }
        }
        first.into_values().map(|(_, hash)| hash).collect()
    }

    /// The files of the parts of the gun with this model: those of `weapon`, else of the weapon with that model that
    /// has the most. With the bones they sit on.
    fn part_files(&self, model: u32, weapon: Option<u32>) -> Vec<(&String, u32)> {
        let of_model = || self.weapons.iter().copied().filter(|w| self.items.get(w) == Some(&model));
        let parts = match weapon {
            Some(weapon) => self.parts_of(weapon, model),
            None => {
                let mut best = Vec::new();
                for parts in of_model().map(|weapon| self.parts_of(weapon, model)) {
                    if parts.len() > best.len() {
                        best = parts;
                    }
                }
                best
            }
        };
        let parts = parts.iter().filter(|(part, _)| *part != model);
        parts.filter_map(|(part, bone)| Some((self.models.get(part)?.last()?, *bone))).collect()
    }
}

/// Gives a gun and its parts the materials they are made of: those of `weapon` (the hash of its name), or of the
/// first weapon with this model.
pub(crate) fn dress(
    game: &Path,
    model: &str,
    weapon: Option<u32>,
    drawables: &mut [(String, Drawable)],
    external: &mut Vec<(String, TextureDictionary)>,
) {
    let known = weapons(game);
    let model = joaat(&model.to_ascii_lowercase());
    let of_model = known.weapons.iter().filter(|weapon| known.items.get(weapon) == Some(&model));
    if let Some(sections) = weapon.iter().chain(of_model).find_map(|weapon| known.looks.of(*weapon)) {
        finish::dress(&known.looks, sections, drawables, external);
    }
}

/// The weapons' definitions in their file.
pub(crate) fn definitions<'a, 'i>(doc: &'a roxmltree::Document<'i>) -> impl Iterator<Item = Xml<'a, 'i>> {
    doc.descendants().filter(|n| n.attribute("type") == Some("CWeaponInfo"))
}

/// Something that may be fixed to a weapon.
pub(crate) struct Component {
    pub name: u32,
    /// The bone it sits on.
    pub bone: String,
    /// Whether the weapon comes with it.
    pub default: bool,
}

pub(crate) fn components(weapon: Xml) -> impl Iterator<Item = Component> {
    list(weapon, "AttachPoints").into_iter().flat_map(|point| {
        let bone = child(point, "AttachBone").and_then(|b| b.text()).unwrap_or_default().trim().to_owned();
        list(point, "Components").into_iter().filter_map(move |component| {
            Some(Component {
                name: child_hash(component, "Name")?,
                bone: bone.clone(),
                default: child(component, "Default")?.attribute("value") == Some("true"),
            })
        })
    })
}

/// A model a weapon or a part of one may have, by its lower-case path.
fn is_model(path: &str) -> bool {
    path.contains(&format!("{MODELS}/")) && has_model_ending(path) && !is_other_size(&stem(path))
}

/// The closer or farther version of a model.
fn is_other_size(stem: &str) -> bool {
    stem.ends_with("_hi") || stem.contains("_slod")
}

/// The name of the file without its ending, in lower case.
fn stem(path: &str) -> String {
    let file = path.rsplit('/').next().unwrap_or(path);
    file.split('.').next().unwrap_or(file).to_ascii_lowercase()
}

fn has_model_ending(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    path.ends_with(".ydr") || path.ends_with(".yft")
}

/// The hash of a model's name; a file whose name is not known is called by it, in the folder `hash`.
fn hash_of(path: &str) -> u32 {
    let stem = stem(path);
    let unnamed = path.rsplit('/').nth(1).is_some_and(|folder| folder == "hash" && stem.len() == 8);
    u32::from_str_radix(&stem, 16).ok().filter(|_| unnamed).unwrap_or_else(|| joaat(&stem))
}

/// The parts of the gun whose model is `stem`, in their places on it: those `weapon` comes with (the hash of its
/// name), or what a gun with this model comes with. None for what is no gun.
pub(crate) fn parts(game: &Path, model: &str, gun: &Drawable, weapon: Option<u32>) -> Vec<Placed> {
    let Some(skeleton) = &gun.skeleton else { return Vec::new() };
    let known = weapons(game);
    let read = |(path, bone): (&String, u32)| {
        let res = crate::models::read_rdr2(game, path).ok()?;
        let mut part = rage_formats::drawable::parse_ydr_rdr2(&res).ok()?;
        name_place(&mut part, skeleton, bone);
        Some((stem(path), part))
    };
    let files = known.part_files(joaat(&model.to_ascii_lowercase()), weapon);
    // A strap of cloth is a file of its own kind, which hangs only in the game.
    let parts = files.into_iter().filter(|(path, _)| path.to_ascii_lowercase().ends_with(".ydr")).filter_map(read);
    place(skeleton, parts.collect(), PLACES)
}

/// The first bone of some parts is not called by the place they sit on. The weapon's definition says the bone of the
/// gun: the part gets the name that fits it.
fn name_place(part: &mut Drawable, gun: &Skeleton, place: u32) {
    let (own, on) = PLACES;
    let Some(first) = part.skeleton.as_mut().and_then(|s| s.bones.first_mut()) else { return };
    if first.name.starts_with(own) {
        return;
    }
    if let Some(bone) = gun.bones.iter().find_map(|b| b.name.strip_prefix(on).filter(|_| joaat(&b.name) == place)) {
        first.name = format!("{own}{bone}");
    }
}

/// Whether the file is a weapon model, by its archive.
pub(crate) fn is_weapon(archive: &str) -> bool {
    archive.to_ascii_lowercase().replace('\\', "/").ends_with("weapons.rpf")
}

#[cfg(test)]
mod tests;
