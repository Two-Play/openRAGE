//! Peds of GTA V: people and animals as `peds.ymt` (base game) and the DLC
//! packs' `peds.meta` define them, with their models: a drawable dictionary
//! (`.ydd`) of components, or for streamed peds (story and online
//! characters) a fragment (`.yft`) with a folder of components next to it.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use rage_crypto::GtaVKeys;
use rage_rpf::{EntryId, Rpf7};

use super::vehicles::{Fields, item_fields, value};
use super::{Asset, Category, scan};

/// The peds a `peds.ymt` or `peds.meta` (as XML) defines, with their fields.
pub fn parse_peds_meta(xml: &str) -> Vec<Fields> {
    let Ok(doc) = roxmltree::Document::parse(xml) else { return Vec::new() };
    doc.root_element()
        .children()
        .filter(|c| c.has_tag_name("InitDatas"))
        .flat_map(|l| l.children().filter(|c| c.has_tag_name("Item")))
        .map(item_fields)
        .filter(|f| value(f, "Name").is_some())
        .collect()
}

/// The ped types the game's files name by hash only.
const PED_TYPES: [&str; 30] = [
    "PLAYER_0",
    "PLAYER_1",
    "PLAYER_2",
    "NETWORK_PLAYER",
    "CIVMALE",
    "CIVFEMALE",
    "COP",
    "GANG_ALBANIAN",
    "GANG_BIKER_1",
    "GANG_BIKER_2",
    "GANG_ITALIAN",
    "GANG_RUSSIAN",
    "GANG_RUSSIAN_2",
    "GANG_IRISH",
    "GANG_JAMAICAN",
    "GANG_AFRICAN_AMERICAN",
    "GANG_KOREAN",
    "GANG_CHINESE_JAPANESE",
    "GANG_PUERTO_RICAN",
    "DEALER",
    "MEDIC",
    "FIREMAN",
    "CRIMINAL",
    "BUM",
    "PROSTITUTE",
    "SPECIAL",
    "MISSION",
    "SWAT",
    "ANIMAL",
    "ARMY",
];

/// `civmale`, `cop`, `player 0`: the ped type in lower case, also when the
/// file names it by hash (`hash_A49E591C`).
pub fn ped_type(value: &str) -> String {
    let hash = value.strip_prefix("hash_").and_then(|h| u32::from_str_radix(h, 16).ok());
    let name = match hash {
        Some(h) => PED_TYPES.iter().find(|t| rage_core::hash::joaat(t) == h).copied().unwrap_or(value),
        None => value,
    };
    name.to_ascii_lowercase().replace('_', " ")
}

/// The kind of ped from the start of its name: `a_c_` animal, `a_` ambient,
/// `s_` service, `g_` gang, `ig_` story, `cs_`/`csb_` cutscene …
pub fn class(name: &str) -> &'static str {
    const PREFIXES: [(&str, &str); 11] = [
        ("a_c_", "animal"),
        ("a_", "ambient"),
        ("s_", "service"),
        ("g_", "gang"),
        ("u_", "unique"),
        ("ig_", "story"),
        ("cs_", "cutscene"),
        ("csb_", "cutscene"),
        ("mp_", "online"),
        ("hc_", "heist crew"),
        ("player_", "player"),
    ];
    let lower = name.to_ascii_lowercase();
    PREFIXES.iter().find(|(p, _)| lower.starts_with(p)).map_or("other", |(_, c)| c)
}

/// A readable name: `a_m_y_hipster_01` → `Hipster 01`, `IG_AcidLabCook` →
/// `Acid Lab Cook` (the codes in front left out).
pub fn title(name: &str) -> String {
    let words: Vec<&str> = name.split('_').filter(|w| !w.is_empty()).collect();
    let codes = words.iter().take_while(|w| is_code(w)).count();
    let words = if codes < words.len() { &words[codes..] } else { &words[..] };
    let parts: Vec<String> = words.iter().flat_map(|w| camel_words(w)).map(|w| capitalised(&w)).collect();
    parts.join(" ")
}

/// The codes at the start of ped names (`a`, `m`, `y`, `cs`, `ig` …).
fn is_code(word: &str) -> bool {
    word.len() <= 1 || ["cs", "csb", "ig", "mp", "hc"].contains(&word.to_ascii_lowercase().as_str())
}

