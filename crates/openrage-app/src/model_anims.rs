//! The animations a model has, as the game's own data links them, instead of
//! guessing from names:
//!
//! - Peds (GTA V `peds.ymt`/`peds.meta`, RDR2 `metapeds.ymt`): the ped's
//!   `ClipDictionaryName` and its clip sets (`MovementClipSet`, …), which
//!   `clip_sets.ymt`/`clip_sets.xml` turn into clip dictionaries.
//! - Vehicles (`vehicles.meta`): the convertible roof, `animConvRoofDictName`
//!   with the clip `animConvRoofName`. Doors, wheels and the rest are moved by
//!   the game itself; the clips of `vehiclelayouts.meta` move the peds
//!   getting in, not the vehicle.
//! - Props (`.ytyp` archetypes): `clipDictionary`, whose clip is named after
//!   the archetype.
//!
//! Names here are the game's: GTA V spells most of them out, RDR2 gives
//! hashes (`hash_322DBB3B`).

use std::collections::HashMap;

use rage_core::hash::joaat;

mod game;

pub use game::{ModelRef, lookup};

#[cfg(test)]
mod tests;

/// One clip dictionary the game's data links to a model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// The dictionary's name as the data gives it (`move_m@generic`; RDR2: `hash_322DBB3B`).
    pub dictionary: String,
    /// The clip the data names, if it names one.
    pub clip: Option<String>,
    /// Where the link comes from: file and field (`peds.ymt · MovementClipSet move_m@hipster@a`).
    pub source: String,
    /// Virtual path of the dictionary, once found in the game's files.
    pub vpath: Option<String>,
}

impl Link {
    fn new(dictionary: &str, clip: Option<&str>, source: String) -> Link {
        Link { dictionary: dictionary.to_owned(), clip: clip.map(str::to_owned), source, vpath: None }
    }
}

/// What the game's data links to a model.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Linked {
    /// The links, the default (what the game loads with the model) first.
    pub links: Vec<Link>,
    /// Why there are none, or what could not be found.
    pub note: String,
}

/// Whether a value of the data names nothing (`NULL`, `CLIP_SET_ID_INVALID`, empty).
fn is_none(value: &str) -> bool {
    let v = value.trim();
    v.is_empty() || v.eq_ignore_ascii_case("null") || v.eq_ignore_ascii_case("clip_set_id_invalid")
}

/// The hash of a name of the data: `hash_8A1EB560` as it is, else `joaat`.
pub fn name_hash(name: &str) -> u32 {
    name.strip_prefix("hash_").and_then(|h| u32::from_str_radix(h, 16).ok()).unwrap_or_else(|| joaat(name))
}

/// The text of the child element `tag` of `node`, trimmed.
fn child_text<'a>(node: roxmltree::Node<'a, '_>, tag: &str) -> Option<&'a str> {
    node.children().find(|c| c.has_tag_name(tag)).and_then(|c| c.text()).map(str::trim)
}

/// The texts of the `<Item>`s of the child element `tag` of `node`.
fn child_items<'a>(node: roxmltree::Node<'a, '_>, tag: &str) -> Vec<&'a str> {
    node.children()
        .filter(|c| c.has_tag_name(tag))
        .flat_map(|c| c.children().filter(|i| i.has_tag_name("Item")))
        .filter_map(|i| i.text().map(str::trim))
        .collect()
}

/// The `<Item>`s of the root's child lists named `list` (any case).
fn root_items<'a, 'i>(doc: &'a roxmltree::Document<'i>, list: &str) -> Vec<roxmltree::Node<'a, 'i>> {
    doc.root_element()
        .children()
        .filter(|c| c.tag_name().name().eq_ignore_ascii_case(list))
        .flat_map(|l| l.children().filter(|c| c.has_tag_name("Item")))
        .collect()
}

/// A clip set: the dictionaries it plays from and the set to use for what it lacks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct ClipSet {
    dictionaries: Vec<String>,
    fallback: Option<String>,
}

/// The clip sets of `clip_sets.ymt` and `clip_sets.xml` files, by the hash of their name.
#[derive(Debug, Clone, Default)]
pub struct ClipSets {
    sets: HashMap<u32, ClipSet>,
}

/// RDR2's field for the dictionaries of a clip set (its name is not known).
const RDR2_SET_DICTIONARIES: &str = "hash_AEB86663";

impl ClipSets {
    /// Adds the sets of a clip set file (as XML); later files replace sets of the same name.
    pub fn add_xml(&mut self, xml: &str) {
        let Ok(doc) = roxmltree::Document::parse(xml) else { return };
        for item in root_items(&doc, "clipSets") {
            let Some(key) = item.attribute("key") else { continue };
            let mut dictionaries: Vec<String> = child_text(item, "clipDictionaryName")
                .into_iter()
                .chain(child_items(item, RDR2_SET_DICTIONARIES))
                .filter(|d| !is_none(d))
                .map(str::to_owned)
                .collect();
            dictionaries.dedup();
            let fallback = child_text(item, "fallbackId").filter(|f| !is_none(f)).map(str::to_owned);
            self.sets.insert(name_hash(key), ClipSet { dictionaries, fallback });
        }
    }

    /// How many sets there are.
    pub fn len(&self) -> usize {
        self.sets.len()
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.sets.is_empty()
    }

    /// The dictionaries of the set `name` and of its fallbacks, each with the
    /// set it comes from (`None`: there is no such set).
    pub fn dictionaries(&self, name: &str) -> Option<Vec<(String, String)>> {
        let mut out: Vec<(String, String)> = Vec::new();
        let mut current = name.to_owned();
        let mut seen = Vec::new();
        while let Some(set) = self.sets.get(&name_hash(&current)) {
            seen.push(name_hash(&current));
            out.extend(set.dictionaries.iter().map(|d| (d.clone(), current.clone())));
            match &set.fallback {
                Some(f) if !seen.contains(&name_hash(f)) => current = f.clone(),
                _ => break,
            }
        }
        (!seen.is_empty()).then_some(out)
    }
}

