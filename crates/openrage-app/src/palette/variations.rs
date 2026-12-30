//! The colour variations of RDR2's vehicles (`carvariations.ymt`).

use super::*;

/// Where they are; of a vehicle in several of the files the first counts, as an update replaces what it repeats.
const CARVARIATIONS: [&str; 2] =
    ["update_4.rpf/x64/packs/base/data/carvariations.ymt", "packs_0.rpf/packs/base/data/carvariations.ymt"];

/// The colours of the vehicles, and what their paints and worn parts are made of.
const CARCOLS: &str = "packs_0.rpf/packs/base/data/carcols.ymt";

/// A vehicle palette slot: rows of the vehicle palette, and the numbers of what the paint and the worn part are made
/// of ([`Finish`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct VehicleSlot {
    pub paint: u8,
    pub worn: u8,
    pub paint_finish: u8,
    pub worn_finish: u8,
}

/// Something parts of vehicles are made of ("paint matte", "wood rough", …): how much of a metal it is and how rough,
/// each from where the picture of the surface is black to where it is white.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Finish {
    pub metal: [f32; 2],
    pub rough: [f32; 2],
}

impl Default for Finish {
    /// What the files say nothing of is no metal.
    fn default() -> Self {
        Self { metal: [0.0; 2], rough: [0.0, 1.0] }
    }
}

/// One look of a vehicle: the colours of its slots and which of its liveries it has on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Coat {
    pub slots: Vec<VehicleSlot>,
    pub livery: Option<usize>,
}

/// A livery: its picture says for each point which of these rows of the vehicle palette colours it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Livery {
    /// Hash of the picture's name.
    pub texture: u32,
    /// The dictionary it is in, without its extension.
    pub dictionary: String,
    pub rows: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Vehicle {
    pub coats: Vec<Coat>,
    pub liveries: Vec<Livery>,
}

/// Vehicles by model name (lower case).
pub type Variations = HashMap<String, Vehicle>;

/// The colours a vehicle gets the files say nothing of: brown wood, worn to light wood, the rows most vehicles have.
const COMMON: VehicleSlot = VehicleSlot { paint: 13, worn: 254, paint_finish: 19, worn_finish: 27 };

/// What the files say of the vehicle `model`: of its own name, without the `_hi` of models seen from up close. A
/// vehicle they do not name gets the first coat of the one whose name begins most like its own, or the common colours.
pub(super) fn vehicle(all: &Variations, model: &str) -> Vehicle {
    let model = model.to_ascii_lowercase();
    let name = model.strip_suffix("_hi").unwrap_or(&model);
    if let Some(found) = all.get(name) {
        return found.clone();
    }
    let alike = |other: &str| other.bytes().zip(name.bytes()).take_while(|(a, b)| a == b).count();
    let known = all.iter().filter(|(n, v)| alike(n) >= 6 && !v.coats.is_empty());
    let nearest = known.max_by_key(|(n, _)| (alike(n), std::cmp::Reverse(n.as_str())));
    let slots = nearest.and_then(|(_, v)| Some(v.coats.first()?.slots.clone()));
    let coat = Coat { slots: slots.unwrap_or_else(|| vec![COMMON; 32]), livery: None };
    Vehicle { coats: vec![coat], liveries: Vec::new() }
}

/// The vehicles of a `carvariations.ymt` as XML.
pub fn parse_carvariations(xml: &str) -> Variations {
    let mut out = HashMap::new();
    let options = roxmltree::ParsingOptions { allow_dtd: false, nodes_limit: u32::MAX, ..Default::default() };
    let Ok(doc) = roxmltree::Document::parse_with_options(xml, options) else { return out };
    for model in doc.descendants().filter(|n| n.has_tag_name("Item")) {
        if let Some((name, vehicle)) = read_vehicle(model) {
            out.entry(name).or_insert(vehicle);
        }
    }
    out
}

type Node<'a, 'i> = roxmltree::Node<'a, 'i>;

fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.has_tag_name(name))
}

fn items<'a, 'i>(list: Option<Node<'a, 'i>>) -> impl Iterator<Item = Node<'a, 'i>> {
    list.into_iter().flat_map(|l| l.children().filter(|c| c.has_tag_name("Item")))
}

