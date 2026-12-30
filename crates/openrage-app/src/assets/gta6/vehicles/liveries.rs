//! The liveries the game gives a vehicle: which stickers are on it (how they are laid out and shown:
//! `crate::gta6::vehicles::stickers`).
//!
//! A preset of a vehicle (see [`super::colours`]) has slots, `Livery` one of them, each with mods to choose from
//! by their odds. A mod lists features, among them stickers: an item that names a sticker's design and
//! its layout. Mods, stickers and designs are in the vehicle's own file or in the one with what
//! vehicles share (`common_vehicle.#mt`), the layouts of all in `sticker_layout_presets.#mt`.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use rage_core::bytes::LeRead;
use rage_formats::meta::Meta;
use roxmltree::Document;

use super::super::{Folder, child, child_hash, items_of, list, name_hash};
use super::colours::{Colours, PRESET};
use super::fitted::Mods;
use super::{LARGEST, METADATA};
use crate::assets::Asset;
use crate::gta6::cache::PerGame;
use crate::gta6::vehicles::stickers::{Layout, Livery, Sticker, Wardrobe};

const LAYOUTS: &str = "data.rpf/data/sticker_layout_presets.#mt";

/// A preset's slots; a slot's mods.
pub(super) const SLOTS: u32 = 0x59A5_9C3E;
pub(super) const SLOT: u32 = 0x3AAC_E08D;
pub(super) const CHOICE: u32 = 0x6442_E507;
pub(super) const MOD: u32 = 0x0CAE_F606;
const FEATURES: u32 = 0x61E1_E572;
/// A sticker on a vehicle, and the design it names.
const PLACED: u32 = 0x86CD_F3DF;
const PLACED_DESIGN: u32 = 0x22C1_0B34;
const DESIGN: u32 = 0xED9C_F5DF;
const PICTURE: u32 = 0x3950_A760;
const COLOURS: [u32; 3] = [0x9B5D_CD73, 0xB575_2AE0, 0x9E67_9616];

/// What the presets of vehicles are made of, from one file.
#[derive(Default)]
struct Kit {
    /// The mods of a preset, the likeliest of each slot.
    presets: HashMap<u32, Vec<u32>>,
    /// The features of a mod.
    mods: HashMap<u32, Vec<u32>>,
    /// A placed sticker: the names of its layout preset, layout and design.
    placed: HashMap<u32, [u32; 3]>,
    /// Picture, colours and layer.
    designs: HashMap<u32, (u64, [u32; 3], u8)>,
    /// The models that belong on the vehicle.
    fitted: Mods,
}

/// The items of a type in a file.
pub(super) struct Items<'a> {
    meta: &'a Meta,
    kind: u32,
    pub(super) size: usize,
}

impl<'a> Items<'a> {
    pub(super) fn new(meta: &'a Meta, kind: u32) -> Self {
        Self { meta, kind, size: meta.struct_size(kind).unwrap_or(1).max(1) }
    }

    pub(super) fn all(&self) -> impl Iterator<Item = &'a [u8]> + use<'a> {
        let size = self.size;
        self.meta.blocks_of(self.kind).into_iter().flat_map(move |block| block.chunks_exact(size))
    }

    /// The value of an entry and what follows it.
    pub(super) fn at<'i>(&self, item: &'i [u8], entry: u32) -> Option<&'i [u8]> {
        item.get(self.meta.member_offset(self.kind, entry)?..)
    }

    pub(super) fn number(&self, item: &[u8], entry: u32) -> Option<u32> {
        self.at(item, entry)?.u32_at(0)
    }

    /// The items of a list of this item, each of `size` bytes, one after the other.
    pub(super) fn list(&self, item: &[u8], entry: u32, size: usize) -> Vec<u8> {
        self.meta.array_of(self.kind, item, entry, size)
    }

    /// The items of this type in a list of them.
    pub(super) fn of<'i>(&self, list: &'i [u8]) -> impl Iterator<Item = &'i [u8]> + use<'i> {
        list.chunks_exact(self.size)
    }
}

