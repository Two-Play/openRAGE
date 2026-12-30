//! Props of GTA V: the models of the prop archives (`levels/gta5/props/…`,
//! base game and DLC packs), with their archetype definitions from the
//! `.ytyp` files there (size, detail distance, texture dictionary). Map
//! buildings, interiors and their low-detail stand-ins are left out.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use rage_crypto::GtaVKeys;
use rage_rpf::{EntryId, Rpf7};

use super::vehicles::{Fields, item_fields, value};
use super::{Asset, Category, Stat, scan};

/// Where the game keeps its props, and where Red Dead Redemption 2 does.
const PROPS: &str = "/levels/gta5/props/";
pub(super) const PROPS_RDR2: &str = "/levels/rdr3/props/";

/// What is before and below the folder of props in a lower-case path.
fn around_props(path: &str) -> Option<(&str, &str)> {
    path.split_once(PROPS).or_else(|| path.split_once(PROPS_RDR2))
}

/// The archetypes of a `.ytyp` (as XML) with their fields, by the hash of
/// their name (the files name most of them by hash only).
pub fn parse_ytyp(xml: &str) -> Vec<(u32, Fields)> {
    let Ok(doc) = roxmltree::Document::parse(xml) else { return Vec::new() };
    doc.root_element()
        .children()
        .filter(|c| c.has_tag_name("archetypes"))
        .flat_map(|l| l.children().filter(|c| c.has_tag_name("Item")))
        .filter(|i| i.attribute("type") != Some("CMloArchetypeDef"))
        .map(item_fields)
        .filter_map(|f| Some((name_hash(value(&f, "name")?), f)))
        .collect()
}

/// The hash of the texture dictionary that a `.ytyp` (as XML) gives the
/// archetype named `model` (any case): where the game finds its textures.
pub fn texture_dictionary(xml: &str, model: &str) -> Option<u32> {
    let wanted = rage_core::hash::joaat(&model.to_ascii_lowercase());
    let (_, fields) = parse_ytyp(xml).into_iter().find(|(h, _)| *h == wanted)?;
    value(&fields, "textureDictionary").filter(|t| !t.is_empty()).map(name_hash)
}

/// The hash of an archetype name: `hash_8A1EB560` as it is, else `joaat`.
pub fn name_hash(name: &str) -> u32 {
    name.strip_prefix("hash_")
        .and_then(|h| u32::from_str_radix(h, 16).ok())
        .unwrap_or_else(|| rage_core::hash::joaat(name))
}

/// A prop model: a `.ydr` or `.yft` in the prop archives (not the
/// high-detail and low-detail versions). Name and whether it is a fragment.
pub fn model_file(path: &str) -> Option<(String, bool)> {
    around_props(&path.to_ascii_lowercase())?;
    let (file, _) = scan::file_and_parent(path);
    let (stem, ext) = file.rsplit_once('.')?;
    let fragment = match ext {
        "ydr" => false,
        "yft" => true,
        _ => return None,
    };
    let lod = stem.ends_with("_hi") || stem.ends_with("_lod") || stem.starts_with("slod") || stem.contains("_slod");
    (!lod).then(|| (stem.to_owned(), fragment))
}

/// The group of a prop by the folder it lies in (`roadside`, `vegetation`,
/// `lev des`); for the DLC packs' own archives the pack (`mpheist4`).
pub fn class(path: &str) -> String {
    let lower = path.to_ascii_lowercase();
    let Some((before, rest)) = around_props(&lower) else { return "other".to_owned() };
    let first = rest.split('/').next().unwrap_or_default();
    if !first.ends_with(".rpf") {
        return first.replace('_', " ");
    }
    match dlc_pack(before) {
        Some(p) if p.starts_with("patchday") => "patches".to_owned(),
        Some(p) => p.to_owned(),
        None => "other".to_owned(),
    }
}

/// The DLC pack a path lies in: `update/x64/dlcpacks/mpheist4/dlc.rpf/…` → `mpheist4`.
pub fn dlc_pack(path: &str) -> Option<&str> {
    let (_, rest) = path.split_once("/dlcpacks/").or_else(|| path.split_once("/dlc_patch/"))?;
    rest.split('/').next().filter(|p| !p.is_empty())
}