fn number(n: Node, name: &str) -> Option<i64> {
    child(n, name)?.attribute("value")?.parse().ok()
}

/// The row of the palette in field `name`; the first when it says none.
fn row(n: Node, name: &str) -> u8 {
    number(n, name).unwrap_or(0).clamp(0, 255) as u8
}

/// A vehicle and its name. The names of most fields are unknown: hashes.
fn read_vehicle(model: Node) -> Option<(String, Vehicle)> {
    let name = child(model, "modelName")?.text()?.trim().to_ascii_lowercase();
    let liveries: Vec<Livery> = items(child(model, "liveries")).map(read_livery).collect();
    let coats: Vec<Coat> = items(child(model, "hash_99C68B00"))
        .filter_map(|coat| {
            let slots = items(Some(child(coat, "hash_E0E9752E")?));
            let slots = slots.map(|s| VehicleSlot {
                paint: row(s, "hash_A2039C71"),
                worn: row(s, "hash_41F13680"),
                paint_finish: row(s, "hash_F07A20E3"),
                worn_finish: row(s, "hash_CC116549"),
            });
            // A list of numbers, with one or none in it.
            let livery = child(coat, "hash_B8163A30").and_then(|n| n.text()?.split_whitespace().next()?.parse().ok());
            Some(Coat { slots: slots.collect(), livery: livery.filter(|l: &usize| *l < liveries.len()) })
        })
        .collect();
    (!coats.is_empty()).then_some((name, Vehicle { coats, liveries }))
}

fn read_livery(livery: Node) -> Livery {
    let text = |name: &str| child(livery, name).and_then(|n| n.text()).unwrap_or_default().trim();
    let texture = text("hash_4F09E17E");
    let hash = texture.strip_prefix("hash_").and_then(|h| u32::from_str_radix(h, 16).ok());
    Livery {
        texture: hash.unwrap_or_else(|| rage_core::hash::joaat(texture)),
        dictionary: text("hash_7B05D3E5").to_owned(),
        rows: items(child(livery, "hash_F0A1F490")).map(|r| row(r, "hash_EAD733FC")).collect(),
    }
}

/// The finishes of a `carcols.ymt` as XML, by their number.
pub fn parse_finishes(xml: &str) -> Vec<Finish> {
    let Ok(doc) = roxmltree::Document::parse(xml) else { return Vec::new() };
    let list = doc.descendants().find(|n| n.has_tag_name("hash_C2FD2BA9"));
    let value = |n: Node, name: &str| -> f32 {
        let value = child(n, name).and_then(|v| v.attribute("value")?.parse().ok()).unwrap_or(0.0);
        f32::clamp(value, 0.0, 1.0)
    };
    let finish = |n: Node| Finish {
        metal: [value(n, "hash_F763652D"), value(n, "hash_09DD33C1")],
        rough: [value(n, "hash_E4BE3B70"), value(n, "hash_26E5D460")],
    };
    items(list).map(finish).collect()
}

/// The finishes of a game folder, read once.
pub fn finishes(game: &Path) -> Arc<Vec<Finish>> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, Arc<Vec<Finish>>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(v) = cache.lock().ok().and_then(|c| c.get(game).cloned()) {
        return v;
    }
    let read = crate::metadata::load(game, None, CARCOLS);
    let v = Arc::new(read.map(|read| parse_finishes(&read.text)).unwrap_or_default());
    if let Ok(mut c) = cache.lock() {
        c.insert(game.to_path_buf(), v.clone());
    }
    v
}

/// The vehicles of a game folder, read once.
pub fn carvariations(game: &Path) -> Arc<Variations> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, Arc<Variations>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(v) = cache.lock().ok().and_then(|c| c.get(game).cloned()) {
        return v;
    }
    let mut all = Variations::new();
    for file in CARVARIATIONS {
        let Ok(read) = crate::metadata::load(game, None, file) else { continue };
        for (name, vehicle) in parse_carvariations(&read.text) {
            all.entry(name).or_insert(vehicle);
        }
    }
    let v = Arc::new(all);
    if let Ok(mut c) = cache.lock() {
        c.insert(game.to_path_buf(), v.clone());
    }
    v
}