/// The fields of a ped definition that link clips: the ped's own dictionary,
/// then the clip sets it moves, gestures and falls with.
const PED_FIELDS: [&str; 6] = [
    "ClipDictionaryName",
    "MovementClipSet",
    "MovementClipSets",
    "StrafeClipSet",
    "DefaultGestureClipSet",
    "FullBodyDamageClipSet",
];

/// A ped's animation fields: field and value, in [`PED_FIELDS`] order (a
/// list field gives one pair per item).
pub type PedFields = Vec<(String, String)>;

/// The peds of a `peds.ymt`, `peds.meta` or RDR2 `metapeds.ymt` (as XML):
/// name (lower case) → its animation fields.
pub fn parse_peds(xml: &str) -> HashMap<String, PedFields> {
    let Ok(doc) = roxmltree::Document::parse(xml) else { return HashMap::new() };
    root_items(&doc, "InitDatas")
        .into_iter()
        .filter_map(|item| {
            let name = child_text(item, "Name")?.to_ascii_lowercase();
            Some((name, ped_fields(item)))
        })
        .collect()
}

fn ped_fields(item: roxmltree::Node) -> PedFields {
    let mut out = Vec::new();
    for field in PED_FIELDS {
        let values: Vec<&str> = match child_text(item, field) {
            Some(v) if !v.is_empty() => vec![v],
            _ => child_items(item, field),
        };
        out.extend(values.into_iter().filter(|v| !is_none(v)).map(|v| (field.to_owned(), v.to_owned())));
    }
    out
}

/// The links of a ped from its fields; `file` names the file that defines it.
/// Clip sets that `sets` does not know are given in the second list.
pub fn ped_links(fields: &PedFields, sets: &ClipSets, file: &str) -> (Vec<Link>, Vec<String>) {
    let mut links: Vec<Link> = Vec::new();
    let mut unknown = Vec::new();
    for (field, value) in fields {
        if field == "ClipDictionaryName" {
            links.push(Link::new(value, None, format!("{file} · {field}")));
            continue;
        }
        let Some(dictionaries) = sets.dictionaries(value) else {
            unknown.push(value.clone());
            continue;
        };
        for (dictionary, set) in dictionaries {
            let via = if set == *value { String::new() } else { format!(" → fallback {set}") };
            links.push(Link::new(&dictionary, None, format!("{file} · {field} {value}{via}")));
        }
    }
    dedup_links(&mut links);
    (links, unknown)
}

/// Keeps the first link to each dictionary.
fn dedup_links(links: &mut Vec<Link>) {
    let mut seen = std::collections::HashSet::new();
    links.retain(|l| seen.insert(name_hash(&l.dictionary)));
}

/// A vehicle of `vehicles.meta`: its convertible roof (dictionary and clip), if it has one.
pub type Roof = Option<(String, String)>;

/// The vehicles of a `vehicles.meta` (as XML): model name (lower case) → its roof.
pub fn parse_vehicles(xml: &str) -> HashMap<String, Roof> {
    let Ok(doc) = roxmltree::Document::parse(xml) else { return HashMap::new() };
    root_items(&doc, "InitDatas")
        .into_iter()
        .filter_map(|item| {
            let model = child_text(item, "modelName")?.to_ascii_lowercase();
            let dictionary = child_text(item, "animConvRoofDictName").filter(|d| !is_none(d));
            let clip = child_text(item, "animConvRoofName").filter(|c| !is_none(c));
            Some((model, dictionary.zip(clip).map(|(d, c)| (d.to_owned(), c.to_owned()))))
        })
        .collect()
}

/// The link of a vehicle's roof; `file` names the file that defines it.
pub fn roof_link(roof: &Roof, file: &str) -> Option<Link> {
    let (dictionary, clip) = roof.as_ref()?;
    Some(Link::new(dictionary, Some(clip), format!("{file} · animConvRoofDictName")))
}

/// The link the archetype `model` of a `.ytyp` (as XML) has: its
/// `clipDictionary`, playing the clip named after it. `file` names the `.ytyp`.
pub fn archetype_link(xml: &str, model: &str, file: &str) -> Option<Link> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let hash = joaat(model);
    let item = root_items(&doc, "archetypes")
        .into_iter()
        .find(|i| child_text(*i, "name").is_some_and(|n| name_hash(n) == hash))?;
    let dictionary = child_text(item, "clipDictionary").filter(|d| !is_none(d))?;
    Some(Link::new(dictionary, Some(model), format!("{file} · clipDictionary")))
}

/// Which of the copies of a dictionary the game plays for a model at `model`:
/// one in the model's own archive, else the newest (updates and their
/// patches win).
pub fn pick_copy<'a>(copies: &'a [String], model: &str) -> Option<&'a String> {
    let folder = model.rsplit_once('/').map_or("", |(d, _)| d).to_ascii_lowercase();
    copies.iter().max_by_key(|v| {
        let lower = v.to_ascii_lowercase();
        let beside = !folder.is_empty() && lower.rsplit_once('/').is_some_and(|(d, _)| d == folder);
        (beside, lower.starts_with("update/"), lower.len())
    })
}

/// The name of a model file without folder, extension and level of detail
/// (`…/prop_windmill_01.yft` → `prop_windmill_01`).
pub fn model_name(vpath: &str) -> String {
    let file = vpath.rsplit('/').next().unwrap_or(vpath);
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
    stem.strip_suffix("_hi").unwrap_or(stem).to_ascii_lowercase()
}
