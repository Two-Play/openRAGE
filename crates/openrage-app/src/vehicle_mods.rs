//! Vehicle mod parts (tuning: bonnets, bumpers, spoilers …): the `.yft`
//! files in a vehicle's `<vehicle>_mods.rpf` archives, and the bone the
//! game's `carcols` files put each of them on. A mod part's meshes are in the
//! space of that bone.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use rage_crypto::GtaVKeys;
use rage_rpf::{Rpf7, vfs};
use rayon::prelude::*;

use crate::assets::paint::Paint;

/// A mod part of a vehicle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModPart {
    /// Its model name (`sultan_hood_1`).
    pub name: String,
    /// Its virtual path in the game.
    pub vpath: String,
    /// The bone it goes on (`bonnet`), from `carcols`.
    pub bone: Option<String>,
    /// What kind of part it is (`VMT_BONNET`), from `carcols`.
    pub kind: Option<String>,
}

/// What `carcols` says about a mod part: (bone, kind).
type Placement = (Option<String>, Option<String>);

/// What one archive holds.
#[derive(Default)]
struct Found {
    /// (vehicle, mod part path).
    parts: Vec<(String, String)>,
    placements: Vec<(u32, Placement)>,
    /// (dictionary name, path) of vehicle texture dictionaries.
    dictionaries: Vec<(String, String)>,
    /// (model, its `txdName`) from `vehicles.meta`.
    txds: Vec<(String, String)>,
    /// (dictionary, parent) from `vehicles.meta`'s `txdRelationships`.
    parents: Vec<(String, String)>,
    /// The paint colours (`carcols`), if this archive has them.
    palette: Vec<[u8; 3]>,
    /// Colour combinations by model (`carvariations`).
    variations: Vec<(String, Vec<Vec<usize>>)>,
}

#[derive(Default)]
struct Index {
    /// Vehicle name → its mod parts' virtual paths.
    parts: HashMap<String, Vec<String>>,
    /// Mod part name hash → where it goes (PSO files keep names as hashes).
    placements: HashMap<u32, Placement>,
    /// Vehicle texture dictionary name → virtual path (the last one read).
    dictionaries: HashMap<String, String>,
    /// Vehicle model → the texture dictionary it names.
    txds: HashMap<String, String>,
    /// Texture dictionary → the one it inherits from.
    parents: HashMap<String, String>,
    /// The paint colours (the last `carcols` that has them).
    palette: Vec<[u8; 3]>,
    /// Colour combinations by model (lower case).
    variations: HashMap<String, Vec<Vec<usize>>>,
}

fn indexes() -> &'static Mutex<HashMap<PathBuf, Arc<Index>>> {
    static INDEXES: OnceLock<Mutex<HashMap<PathBuf, Arc<Index>>>> = OnceLock::new();
    INDEXES.get_or_init(Default::default)
}

fn index(game_dir: &Path, keys: Option<Arc<GtaVKeys>>) -> Arc<Index> {
    if let Some(i) = indexes().lock().ok().and_then(|m| m.get(game_dir).cloned()) {
        return i;
    }
    let built = Arc::new(build(game_dir, keys));
    if let Ok(mut m) = indexes().lock() {
        m.insert(game_dir.to_path_buf(), built.clone());
    }
    built
}

/// The virtual paths of the texture dictionaries `vehicle` (its model name)
/// inherits textures from, nearest first: the one its `txdName` names (when
/// not its own name) and their parents (`txdRelationships` in
/// `vehicles.meta`), without `vehshare`, which every vehicle loads. The
/// first call reads every archive of the game once.
pub fn inherited_dictionaries(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, vehicle: &str) -> Vec<String> {
    let index = index(game_dir, keys);
    let own = vehicle.to_ascii_lowercase();
    let mut name = index.txds.get(&own).cloned().unwrap_or_else(|| own.clone());
    let mut out = Vec::new();
    for _ in 0..8 {
        if name != own
            && name != "vehshare"
            && let Some(path) = index.dictionaries.get(&name)
        {
            out.push(path.clone());
        }
        match index.parents.get(&name) {
            Some(parent) => name = parent.clone(),
            None => break,
        }
    }
    out
}

/// The colour combinations of `vehicle` (its model name) from the game's
/// `carvariations` and `carcols`. The first call reads every archive of the
/// game once.
pub fn colour_combinations(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, vehicle: &str) -> Vec<Paint> {
    let index = index(game_dir, keys);
    let combos = index.variations.get(&vehicle.to_ascii_lowercase());
    combos.map(|c| crate::assets::paint::combinations(c, &index.palette)).unwrap_or_default()
}