impl Kit {
    fn read(meta: &Meta) -> Self {
        let [name, layout_preset, layout, layer] = ["name", "preset", "layout", "layer"].map(name_hash);
        let mut kit = Self { presets: likeliest_mods(meta, name), fitted: Mods::read(meta), ..Self::default() };
        let mods = Items::new(meta, MOD);
        for item in mods.all() {
            if let Some(name) = mods.number(item, name) {
                kit.mods.insert(name, words(&mods.list(item, FEATURES, 4)));
            }
        }
        let placed = Items::new(meta, PLACED);
        for item in placed.all() {
            let named = [name, layout_preset, layout, PLACED_DESIGN].map(|entry| placed.number(item, entry));
            if let [Some(name), Some(preset), Some(layout), Some(design)] = named {
                kit.placed.insert(name, [preset, layout, design]);
            }
        }
        let designs = Items::new(meta, DESIGN);
        for item in designs.all() {
            let picture = designs.at(item, PICTURE).and_then(|p| p.u64_at(0));
            if let (Some(name), Some(picture)) = (designs.number(item, name), picture) {
                let colours = COLOURS.map(|c| designs.number(item, c).unwrap_or(0));
                let layer = designs.at(item, layer).and_then(|l| l.first().copied()).unwrap_or(0);
                kit.designs.insert(name, (picture, colours, layer));
            }
        }
        kit
    }
}

pub(super) fn words(bytes: &[u8]) -> Vec<u32> {
    bytes.as_chunks::<4>().0.iter().map(|w| u32::from_le_bytes(*w)).collect()
}

/// The mods of each preset, by its `name`.
fn likeliest_mods(meta: &Meta, name: u32) -> HashMap<u32, Vec<u32>> {
    let [options, named, odds] = ["options", "mod", "probability"].map(name_hash);
    let (presets, slots, choices) = (Items::new(meta, PRESET), Items::new(meta, SLOT), Items::new(meta, CHOICE));
    let likeliest = |slot: &[u8]| {
        let mut best: Option<(f32, u32)> = None;
        for choice in slots.list(slot, options, choices.size).chunks_exact(choices.size) {
            let Some(named) = choices.number(choice, named) else { continue };
            let odds = choices.number(choice, odds).map_or(0.0, f32::from_bits);
            // Of equally likely ones the first.
            if best.is_none_or(|(most, _)| odds > most) {
                best = Some((odds, named));
            }
        }
        best.map(|(_, named)| named)
    };
    let mods =
        |preset| presets.list(preset, SLOTS, slots.size).chunks_exact(slots.size).filter_map(likeliest).collect();
    presets.all().filter_map(|preset| Some((presets.number(preset, name)?, mods(preset)))).collect()
}

/// What all vehicles share.
#[derive(Default)]
struct Shared {
    kit: Kit,
    /// By the names of the preset and the layout.
    layouts: HashMap<(u32, u32), Arc<Layout>>,
}

fn shared(game_dir: &Path) -> Arc<Shared> {
    static SHARED_KITS: PerGame<Shared> = PerGame::new();
    let read = || {
        let (kit, layouts) = rayon::join(
            || {
                let metadata = Folder::open(game_dir, METADATA)?;
                let files = metadata.files();
                // By what is in it: its name is known only with a list of names.
                let shared = files.iter().filter(|f| f.size > LARGEST).find(|f| metadata.mentions(f, DESIGN))?;
                metadata.meta(shared).map(|meta| Kit::read(&meta))
            },
            || crate::metadata::load(game_dir, None, LAYOUTS).map(|xml| layouts(&xml.text)).unwrap_or_default(),
        );
        Shared { kit: kit.unwrap_or_default(), layouts }
    };
    // Own threads: those of the caller could wait for this very lock.
    SHARED_KITS.get(game_dir, || rage_rpf::in_own_threads(read), |shared| !shared.layouts.is_empty())
}

/// The layouts in the text of `sticker_layout_presets.#mt`.
fn layouts(xml: &str) -> HashMap<(u32, u32), Arc<Layout>> {
    let Ok(doc) = Document::parse(xml) else { return HashMap::new() };
    let number = |node, name| child(node, name).and_then(|c| c.attribute("value")?.parse::<f32>().ok());
    let layout = |node| Layout {
        set: number(node, "hash_4D763AA5").unwrap_or(0.0) as u8,
        scale: ["hash_9D2FF2B1", "hash_8EED562C"].map(|name| number(node, name).unwrap_or(1.0)),
        offset: ["hash_26BAB388", "hash_79DD59CC"].map(|name| number(node, name).unwrap_or(0.0)),
        turn: number(node, "hash_8D559FAF").unwrap_or(0.0),
        panels: (list(node, "hash_20B757B6").iter()).filter_map(|p| p.attribute("value")?.parse().ok()).collect(),
    };
    let mut found = HashMap::new();
    for preset in list(doc.root_element(), "hash_3274D53F") {
        let Some(name) = child_hash(preset, "hash_ACEC22BE") else { continue };
        for item in list(preset, "hash_C19C0DE4") {
            if let Some(id) = child_hash(item, "hash_ACEC22BE") {
                found.insert((name, id), Arc::new(layout(item)));
            }
        }
    }
    found
}