/// `AcidLabCook` → `Acid`, `Lab`, `Cook`; `BallasOG` → `Ballas`, `OG`.
fn camel_words(word: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut previous_lower = false;
    for c in word.chars() {
        if out.is_empty() || (previous_lower && c.is_ascii_uppercase()) {
            out.push(String::new());
        }
        out.last_mut().expect("a word").push(c);
        previous_lower = c.is_ascii_lowercase();
    }
    out
}

fn capitalised(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map(|c| c.to_ascii_uppercase().to_string() + chars.as_str()).unwrap_or_default()
}

/// What the archives hold for the ped list.
#[derive(Default)]
pub struct Found {
    /// `peds.ymt`/`peds.meta` files: virtual path and entries, in reading order.
    pub metas: Vec<(String, Vec<Fields>)>,
    /// Name (lower case) → virtual paths of its `.ydd`, in reading order.
    pub dictionaries: HashMap<String, Vec<String>>,
    /// Name (lower case) → virtual paths of its `.yft`, in reading order.
    pub fragments: HashMap<String, Vec<String>>,
}

impl Found {
    fn merge(&mut self, other: Found) {
        self.metas.extend(other.metas);
        scan::merge_models(&mut self.dictionaries, other.dictionaries);
        scan::merge_models(&mut self.fragments, other.fragments);
    }

    /// The model files of a ped: its drawable dictionaries if it has any,
    /// else its fragments (streamed peds).
    fn models(&self, name: &str) -> Option<&Vec<String>> {
        let lower = name.to_ascii_lowercase();
        self.dictionaries.get(&lower).or_else(|| self.fragments.get(&lower))
    }

    /// The peds, later definitions replacing earlier ones, sorted by name.
    pub fn peds(&self) -> Vec<Asset> {
        let mut by_name: HashMap<String, Asset> = HashMap::new();
        for (path, entries) in &self.metas {
            for fields in entries {
                let p = ped(fields.clone(), path, self);
                by_name.insert(p.name.to_ascii_lowercase(), p);
            }
        }
        let mut out: Vec<Asset> = by_name.into_values().collect();
        out.sort_by_key(|p| p.name.to_ascii_lowercase());
        out
    }
}

/// A ped from its fields and the models found.
pub fn ped(fields: Fields, meta_path: &str, found: &Found) -> Asset {
    let name = value(&fields, "Name").unwrap_or_default().to_owned();
    let (model_path, older_models) = scan::newest(found.models(&name).map(Vec::as_slice));
    Asset {
        category: Category::Peds,
        title: title(&name),
        class: class(&name).to_owned(),
        info: value(&fields, "Pedtype").map(ped_type).unwrap_or_default(),
        ids: super::file_rows(model_path.as_ref(), meta_path),
        model_path,
        older_models,
        meta_path: meta_path.to_owned(),
        fields,
        name,
        ..Asset::default()
    }
}

/// A ped model file: a `.ydd` or `.yft` right inside a model archive (the
/// components of streamed peds lie in folders, props in `*_p` dictionaries).
/// The base game keeps those of the cutscenes elsewhere than the others.
pub(super) fn model_file(path: &str) -> Option<(String, bool)> {
    let (file, parent) = scan::file_and_parent(path);
    if !parent.ends_with(".rpf") || !(path.contains("/cdimages/") || parent == "cutspeds.rpf") {
        return None;
    }
    let (stem, ext) = file.rsplit_once('.')?;
    let dictionary = match ext {
        "ydd" => true,
        "yft" => false,
        _ => return None,
    };
    (!stem.ends_with("_p") && !stem.ends_with("_hi")).then(|| (stem.to_owned(), dictionary))
}

fn visit(a: &Rpf7, id: EntryId, path: &str, found: &mut Found) {
    if let Some((stem, dictionary)) = model_file(path) {
        let list = if dictionary { &mut found.dictionaries } else { &mut found.fragments };
        list.entry(stem).or_default().push(path.to_owned());
        return;
    }
    let (file, _) = scan::file_and_parent(path);
    if (file == "peds.ymt" || file == "peds.meta")
        && let Some(xml) = scan::xml(a, id)
    {
        found.metas.push((path.to_owned(), parse_peds_meta(&xml)));
    }
}

/// The peds of the GTA V game in `game_dir`, sorted by name.
pub fn catalogue(game_dir: &Path, keys: Option<Arc<GtaVKeys>>) -> Vec<Asset> {
    crate::progress::set("Reading the peds", 0, 0);
    let mut found = Found::default();
    for part in scan::archives(game_dir, keys, &visit) {
        found.merge(part);
    }
    crate::progress::clear();
    found.peds()
}
