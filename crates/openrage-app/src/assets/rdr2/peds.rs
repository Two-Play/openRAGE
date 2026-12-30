//! Peds of Red Dead Redemption 2: people and animals from `metapeds.ymt`. The model of a ped is the file with its
//! outfits, which the model loading puts together ([`crate::metaped`]).

use std::collections::HashMap;
use std::path::Path;

use rage_core::hash::joaat;

use super::super::gta6::{Names, value_hash};
use super::super::peds::{class as class_of, parse_peds_meta, ped_type, title};
use super::super::vehicles::{Fields, value};
use super::super::{Asset, Category, file_rows, scan};
use super::{File, LANGUAGE, TEXTS, add_texts, files};

const DEFINITIONS: &str = "/packs/base/data/metapeds.ymt";
const OUTFITS: &str = "/packs/base/data/metapeds/metapeds";
const SKELETONS: &str = "/packs/base/models/metaped_fragments.rpf";

/// Where all of this lies in the archives, as far as it is known before the names of the game are collected.
pub(crate) const PED_FILES: [&str; 9] = [
    "packs/base/data/metapeds.ymt",
    "packs/base/data/metapeds/metapeds.rpf",
    "packs/base/data/metapeds/metapeds_asb.rpf",
    "packs/base/data/metapeds/metapeds_rhd.rpf",
    "packs/base/data/metapeds/metapeds_sd.rpf",
    "packs/base/data/metapeds/metapeds_val.rpf",
    "packs/base/models/metaped_fragments.rpf",
    "data/lang/american_rel.rpf",
    "global.yldb",
];

/// A ped's fields with the label of its name for the player and with the skeleton it is built on.
const LABEL: &str = "hash_72595C32";
const SKELETON: &str = "hash_93124EBD";

/// What the archives hold for the list.
#[derive(Default)]
struct Found {
    metas: Vec<(String, Vec<Fields>)>,
    /// The outfit files and the skeletons by the hash of their name, in the order the game reads them.
    outfits: HashMap<u32, Vec<String>>,
    skeletons: HashMap<u32, Vec<String>>,
    texts: HashMap<u32, String>,
}

pub(super) fn catalogue(game_dir: &Path) -> Vec<Asset> {
    let inside = |path: &str| path.contains(OUTFITS) || path.ends_with(SKELETONS) || path.ends_with(LANGUAGE);
    let wanted = |path: &str| path.ends_with(DEFINITIONS) || path.ends_with(TEXTS) || file_name(path).is_some();
    let mut found = Found::default();
    for file in files::find(game_dir, &inside, &wanted) {
        found.add(&file);
    }
    found.peds()
}

impl Found {
    fn add(&mut self, file: &File) {
        let lower = file.path.to_ascii_lowercase();
        if let Some((hash, skeleton)) = file_name(&lower) {
            let to = if skeleton { &mut self.skeletons } else { &mut self.outfits };
            to.entry(hash).or_default().push(file.path.clone());
        } else if lower.ends_with(TEXTS) {
            add_texts(file, &mut self.texts);
        } else if let Some(xml) = file.xml() {
            self.metas.push((file.path.clone(), parse_peds_meta(&xml)));
        }
    }

    /// The peds, later definitions replacing earlier ones, sorted by name.
    fn peds(&self) -> Vec<Asset> {
        let mut by_name: HashMap<u32, Asset> = HashMap::new();
        for (path, entries) in &self.metas {
            for fields in entries {
                if let Some(ped) = self.ped(fields, path) {
                    by_name.insert(ped.hash(), ped);
                }
            }
        }
        let mut out: Vec<Asset> = by_name.into_values().collect();
        out.sort_by_key(|p| p.name.to_ascii_lowercase());
        out
    }

    fn ped(&self, fields: &Fields, meta_path: &str) -> Option<Asset> {
        let fields = Names::default().named(fields.clone());
        let name = value(&fields, "Name")?.to_owned();
        let hash = value_hash(&name);
        let (model_path, older_models) = scan::newest(self.outfits.get(&hash).map(Vec::as_slice));
        let skeleton = value(&fields, SKELETON).and_then(|s| self.skeletons.get(&value_hash(s))?.last());
        let mut ids = file_rows(model_path.as_ref(), meta_path);
        if let Some(skeleton) = skeleton {
            ids.insert(0, ("body".to_owned(), skeleton.clone()));
        }
        let text = value(&fields, LABEL).and_then(|label| self.texts.get(&value_hash(label)));
        Some(Asset {
            category: Category::Peds,
            title: text.cloned().unwrap_or_else(|| title(&name)),
            class: class(&name).to_owned(),
            info: value(&fields, "Pedtype").map(ped_type).unwrap_or_default(),
            ids,
            model_path,
            older_models,
            meta_path: meta_path.to_owned(),
            fields,
            name,
            ..Asset::default()
        })
    }
}