/// The stickers a preset puts on the vehicle: those of the vehicle's own file go first.
fn stickers(preset: u32, own: &Kit, shared: &Shared) -> Vec<Sticker> {
    let sticker = |feature: &u32| {
        let [preset, layout, design] = own.placed.get(feature).or_else(|| shared.kit.placed.get(feature))?;
        let (picture, colours, layer) = own.designs.get(design).or_else(|| shared.kit.designs.get(design))?;
        let layout = Arc::clone(shared.layouts.get(&(*preset, *layout))?);
        Some(Sticker { picture: *picture, colours: *colours, layer: *layer, layout })
    };
    let mods = own.presets.get(&preset).into_iter().flatten();
    let features = mods.filter_map(|m| own.mods.get(m).or_else(|| shared.kit.mods.get(m))).flatten();
    features.filter_map(sticker).collect()
}

/// Whether the vehicles of an archive are seldom without a livery: all but cars and bikes.
fn is_marked(model_path: &str) -> bool {
    let path = model_path.to_ascii_lowercase();
    !["vehicles_cars_", "vehicles_motorbikes", "vehicles_quads"].iter().any(|kind| path.contains(kind))
}

/// The liveries of a vehicle, the first the one it is shown in, and what the game puts on its model.
pub(in super::super) fn of_vehicle(game_dir: &Path, asset: &Asset, model_path: &str) -> Wardrobe {
    let read = || {
        let metadata = Folder::open(game_dir, METADATA)?;
        let file = metadata.files().into_iter().find(|f| f.path == asset.meta_path)?;
        metadata.meta(&file)
    };
    let (meta, shared) = rayon::join(read, || shared(game_dir));
    let catalog = crate::gta6_textures::catalog(game_dir);
    let read = |meta: rage_formats::meta::Meta| {
        let shown_as = (model_path, asset.hash());
        let own = Kit::read(&meta);
        let liveries = liveries(&meta.to_xml().0, &own, &shared, shown_as, |s| s.is_seen(&catalog));
        let fitted = own.fitted.fitted(liveries.first().map(|l| l.preset), &shared.kit.fitted);
        (liveries, super::fitted::paths(game_dir, &fitted))
    };
    let (liveries, fitted) = meta.map(read).unwrap_or_default();
    Wardrobe { game: game_dir.to_owned(), liveries, fitted }
}

