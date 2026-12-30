//! Weapons of Red Dead Redemption 2: the items of the game's catalogue of items that are weapons and have a model,
//! with their definitions from `weapons.ymt`. The online game's are only in the catalogue.

use std::collections::HashMap;
use std::path::Path;

use roxmltree::{Document, Node as Xml};

use super::super::gta6::{Names, child, child_hash, list, value_hash};
use super::super::vehicles::{Fields, item_fields, value};
use super::super::weapons::stats;
use super::super::{Asset, Category, enum_label, file_rows, scan};
use super::{LANGUAGE, TEXTS, add_texts, files_ending};
use crate::rdr2::guns::{self, DEFINITIONS, Weapons};

/// Lists of the game that spell the names of its weapons.
const LISTS: [&str; 3] =
    ["/data/ai/loadouts.meta", "/data/ai/weaponanimations/default.meta", "/data/progression/compendium.meta"];
/// How the name of a weapon starts, of a group of weapons, of a kind of damage.
const NAME: &str = "weapon_";
const GROUP: &str = "GROUP_";

/// The groups; the definitions name them by hash only.
const GROUPS: [&str; 15] = [
    "GROUP_UNARMED",
    "GROUP_MELEE",
    "GROUP_THROWN",
    "GROUP_BOW",
    "GROUP_LASSO",
    "GROUP_FISHINGROD",
    "GROUP_HELD",
    "GROUP_PETROLCAN",
    "GROUP_REVOLVER",
    "GROUP_PISTOL",
    "GROUP_REPEATER",
    "GROUP_RIFLE",
    "GROUP_SNIPER",
    "GROUP_SHOTGUN",
    "GROUP_HEAVY",
];
/// The bones parts sit on, which are named by hash, too.
const PLACES: [&str; 9] =
    ["WAPGrip", "WAPBarrel", "WAPSight1", "WAPClip", "WAPStrap", "WAPStrap2", "WAPWrap1", "WAPScope", "WAPMisc"];

/// A weapon's fields with what it shoots, what a magazine holds and how far it reaches; the size of a magazine.
const AMMO: &str = "hash_4B22373A";
const CLIPS: &str = "hash_6D43951C";
const RANGES: &str = "hash_3EECC1F9";
const CLIP_SIZE: &str = "hash_D1E4788A";

/// A weapon as `weapons.ymt` defines it.
#[derive(Default)]
struct Definition {
    path: String,
    fields: Fields,
    /// The parts that fit and the bones they sit on.
    components: Vec<(u32, String)>,
}

pub(super) fn catalogue(game_dir: &Path) -> Vec<Asset> {
    let known = guns::weapons(game_dir);
    let mut names = Names::default();
    GROUPS.iter().chain(&PLACES).for_each(|name| names.add(name));
    let mut texts = HashMap::new();
    let mut definitions = HashMap::new();
    let ends: Vec<&str> = LISTS.into_iter().chain([DEFINITIONS, TEXTS]).collect();
    for file in files_ending(game_dir, &[LANGUAGE], &ends) {
        let lower = file.path.to_ascii_lowercase();
        if lower.ends_with(TEXTS) {
            add_texts(&file, &mut texts);
        } else if let Some(xml) = file.xml() {
            if lower.ends_with(DEFINITIONS) {
                definitions.extend(parse(&xml, &file.path));
            } else {
                spelled(&xml).for_each(|name| names.add(&name));
            }
        }
    }
    let mut list: Vec<Asset> = known
        .weapons
        .iter()
        .filter_map(|weapon| asset(*weapon, definitions.get(weapon), &known, &names, &texts))
        .collect();
    list.sort_by_key(|w| w.name.to_ascii_lowercase());
    list
}

/// The names of weapons in a text.
fn spelled(text: &str) -> impl Iterator<Item = String> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|word| word.len() > NAME.len() && word.is_char_boundary(NAME.len()))
        .filter(|word| word[..NAME.len()].eq_ignore_ascii_case(NAME))
        .map(str::to_ascii_uppercase)
}