/// The archive a prop lies in, without `.rpf` (`v_signs`).
pub fn set(path: &str) -> String {
    let lower = path.to_ascii_lowercase();
    let archive = lower.rsplit('/').nth(1).unwrap_or_default();
    archive.strip_suffix(".rpf").unwrap_or(archive).to_owned()
}

/// What the archives hold for the prop list.
#[derive(Default)]
pub struct Found {
    /// Model name → its files (in reading order) and whether they are fragments.
    pub models: HashMap<String, (Vec<String>, bool)>,
    /// Archetypes by the hash of their name: the `.ytyp` and the fields.
    pub archetypes: HashMap<u32, (String, Fields)>,
}

impl Found {
    fn merge(&mut self, other: Found) {
        for (name, (paths, fragment)) in other.models {
            let entry = self.models.entry(name).or_default();
            entry.0.extend(paths);
            entry.1 = fragment;
        }
        self.archetypes.extend(other.archetypes);
    }

    /// Every prop model with its archetype, sorted by name.
    pub fn props(&self) -> Vec<Asset> {
        let mut out: Vec<Asset> =
            self.models.iter().map(|(name, (paths, fragment))| prop(name, paths, *fragment, self)).collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }
}

/// A prop from its model files and its archetype, if found.
pub fn prop(name: &str, paths: &[String], fragment: bool, found: &Found) -> Asset {
    let (model_path, older_models) = scan::newest(Some(paths));
    let path = model_path.clone().unwrap_or_default();
    let (meta_path, fields) = found.archetypes.get(&rage_core::hash::joaat(name)).cloned().unwrap_or_default();
    Asset {
        category: Category::Props,
        name: name.to_owned(),
        title: set(&path),
        class: class(&path),
        info: if fragment { "fragment" } else { "drawable" }.to_owned(),
        ids: super::file_rows(model_path.as_ref(), &meta_path),
        stats: stats(&fields),
        model_path,
        older_models,
        meta_path,
        fields,
        ..Asset::default()
    }
}

fn vector(fields: &Fields, name: &str) -> Option<[f32; 3]> {
    let mut parts = value(fields, name)?.split(',').map(|p| p.trim().parse::<f32>().ok());
    Some([parts.next()??, parts.next()??, parts.next()??])
}

/// Size (`1.2 × 0.9 × 4.3` metres, from the bounding box) and the distance it is drawn to.
pub fn stats(fields: &Fields) -> Vec<Stat> {
    let mut out = Vec::new();
    if let (Some(lo), Some(hi)) = (vector(fields, "bbMin"), vector(fields, "bbMax")) {
        let size: Vec<String> = (0..3).map(|i| format!("{:.1}", (hi[i] - lo[i]).abs())).collect();
        out.push(("size", size.join(" × "), "m"));
    }
    if let Some(lod) = value(fields, "lodDist").and_then(|v| v.parse::<f32>().ok()) {
        out.push(("lod", format!("{lod:.0}"), "m"));
    }
    out
}

fn visit(a: &Rpf7, id: EntryId, path: &str, found: &mut Found) {
    if let Some((stem, fragment)) = model_file(path) {
        let entry = found.models.entry(stem).or_default();
        entry.0.push(path.to_owned());
        entry.1 = fragment;
        return;
    }
    let (file, _) = scan::file_and_parent(path);
    if file.ends_with(".ytyp")
        && path.to_ascii_lowercase().contains(PROPS)
        && let Some(xml) = scan::xml(a, id)
    {
        found.archetypes.extend(parse_ytyp(&xml).into_iter().map(|(h, f)| (h, (path.to_owned(), f))));
    }
}

/// The props of the GTA V game in `game_dir`, sorted by name.
pub fn catalogue(game_dir: &Path, keys: Option<Arc<GtaVKeys>>) -> Vec<Asset> {
    crate::progress::set("Reading the props", 0, 0);
    let mut found = Found::default();
    for part in scan::archives(game_dir, keys, &visit) {
        found.merge(part);
    }
    crate::progress::clear();
    found.props()
}