fn liveries(
    xml: &str,
    own: &Kit,
    shared: &Shared,
    (model_path, seed): (&str, u32),
    is_seen: impl Fn(&Sticker) -> bool,
) -> Vec<Livery> {
    let Ok(doc) = Document::parse(xml) else { return Vec::new() };
    let mut found: Vec<(_, Livery)> = Vec::new();
    for preset in items_of(&doc, PRESET) {
        let name = child_hash(preset, "name").unwrap_or(0);
        let mut stickers = stickers(name, own, shared);
        stickers.retain(&is_seen);
        let colours = Colours::of_preset(&doc, preset);
        let rank = Colours::rank(preset, model_path);
        let livery = Livery {
            preset: name,
            name: format!("{name:08X}"),
            stickers,
            paint: colours.pick(seed),
            paints: colours.paints(),
        };
        found.push(((livery.paints.is_empty(), is_marked(model_path) && livery.stickers.is_empty(), rank), livery));
    }
    // Stable: the first of the best.
    found.sort_by_key(|(rank, _)| *rank);
    // Some presets say nothing about colours.
    let usual = found.first().map(|(_, first)| (first.paints.clone(), first.paint));
    let mut kept: Vec<Livery> = Vec::new();
    for (_, mut livery) in found {
        if let Some((paints, paint)) = usual.as_ref().filter(|_| livery.paints.is_empty()) {
            (livery.paints, livery.paint) = (paints.clone(), *paint);
        }
        // What looks the same is offered once, without stickers only the first.
        if !kept.iter().any(|k| k.stickers == livery.stickers) {
            kept.push(livery);
        }
    }
    let mut number = 0;
    for livery in &mut kept {
        if livery.stickers.is_empty() {
            "No livery".clone_into(&mut livery.name);
        } else {
            number += 1;
            livery.name = format!("Livery {number} ({})", livery.name);
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    const VAN: &str = "levels.rpf/vehicles/vehicles_vans.rpf/a.#ft";
    const CAR: &str = "levels.rpf/vehicles/vehicles_cars_a.rpf/a.#ft";

    /// What all share: the layout 2 of the preset 1, and the mod 10 with the sticker 11 of the design 12.
    fn shared() -> Shared {
        let layout = Layout { set: 3, scale: [1.0; 2], offset: [0.0; 2], turn: 0.0, panels: vec![5] };
        let kit = Kit {
            mods: HashMap::from([(10, vec![11, 99])]),
            placed: HashMap::from([(11, [1, 2, 12]), (21, [1, 3, 12])]),
            designs: HashMap::from([(12, (0xA, [1, 2, 3], 4))]),
            ..Kit::default()
        };
        Shared { kit, layouts: HashMap::from([((1, 2), Arc::new(layout))]) }
    }

    /// The presets by their names: the first has no sticker, the others the shared one.
    fn own() -> Kit {
        let presets = [("plain", vec![]), ("marked", vec![10]), ("same", vec![10])];
        Kit { presets: presets.map(|(name, mods)| (name_hash(name), mods)).into(), ..Kit::default() }
    }

    fn offered(path: &str, names: &[(&str, &str)]) -> Vec<Livery> {
        let preset = |(name, colours): &(&str, &str)| {
            format!("<Item type=\"hash_FC1C7000\"><name>{name}</name><colours>{colours}</colours></Item>")
        };
        let xml = format!("<R><Data>{}</Data></R>", names.iter().map(preset).collect::<String>());
        liveries(&xml, &own(), &shared(), (path, 0), |_| true)
    }

    #[test]
    fn a_layout_is_read_with_its_panels() {
        let xml = "<R><hash_3274D53F><Item><hash_ACEC22BE>hash_00000001</hash_ACEC22BE><hash_C19C0DE4><Item>\
            <hash_ACEC22BE>hash_00000002</hash_ACEC22BE><hash_4D763AA5 value=\"3\"/><hash_9D2FF2B1 value=\"2\"/>\
            <hash_79DD59CC value=\"0.5\"/><hash_8D559FAF value=\"90\"/>\
            <hash_20B757B6><Item value=\"40\"/><Item value=\"52\"/></hash_20B757B6>\
            </Item></hash_C19C0DE4></Item></hash_3274D53F></R>";
        let expected = Layout { set: 3, scale: [2.0, 1.0], offset: [0.0, 0.5], turn: 90.0, panels: vec![40, 52] };
        assert_eq!(layouts(xml).get(&(1, 2)).map(|l| &**l), Some(&expected));
        assert!(layouts("no xml").is_empty());
    }

    #[test]
    fn a_preset_leads_to_its_stickers_over_its_mods() {
        let found = stickers(name_hash("marked"), &own(), &shared());
        // The feature 99 is no sticker.
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].picture, found[0].colours, found[0].layer), (0xA, [1, 2, 3], 4));
        assert_eq!(found[0].layout.panels, [5]);
        assert!(stickers(name_hash("plain"), &own(), &shared()).is_empty());
    }

    #[test]
    fn the_vehicles_own_stickers_go_before_the_shared_ones() {
        let mut own = own();
        own.designs.insert(12, (0xB, [0; 3], 0));
        assert_eq!(stickers(name_hash("marked"), &own, &shared())[0].picture, 0xB);
        // Its layout is in no file.
        own.mods.insert(10, vec![21]);
        assert!(stickers(name_hash("marked"), &own, &shared()).is_empty());
    }

    #[test]
    fn vans_are_shown_in_a_livery_and_cars_without() {
        let presets = [("plain", "4278190081"), ("marked", "4278190082"), ("same", "4278190083")];
        let names = |path| offered(path, &presets).into_iter().map(|l| l.name).collect::<Vec<_>>();
        let marked = format!("Livery 1 ({:08X})", name_hash("marked"));
        // The third looks like the second.
        assert_eq!(names(VAN), [marked.clone(), "No livery".into()]);
        assert_eq!(names(CAR), ["No livery".into(), marked]);
    }

    #[test]
    fn a_livery_without_colours_gets_the_usual_ones() {
        let found = offered(CAR, &[("plain", "4278190081"), ("marked", "")]);
        assert_eq!(found.len(), 2);
        assert!(!found[1].paints.is_empty());
        assert_eq!((&found[1].paints, found[1].paint), (&found[0].paints, found[0].paint));
    }

    #[test]
    fn stickers_nobody_sees_are_no_livery() {
        let xml = "<R><Data><Item type=\"hash_FC1C7000\"><name>marked</name></Item></Data></R>";
        let found = liveries(xml, &own(), &shared(), (VAN, 0), |_| false);
        assert_eq!(found.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["No livery"]);
    }
}