fn parse(xml: &str, path: &str) -> HashMap<u32, Definition> {
    let Ok(doc) = Document::parse(xml) else { return HashMap::new() };
    let read = |weapon: Xml| {
        let mut fields = item_fields(weapon);
        fields.extend(numbers(weapon));
        let components = guns::components(weapon).map(|c| (c.name, c.bone)).collect();
        Some((child_hash(weapon, "Name")?, Definition { path: path.to_owned(), fields, components }))
    };
    guns::definitions(&doc).filter_map(read).collect()
}

/// The numbers of a weapon by the names they have in GTA V, where they are not further down.
fn numbers(weapon: Xml) -> Fields {
    let first = |name| list(weapon, name).into_iter().next();
    let number = |node: Option<Xml>, field: &str| Some(child(node?, field)?.attribute("value")?.to_owned());
    let kind = first(AMMO).and_then(|ammo| child(ammo, "DamageType")?.text().map(|t| t.trim().to_owned()));
    [
        ("Damage", number(first(AMMO), "Damage")),
        ("DamageType", kind),
        ("ClipSize", number(first(CLIPS), CLIP_SIZE)),
        ("WeaponRange", number(child(weapon, RANGES), "WeaponRange")),
    ]
    .into_iter()
    .filter_map(|(name, value)| Some((name.to_owned(), value?)))
    .collect()
}

/// A weapon, if it has a model (a fist and a bite are weapons to the game, too).
fn asset(
    weapon: u32,
    definition: Option<&Definition>,
    known: &Weapons,
    names: &Names,
    texts: &HashMap<u32, String>,
) -> Option<Asset> {
    let model = *known.items.get(&weapon)?;
    let (model_path, older_models) = scan::newest(known.models.get(&model).map(Vec::as_slice));
    let model_path = model_path?;
    let (meta_path, fields, components) = match definition {
        Some(d) => (d.path.clone(), names.named(d.fields.clone()), d.components.as_slice()),
        None => Default::default(),
    };
    let name = names.of(weapon);
    let group = value(&fields, "Group").filter(|g| value_hash(g) != 0 && !g.starts_with("hash_"));
    Some(Asset {
        category: Category::Weapons,
        title: texts.get(&weapon).cloned().unwrap_or_else(|| name.clone()),
        class: group.map_or_else(|| group_of(&model_path), |g| enum_label(g, GROUP)),
        info: value(&fields, "DamageType").and_then(damage).unwrap_or_default(),
        ids: file_rows(Some(&model_path), &meta_path),
        stats: stats(&fields),
        extra: components
            .iter()
            .map(|(part, bone)| (names.of(known.items.get(part).copied().unwrap_or(*part)), names.of(value_hash(bone))))
            .collect(),
        model_path: Some(model_path),
        older_models,
        meta_path,
        fields,
        name,
        ..Asset::default()
    })
}

/// The kind of damage as a label; none for one only its hash is known of (what is thrown or shot with a bow).
fn damage(kind: &str) -> Option<String> {
    (!kind.starts_with("hash_")).then(|| enum_label(kind, "")).filter(|label| label != "none")
}

/// The group of a weapon without a definition by its model: `w_revolver_zz01` → `revolver`.
fn group_of(model: &str) -> String {
    let file = model.rsplit('/').next().unwrap_or(model).to_ascii_lowercase();
    let word = file.strip_prefix("w_").and_then(|rest| rest.split('_').next()).unwrap_or_default().to_owned();
    if GROUPS.iter().any(|group| enum_label(group, GROUP) == word) { word } else { "other".to_owned() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kind_of_damage_without_a_name_is_not_shown() {
        assert_eq!(damage("BULLET").as_deref(), Some("bullet"));
        assert_eq!((damage("hash_00C0FFE1"), damage("NONE")), (None, None));
    }
}