/// The mod parts of `vehicle` (its model name, `sultan`), sorted by name.
/// The first call reads every archive of the game once.
pub fn mod_parts(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, vehicle: &str) -> Vec<ModPart> {
    let index = index(game_dir, keys);
    let mut out: Vec<ModPart> = Vec::new();
    for vpath in index.parts.get(&vehicle.to_ascii_lowercase()).into_iter().flatten() {
        let file = vpath.rsplit('/').next().unwrap_or(vpath);
        let name = file.strip_suffix(".yft").unwrap_or(file).to_owned();
        // The same part in several packs: the last one found (updates come after the base game).
        out.retain(|p| p.name != name);
        let key = rage_formats::names::parse(&name.to_ascii_lowercase());
        let (bone, kind) = index.placements.get(&key).cloned().unwrap_or_default();
        out.push(ModPart { name, vpath: vpath.clone(), bone, kind });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// A readable name for a kind of mod part: `VMT_BUMPER_F` → `bumper f`.
pub fn kind_label(kind: &str) -> String {
    kind.trim_start_matches("VMT_").to_ascii_lowercase().replace('_', " ")
}

fn build(game_dir: &Path, keys: Option<Arc<GtaVKeys>>) -> Index {
    crate::progress::set("Finding the vehicle mod parts", 0, 0);
    let mut rpfs = Vec::new();
    crate::detect::collect_rpfs(game_dir, &mut rpfs);
    // Updates last, so their parts and placements win.
    rpfs.sort_by_key(|p| p.strip_prefix(game_dir).is_ok_and(|r| r.starts_with("update")));
    let found: Vec<Found> = rpfs
        .par_iter()
        .map(|p| {
            let rel = p.strip_prefix(game_dir).unwrap_or(p).to_string_lossy().replace('\\', "/");
            let mut found = Found::default();
            let Ok(rpf) = Rpf7::open(p, keys.clone()) else { return found };
            vfs::walk(
                &rpf,
                Rpf7::ROOT,
                &rel,
                true,
                &mut |a, id, path| read_entry(a, id, path, &mut found),
                &mut |_| {},
            );
            found
        })
        .collect();
    let mut index = Index::default();
    for f in found {
        for (vehicle, vpath) in f.parts {
            index.parts.entry(vehicle).or_default().push(vpath);
        }
        index.placements.extend(f.placements);
        index.dictionaries.extend(f.dictionaries);
        index.txds.extend(f.txds);
        index.parents.extend(f.parents);
        index.variations.extend(f.variations);
        if !f.palette.is_empty() {
            index.palette = f.palette;
        }
    }
    crate::progress::clear();
    index
}

/// Notes what one archive entry adds to the index.
fn read_entry(a: &Rpf7, id: rage_rpf::EntryId, path: &str, found: &mut Found) {
    let name = a.entry(id).name.to_ascii_lowercase();
    let xml = || a.read(id).map_err(anyhow::Error::from).and_then(|d| crate::metadata::from_bytes(&d)).ok();
    if name.ends_with(".yft") {
        let lower = path.to_ascii_lowercase();
        let archive = lower.rsplit('/').nth(1).unwrap_or("");
        if let Some(vehicle) = archive.strip_suffix("_mods.rpf") {
            found.parts.push((vehicle.to_owned(), path.to_owned()));
        }
    } else if let Some(stem) = crate::assets::vehicles::vehicle_dictionary(path) {
        found.dictionaries.push((stem, path.to_owned()));
    } else if name.starts_with("carcols") && (name.ends_with(".meta") || name.ends_with(".ymt")) {
        if let Some(xml) = xml() {
            found.placements.extend(read_placements(&xml.text));
            let palette = crate::assets::paint::parse_palette(&xml.text);
            if !palette.is_empty() {
                found.palette = palette;
            }
        }
    } else if name.starts_with("carvariations") && (name.ends_with(".meta") || name.ends_with(".ymt")) {
        if let Some(xml) = xml() {
            found.variations.extend(crate::assets::paint::parse_variations(&xml.text));
        }
    } else if name == "vehicles.meta"
        && let Some(xml) = xml()
    {
        found.txds.extend(read_txds(&xml.text));
        found.parents.extend(crate::assets::vehicles::parse_txd_parents(&xml.text));
    }
}

/// The `txdName` of each vehicle a `vehicles.meta` defines (lower case).
fn read_txds(xml: &str) -> Vec<(String, String)> {
    crate::assets::vehicles::parse_vehicles_meta(xml)
        .iter()
        .filter_map(|f| {
            let get = |k: &str| f.iter().find(|(n, _)| n == k).map(|(_, v)| v.to_ascii_lowercase());
            Some((get("modelName")?, get("txdName")?))
        })
        .collect()
}

/// The mod parts a `carcols` file places (its `visibleMods`): model name
/// hash, bone (a name, or `hash_XXXXXXXX`) and kind.
fn read_placements(xml: &str) -> Vec<(u32, Placement)> {
    let tag = |s: &str, name: &str| -> Option<String> {
        let open = format!("<{name}>");
        let start = s.find(&open)? + open.len();
        let end = s[start..].find(&format!("</{name}>"))? + start;
        let v = s[start..end].trim();
        (!v.is_empty()).then(|| v.to_owned())
    };
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(at) = rest.find("<modelName>") {
        let item = &rest[at..];
        // This item ends where the next one's model name begins.
        let end = item[1..].find("<modelName>").map_or(item.len(), |e| e + 1);
        let item = &item[..end];
        if let Some(model) = tag(item, "modelName") {
            out.push((rage_formats::names::parse(&model.to_ascii_lowercase()), (tag(item, "bone"), tag(item, "type"))));
        }
        rest = &rest[at + end..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_where_mod_parts_go() {
        let xml = "<visibleMods><Item><modelName>sultan_hood_1</modelName><linkedModels />\
            <turnOffBones><Item>bonnet</Item></turnOffBones><type>VMT_BONNET</type><bone>bonnet</bone>\
            <collisionBone>chassis</collisionBone></Item><Item><modelName>Sultan_Wing_1</modelName>\
            <type>VMT_SPOILER</type><bone>boot</bone></Item><Item><modelName>x</modelName></Item></visibleMods>";
        let p = read_placements(xml);
        let h = |n: &str| rage_core::hash::joaat(n);
        assert_eq!(p[0], (h("sultan_hood_1"), (Some("bonnet".into()), Some("VMT_BONNET".into()))));
        assert_eq!(p[1], (h("sultan_wing_1"), (Some("boot".into()), Some("VMT_SPOILER".into()))));
        assert_eq!(p[2], (h("x"), (None, None)));
        assert_eq!(read_placements(&format!("<modelName>hash_{:08X}</modelName>", h("a")))[0].0, h("a"));
        assert_eq!(kind_label("VMT_BUMPER_F"), "bumper f");
    }

    #[test]
    fn kind_labels_drop_the_prefix_and_the_underscores() {
        assert_eq!(kind_label("VMT_BONNET"), "bonnet");
        assert_eq!(kind_label("VMT_WHEEL_REAR_L"), "wheel rear l");
        assert_eq!(kind_label("custom_KIND"), "custom kind");
        assert_eq!(kind_label(""), "");
    }

    #[test]
    fn no_model_names_means_no_placements() {
        assert!(read_placements("").is_empty());
        assert!(read_placements("<visibleMods><Item><type>VMT_BONNET</type></Item></visibleMods>").is_empty());
    }

    #[test]
    fn an_item_keeps_only_its_own_bone_and_type() {
        let xml = "<a><modelName>first</modelName><type>VMT_A</type><modelName>second</modelName><bone>b</bone></a>";
        let p = read_placements(xml);
        let h = |n: &str| rage_core::hash::joaat(n);
        assert_eq!(p, [(h("first"), (None, Some("VMT_A".into()))), (h("second"), (Some("b".into()), None))]);
    }

    #[test]
    fn empty_or_unclosed_values_are_missing() {
        let p = read_placements("<modelName>m</modelName><bone>  </bone><type>VMT_X");
        assert_eq!(p, [(rage_core::hash::joaat("m"), (None, None))]);
        assert!(read_placements("<modelName>   </modelName>").is_empty());
        assert!(read_placements("<modelName>unclosed").is_empty());
    }

    #[test]
    fn mod_parts_of_a_game_without_archives_are_empty() {
        let missing = Path::new(env!("CARGO_MANIFEST_DIR")).join("does-not-exist");
        assert!(mod_parts(&missing, None, "sultan").is_empty());
    }
}