/// The kind of ped from the start of its name: as in GTA V, and horses, by far the most of the animals.
fn class(name: &str) -> &'static str {
    let lower = name.to_ascii_lowercase();
    let own = lower.strip_prefix("mp_").unwrap_or(&lower);
    match own.strip_prefix("a_c_") {
        Some(animal) if animal.starts_with("horse") => "horse",
        Some(_) => "animal",
        None => class_of(&lower),
    }
}

/// The hash of the name of an outfit file or a skeleton (`true`), by its lower-case path; one without a name is
/// called by its hash.
fn file_name(path: &str) -> Option<(u32, bool)> {
    let (folder, file) = path.rsplit_once('/')?;
    let skeleton = folder.contains(SKELETONS);
    let stem = match skeleton {
        true => file.strip_suffix(".yft")?,
        false if folder.contains(OUTFITS) => file.strip_suffix(".ymt")?,
        false => return None,
    };
    let hash = if folder.ends_with("/hash") { u32::from_str_radix(stem, 16).ok()? } else { joaat(stem) };
    Some((hash, skeleton))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found() -> Found {
        let mut found = Found::default();
        for path in [
            "packs_0.rpf/packs/base/data/metapeds/metapeds.rpf/a_c_horse_zz.ymt",
            "update_4.rpf/x64/packs/base/data/metapeds/metapeds.rpf/a_c_horse_zz.ymt",
            "packs_0.rpf/packs/base/data/metapeds/metapeds_zz.rpf/hash/00c0ffe1.ymt",
            "packs_0.rpf/packs/base/models/metaped_fragments.rpf/meta_zz.yft",
        ] {
            let (hash, skeleton) = file_name(path).unwrap();
            let to = if skeleton { &mut found.skeletons } else { &mut found.outfits };
            to.entry(hash).or_default().push(path.to_owned());
        }
        found.texts.insert(joaat("zz_label"), "Zed Pony".to_owned());
        let xml = r#"<R><InitDatas>
            <Item><Name>A_C_Horse_Zz</Name><hash_93124EBD>META_ZZ</hash_93124EBD><Pedtype>animal</Pedtype>
             <hash_72595C32>zz_label</hash_72595C32></Item>
            <Item><Name>hash_00C0FFE1</Name><Pedtype>civmale</Pedtype></Item>
            <Item><Name>U_M_M_ZzBarber_01</Name></Item></InitDatas></R>"#;
        found.metas.push(("a/metapeds.ymt".to_owned(), parse_peds_meta(xml)));
        found
    }

    #[test]
    fn a_ped_has_its_newest_outfits_as_model() {
        let peds = found().peds();
        let [horse, unnamed, barber] = peds.as_slice() else { panic!("{peds:?}") };
        assert_eq!((horse.title.as_str(), horse.class.as_str(), horse.info.as_str()), ("Zed Pony", "horse", "animal"));
        assert!(horse.model_path.as_deref().unwrap().starts_with("update_4.rpf"));
        assert_eq!(horse.older_models.len(), 1);
        assert_eq!(horse.ids[0].0, "body");
        assert_eq!(unnamed.name, "hash_00C0FFE1");
        assert!(unnamed.model_path.as_deref().unwrap().ends_with("hash/00c0ffe1.ymt"));
        assert_eq!((barber.title.as_str(), barber.class.as_str()), ("Zz Barber 01", "unique"));
        assert_eq!(barber.model_path, None);
    }

    #[test]
    fn all_the_list_is_read_from_is_known_without_collected_names() {
        let known = |path: &str| PED_FILES.contains(&path.trim_start_matches('/'));
        let (archive, texts) = TEXTS.rsplit_once('/').unwrap();
        assert!([DEFINITIONS, SKELETONS, LANGUAGE, archive, texts].into_iter().all(known));
        // (The outfits lie in one archive for each part of the country.)
        assert!(PED_FILES.iter().filter(|p| format!("/{p}").contains(OUTFITS)).count() > 1);
        // A game nothing was collected for: its files have these names nevertheless.
        let names = crate::rdr2::load_names(Path::new("/no/such/game"));
        for path in PED_FILES {
            // (Archives also start with `x64/`; the texts lie inside one.)
            for path in [path.to_owned(), format!("x64/{path}")].into_iter().take(1 + usize::from(path.contains('/'))) {
                let (hash, ext) = rage_rpf::rpf8::path_hash(&path, 'y');
                let entry = rage_rpf::rpf8::Entry::new_plain(hash, ext, false, 0);
                assert_eq!(names.name_for(&entry, 'y'), Some(path));
            }
        }
    }

    #[test]
    fn the_ped_list_is_no_outfit_file() {
        assert_eq!(file_name("packs_0.rpf/packs/base/data/metapeds.ymt"), None);
        assert_eq!((class("mp_a_c_deer_01"), class("mp_male"), class("A_C_Cow")), ("animal", "online", "animal"));
    }
}
