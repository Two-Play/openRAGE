//! GTA VI: what people and animals are put together from.
//!
//! `metapeds.#mt` names per ped its kit and its skeleton, by the hashes of
//! their file names. `kitped_definitions.#mt` lists per ped its outfits;
//! each names an assembly of the ped's kit (`character_kits_streamed.rpf`).
//!
//! A kit has *items* and *assemblies*. An assembly lists items and other
//! assemblies, with the state each item is worn in. An item has states with
//! a model, its pictures and its average colour; what a state does not say,
//! the state `base` does, and then the item's parent.
//!
//! What is worn is coloured in one of three ways: by a picture, by a mask
//! that says which of the item's three palette colours goes where, or (most
//! clothes) by the game itself, from the set of materials the item names (see
//! [`super::surfaces`]). Of some of these the file has an average colour, too.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use rage_core::hash::joaat;
use rage_formats::texture::Texture;
use rage_rpf::Rpf9;
use rage_rpf::rpf9::names::hash64;
use roxmltree::{Document, Node as Xml};

use crate::assets::gta6::{Folder, bare_hash64, child, child_hash, list, value_hash};
use crate::assets::vehicles::simple_value;

const DATA: &str = "packs.rpf/packs/base/data";
const MODELS: &str = "packs.rpf/packs/base/models";
/// One kit per ped.
pub(crate) const KITS: &str = "packs.rpf/packs/base/data/character_kits_streamed.rpf";

/// `metapeds.#mt`: the list of peds; a ped's kit and its skeleton.
const PEDS: &str = "hash_5A24736F";
const PED_KIT: &str = "hash_E91FA78E";
const PED_SKELETON: &str = "hash_93124EBD";
/// `kitped_definitions.#mt`: the outfits per ped, and an outfit's assembly.
const OUTFITS: &str = "hash_A0DAB8B2";
const OUTFIT_ASSEMBLY: &str = "hash_FC7EAA76";
/// `settings.#mt`: the palettes, each with its name and colours.
const PALETTES: &str = "hash_E457962D";
const PALETTE_NAME: &str = "hash_66771820";
const PALETTE_COLOURS: &str = "hash_08676A67";

/// A kit: its groups of items and of assemblies; the name of an item, an
/// assembly or what an assembly lists.
const ITEM_GROUPS: &str = "hash_05269A03";
const ASSEMBLY_GROUPS: &str = "hash_9BCF5F90";
const ID: &str = "hash_65121749";
const COMPONENTS: &str = "hash_FB5BB20D";
/// An item: the one it takes from what it does not say, its palette, the
/// colours picked from it, and its tags.
const PARENT: &str = "hash_080EEC39";
const PALETTE: &str = "hash_5ECF9331";
/// An item's set of materials.
const MATERIALS: &str = "hash_E13EBAF8";
const PICKS: [&str; 3] = ["hash_C4D75D79", "hash_F4FB3DEC", "hash_AB5D2A85"];
const TAGS: &str = "hash_12F85293";
/// The tag with the head a person has in place of the base head.
const HEAD: u32 = 0x4BFD_27DD;
/// A state: its name, average colour, and its look with the model, the
/// colour picture and the surface.
const STATE: &str = "hash_3EADDCD7";
const COLOUR: &str = "hash_46D26D93";
const LOOK: &str = "hash_E7CB9E1B";
const LOOK_MODEL: &str = "hash_41ACF8EB";
const LOOK_ALBEDO: &str = "hash_EAD733FC";
/// Bodies and clothes are cut into numbered segments, the numbers of each kind (body, shirts, trousers …) in a
/// space of their own: that of the state's model, and for each space the segments nobody sees under it.
const SPACE: &str = "hash_1D52BC91";
const COVERS: &str = "hash_35FF19D7";

/// A set of segments: bit `n` is the segment `n + 1`. Segment 0 is what nothing covers.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Segments([u64; 4]);

impl Segments {
    /// From the numbers of the bits (`bit0 bit17`).
    pub(super) fn read(text: &str) -> Self {
        let mut set = Self::default();
        for bit in text.split_whitespace().filter_map(|t| t.strip_prefix("bit")?.parse::<u8>().ok()) {
            set.0[usize::from(bit / 64)] |= 1 << (bit % 64);
        }
        set
    }

    pub fn has(&self, segment: u8) -> bool {
        segment.checked_sub(1).is_some_and(|bit| self.0[usize::from(bit / 64)] >> (bit % 64) & 1 != 0)
    }

    pub fn is_empty(&self) -> bool {
        self.0 == [0; 4]
    }
}

/// The segments of the piece `of` that the others cover.
pub(crate) fn covered(pieces: &[Piece], of: usize) -> Segments {
    let space = pieces[of].space;
    let others = pieces.iter().enumerate().filter(|(i, _)| *i != of && space != 0).flat_map(|(_, piece)| &piece.covers);
    let mut all = Segments::default();
    for (_, set) in others.filter(|(theirs, _)| *theirs == space) {
        all.0.iter_mut().zip(set.0).for_each(|(all, set)| *all |= set);
    }
    all
}

/// Assemblies lie at most this deep in each other, and so do parents.
const MAX_DEPTH: usize = 8;
/// A colour picked from a palette with this number is none.
const NO_PICK: u8 = 255;

#[derive(Debug, Default, Clone, PartialEq)]
struct State {
    name: u32,
    /// The average colour; `None` if the file has none.
    colour: Option<[u8; 3]>,
    /// The model and the colour picture, by the hash of their names (0: none).
    model: u64,
    albedo: u64,
    /// What the segments of its model are numbered in, and which of the others' it covers.
    space: u32,
    covers: Vec<(u32, Segments)>,
}

#[derive(Debug, Default)]
struct Item {
    parent: u32,
    palette: u32,
    picks: [u8; 3],
    materials: u32,
    head: Option<u32>,
    states: Vec<State>,
}

/// A kit: its items, and its assemblies with what they list (an item or
/// another assembly, and the state).
#[derive(Debug, Default)]
struct Kit {
    items: HashMap<u32, Item>,
    assemblies: HashMap<u32, Vec<(u32, u32)>>,
}

/// A piece somebody wears.
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct Piece {
    /// The model, by the 64-bit hash of its name.
    pub model: u64,
    /// For a head: the one to show in its place, by the 32-bit hash.
    pub head: Option<u32>,
    /// The colour picture (0: none).
    pub albedo: u64,
    /// Its average colour.
    pub colour: Option<[u8; 3]>,
    /// The one picked for the whole piece.
    pub picked: Option<[u8; 3]>,
    /// Its set of materials (0: none).
    pub materials: u32,
    /// The colours picked from the palette; `None` without one.
    pub palette: Option<[Option<[u8; 3]>; 3]>,
    /// What the segments of its model are numbered in (0: it has none), and those of other pieces it covers.
    pub space: u32,
    pub covers: Vec<(u32, Segments)>,
}

fn number64(node: Xml, name: &str) -> u64 {
    let text = child(node, name).and_then(simple_value).unwrap_or_default();
    bare_hash64(&text).unwrap_or_else(|| if text.is_empty() { 0 } else { hash64(text.as_bytes()) })
}

fn number(node: Xml, name: &str) -> Option<u32> {
    simple_value(child(node, name)?)?.parse().ok()
}

impl Kit {
    fn parse(xml: &str) -> Option<Kit> {
        let doc = Document::parse(xml).ok()?;
        let grouped = |name: &str, with: &str| -> Vec<Xml> {
            let lists = list(doc.root_element(), name).into_iter().flat_map(|group| group.children());
            lists.flat_map(|list| list.children()).filter(|n| child(*n, with).is_some()).collect()
        };
        let mut kit = Kit::default();
        for item in grouped(ITEM_GROUPS, PARENT) {
            if let Some(id) = child_hash(item, ID) {
                kit.items.insert(id, Item::read(item));
            }
        }
        for assembly in grouped(ASSEMBLY_GROUPS, COMPONENTS) {
            if let Some(id) = child_hash(assembly, ID) {
                let component = |c| Some((child_hash(c, ID)?, child_hash(c, STATE).unwrap_or_default()));
                kit.assemblies.insert(id, list(assembly, COMPONENTS).into_iter().filter_map(component).collect());
            }
        }
        Some(kit)
    }

    /// The pieces an assembly puts on.
    fn pieces(&self, assembly: u32, palettes: &Palettes) -> Vec<Piece> {
        let mut worn = Vec::new();
        self.collect(assembly, 0, &mut HashSet::new(), &mut worn);
        worn.into_iter().filter_map(|(item, state)| self.piece(item, state, palettes)).collect()
    }

    /// What an assembly lists, and what the assemblies in it list: each
    /// assembly once (`seen`), so one that lists itself or another many
    /// times costs no more than one that lists it once.
    fn collect(&self, assembly: u32, depth: usize, seen: &mut HashSet<u32>, worn: &mut Vec<(u32, u32)>) {
        if !seen.insert(assembly) {
            return;
        }
        for &(id, state) in self.assemblies.get(&assembly).into_iter().flatten() {
            if self.items.contains_key(&id) {
                worn.push((id, state));
            } else if depth < MAX_DEPTH {
                self.collect(id, depth + 1, seen, worn);
            }
        }
    }

    fn piece(&self, item: u32, state: u32, palettes: &Palettes) -> Option<Piece> {
        let parent = |item: &&Item| self.items.get(&item.parent);
        let line: Vec<&Item> = std::iter::successors(self.items.get(&item), parent).take(MAX_DEPTH).collect();
        // The wanted state before `base`, the item before its parents.
        let states: Vec<&State> = line
            .iter()
            .flat_map(|item| {
                [state, joaat("base")].into_iter().filter_map(|name| item.states.iter().find(|s| s.name == name))
            })
            .collect();
        let model = states.iter().map(|s| s.model).find(|m| *m != 0)?;
        let colours = line.iter().map(|item| item.palette).find(|p| *p != 0).and_then(|p| palettes.get(&p));
        let picks = line.first().map(|item| item.picks).unwrap_or([NO_PICK; 3]);
        let pick = |colours: &Vec<[u8; 3]>| {
            picks.map(|n| if n == NO_PICK { None } else { colours.get(usize::from(n)).copied() })
        };
        let palette = colours.filter(|c| !c.is_empty()).map(pick);
        // The first number is also what is there when nobody picked a colour:
        // clothes of every colour have it.
        let first = palette.and_then(|[first, ..]| first).filter(|_| picks[0] != 0);
        Some(Piece {
            model,
            head: line.iter().find_map(|item| item.head),
            albedo: states.iter().map(|s| s.albedo).find(|a| *a != 0).unwrap_or(0),
            colour: states.iter().find_map(|s| s.colour),
            picked: first,
            materials: line.iter().map(|item| item.materials).find(|m| *m != 0).unwrap_or(0),
            palette,
            space: states.iter().map(|s| s.space).find(|s| *s != 0).unwrap_or(0),
            covers: states.iter().map(|s| &s.covers).find(|c| !c.is_empty()).cloned().unwrap_or_default(),
        })
    }
}

impl Item {
    fn read(item: Xml) -> Item {
        let tag = |tag: &Xml| tag.attribute("key").map(value_hash) == Some(HEAD);
        let first = |tag: Xml| child(tag, "Value")?.children().find(Xml::is_element).and_then(simple_value);
        Item {
            parent: child_hash(item, PARENT).unwrap_or_default(),
            palette: child_hash(item, PALETTE).unwrap_or_default(),
            picks: PICKS.map(|name| number(item, name).and_then(|n| u8::try_from(n).ok()).unwrap_or(NO_PICK)),
            materials: child_hash(item, MATERIALS).unwrap_or_default(),
            head: list(item, TAGS).into_iter().find(tag).and_then(first).map(|v| value_hash(&v)).filter(|h| *h != 0),
            states: list(item, "States").into_iter().map(State::read).collect(),
        }
    }
}

impl State {
    fn read(state: Xml) -> State {
        let look = child(state, LOOK);
        let key = |name| look.map(|look| number64(look, name)).unwrap_or_default();
        // Alpha, red, green, blue.
        let colour = number(state, COLOUR).filter(|c| *c != 0).map(|c| {
            let [_, r, g, b] = c.to_be_bytes();
            [r, g, b]
        });
        let set = |item: Xml| {
            let segments =
                Segments::read(&item.descendants().filter(Xml::is_element).find_map(simple_value).unwrap_or_default());
            let space = value_hash(item.attribute("key")?);
            (!segments.is_empty()).then_some((space, segments))
        };
        State {
            space: child_hash(state, SPACE).unwrap_or_default(),
            covers: list(state, COVERS).into_iter().filter_map(set).collect(),
            name: child_hash(state, STATE).unwrap_or_default(),
            colour,
            model: key(LOOK_MODEL),
            albedo: key(LOOK_ALBEDO),
        }
    }
}

type Palettes = HashMap<u32, Vec<[u8; 3]>>;

/// The palettes of the settings. Unlike a state's colour these are stored
/// with blue above green above red.
fn palettes(xml: &str) -> Palettes {
    let Ok(doc) = Document::parse(xml) else { return Palettes::new() };
    let Some(all) = doc.descendants().find(|n| n.has_tag_name(PALETTES)) else { return Palettes::new() };
    let colour = |item: Xml| {
        let [_, b, g, r] = simple_value(item)?.parse::<u32>().ok()?.to_be_bytes();
        Some([r, g, b])
    };
    let palette = |p: Xml| {
        Some((child_hash(p, PALETTE_NAME)?, list(p, PALETTE_COLOURS).into_iter().filter_map(colour).collect()))
    };
    all.children().filter_map(palette).collect()
}

/// A ped: the hashes of the names of itself, its kit and its skeleton.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Ped {
    name: u32,
    kit: u64,
    skeleton: u64,
}

fn peds(xml: &str) -> Vec<Ped> {
    let Ok(doc) = Document::parse(xml) else { return Vec::new() };
    let ped = |item| {
        let (kit, skeleton) = (number64(item, PED_KIT), number64(item, PED_SKELETON));
        Some(Ped { name: child_hash(item, "Name")?, kit, skeleton })
    };
    list(doc.root_element(), PEDS).into_iter().filter_map(ped).collect()
}

/// The assemblies of each ped's outfits.
fn outfits(xml: &str) -> HashMap<u32, Vec<u32>> {
    let Ok(doc) = Document::parse(xml) else { return HashMap::new() };
    let of = |item| {
        let outfits = list(item, "value").into_iter().filter_map(|o| child_hash(o, OUTFIT_ASSEMBLY)).collect();
        Some((child_hash(item, "key")?, outfits))
    };
    list(doc.root_element(), OUTFITS).into_iter().filter_map(of).collect()
}

/// The archives with the parts of people and animals.
#[derive(Default)]
struct Models {
    archives: Vec<Arc<Rpf9>>,
    /// Archive and entry, by the 64-bit hash of the name.
    files: HashMap<u64, (usize, usize)>,
    /// The 64-bit by the 32-bit hash, of files whose name is known.
    long: HashMap<u32, u64>,
}

impl Models {
    fn read(game: &Path) -> Models {
        let mut models = Models::default();
        let Some(folder) = Folder::open(game, MODELS) else { return models };
        for archive in folder.archives(|name| name.to_ascii_lowercase().starts_with("metapeds_")) {
            let Ok(entries) = archive.rpf.entries() else { continue };
            let number = models.archives.len();
            for (i, entry) in entries.iter().enumerate() {
                let path = archive.rpf.entry_name(entry);
                let file = path.rsplit('/').next().unwrap_or(&path);
                let Some(stem) = file.strip_suffix(".#dd") else { continue };
                let hash = archive.rpf.name_hash64(entry).unwrap_or_else(|| hash64(stem.as_bytes()));
                models.files.entry(hash).or_insert((number, i));
                models.long.entry(joaat(stem)).or_insert(hash);
            }
            models.archives.push(archive.rpf);
        }
        models
    }
}

/// What is needed to put the people and animals of a game together.
pub(crate) struct Wardrobe {
    peds: Vec<Ped>,
    outfits: HashMap<u32, Vec<u32>>,
    palettes: Palettes,
    models: Models,
    /// The kits' archive, and its entries by the hash of their names.
    kits: Option<(Arc<Rpf9>, HashMap<u64, usize>)>,
}

/// Somebody to put together.
pub(crate) struct Dressed {
    /// The hash of the name of the skeleton.
    pub skeleton: u64,
    pub pieces: Vec<Piece>,
}

impl Wardrobe {
    fn read(game: &Path) -> Wardrobe {
        let xml = |file: &str| {
            let read = crate::metadata::load(game, None, &format!("{DATA}/{file}"));
            read.map(|xml| xml.text).unwrap_or_default()
        };
        let kits = Folder::open(game, KITS).map(|folder| {
            let entries = folder.rpf.entries().unwrap_or_default();
            let hash = |(i, entry)| Some((folder.rpf.name_hash64(entry)?, i));
            let known = entries.iter().enumerate().filter_map(hash).collect();
            (folder.rpf, known)
        });
        Wardrobe {
            peds: peds(&xml("metapeds.#mt")),
            outfits: outfits(&xml("kitped_definitions.#mt")),
            palettes: palettes(&xml("settings.#mt")),
            models: Models::read(game),
            kits,
        }
    }

    /// The ped a file stands for: a kit (`kit` is the hash of the name of
    /// its entry, from whichever archive it was opened), or an animal's own
    /// skeleton (its hash).
    fn ped(&self, file: &str, kit: Option<u64>) -> Option<Ped> {
        let (stem, extension) = file.rsplit_once('.')?;
        if extension.eq_ignore_ascii_case("#kit") {
            let kit = kit?;
            return self.peds.iter().find(|ped| ped.kit == kit).copied();
        }
        own_skeleton(&self.peds, stem)
    }

    /// What the ped of a file wears in its first outfit: the file is its
    /// kit, or the skeleton of an animal. `None` if it is neither, and an
    /// error if the files do not say what to wear.
    pub fn dressed(&self, file: &str, kit: Option<u64>) -> Option<Result<Dressed>> {
        let ped = self.ped(file, kit)?;
        let dress = || {
            let (kits, known) = self.kits.as_ref().context("the game's kits cannot be read")?;
            let index = *known.get(&ped.kit).context("the ped's kit was not found")?;
            let kit = Kit::parse(&crate::metadata::from_rpf9(kits, index)?.text).context("this is not a kit")?;
            let outfits = self.outfits.get(&ped.name).filter(|o| !o.is_empty()).context("the ped has no outfit")?;
            let pieces = first_seen(outfits.iter().map(|outfit| kit.pieces(*outfit, &self.palettes)))
                .context("the game shows nobody here: the ped's kit has only a hidden plane")?;
            Ok(Dressed { skeleton: ped.skeleton, pieces })
        };
        Some(dress())
    }

    /// The file of a piece: its name without extension, archive and entry.
    pub fn file(&self, piece: &Piece) -> Option<(String, Arc<Rpf9>, usize)> {
        let head = piece.head.and_then(|head| self.models.long.get(&head));
        let (archive, i) =
            *head.and_then(|h| self.models.files.get(h)).or_else(|| self.models.files.get(&piece.model))?;
        let rpf = Arc::clone(self.models.archives.get(archive)?);
        let path = rpf.entry_name(rpf.entries().ok()?.get(i)?);
        let file = path.rsplit('/').next().unwrap_or(&path);
        let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem).to_owned();
        Some((stem, rpf, i))
    }
}

/// The model of peds that are only there for the game's scripts: a plane nobody sees.
const HIDDEN: &str = "scextrahiddenpoly_fr1_001_regular_ws00_full";

/// What is worn in the first outfit that is more than a hidden plane.
fn first_seen(mut outfits: impl Iterator<Item = Vec<Piece>>) -> Option<Vec<Piece>> {
    let hidden = hash64(HIDDEN.as_bytes());
    outfits.find(|pieces| pieces.is_empty() || pieces.iter().any(|piece| piece.model != hidden))
}

/// The ped that the skeleton `stem` was made for: the one of the same name,
/// else the first one on it. None for the skeletons people share.
fn own_skeleton(peds: &[Ped], stem: &str) -> Option<Ped> {
    if stem.to_ascii_lowercase().starts_with("ambient_") {
        return None;
    }
    let (name, skeleton) = (joaat(stem), hash64(stem.as_bytes()));
    let on_it = || peds.iter().filter(|ped| ped.skeleton == skeleton);
    on_it().find(|ped| ped.name == name).or_else(|| on_it().next()).copied()
}

/// The wardrobe of a game; read on first use and kept.
pub(crate) fn wardrobe(game: &Path) -> Arc<Wardrobe> {
    static KNOWN: super::cache::PerGame<Wardrobe> = super::cache::PerGame::new();
    KNOWN.get(game, || rage_rpf::in_own_threads(|| Wardrobe::read(game)), |w| !w.peds.is_empty() && w.kits.is_some())
}

/// Below this in every channel a picture is the black one (with a faint
/// pattern) that stands for "the game makes the colour".
const BLACK: u8 = 40;
/// A mask's colours are pure ones: so many percent of its pixels are, of a
/// piece that has a palette, and of a texture nothing is known about.
const MASK_WITH_PALETTE: usize = 50;
const MASK: usize = 97;

/// What a piece's picture is.
#[derive(Debug, PartialEq, Eq)]
enum Picture {
    Colours,
    /// Which palette colour goes where.
    Mask,
    /// Black all over: no picture at all.
    Nothing,
}

fn picture(rgba: &[u8], mask: usize) -> Picture {
    let range = |p: &[u8; 4]| {
        let [r, g, b, _] = *p;
        (u32::from(r.min(g).min(b)), u32::from(r.max(g).max(b)))
    };
    let bright = || rgba.as_chunks::<4>().0.iter().map(range).filter(|(_, most)| *most >= u32::from(BLACK));
    let count = bright().count();
    if count == 0 {
        return Picture::Nothing;
    }
    let pure = bright().filter(|(least, most)| least * 10 < most * 3).count();
    if pure * 100 >= count * mask { Picture::Mask } else { Picture::Colours }
}

/// The pixels of a texture's largest level.
pub(super) fn pixels(texture: &Texture) -> Option<Vec<u8>> {
    let mut rgba = texture.to_rgba()?;
    rgba.truncate(texture.width as usize * texture.height as usize * 4);
    Some(rgba)
}

/// Whether a texture is a picture with colours: not a mask, and not black.
pub(crate) fn has_colours(texture: &Texture) -> bool {
    pixels(texture).is_some_and(|rgba| picture(&rgba, MASK) == Picture::Colours)
}

/// Puts the palette colours on a mask: the first lies below, red puts the
/// second over it and blue the third over both; green is the brightness,
/// half of it leaves the colour as it is. Found by comparing the result with
/// the average colour the kits have for some of these pieces. A colour that
/// is not picked is grey.
fn put_palette(rgba: &mut [u8], palette: [Option<[u8; 3]>; 3]) {
    let [first, second, third] = palette.map(|c| c.unwrap_or([128; 3]).map(|c| f32::from(c) / 255.0));
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let [red, green, blue, _] = pixel.map(|c| f32::from(c) / 255.0);
        for c in 0..3 {
            let below = first[c] + (second[c] - first[c]) * red;
            let colour = below + (third[c] - below) * blue;
            let lit = if green < 0.5 { 2.0 * colour * green } else { 1.0 - 2.0 * (1.0 - colour) * (1.0 - green) };
            pixel[c] = (lit * 255.0).round() as u8;
        }
        pixel[3] = 255;
    }
}

/// What a piece is coloured with.
#[derive(Debug)]
pub(crate) struct Colouring {
    /// A texture with data, or only the name of one in the pools.
    pub texture: Texture,
    /// Whether it comes from the piece's own picture, and not from a colour
    /// for the whole piece.
    pub picture: bool,
}

/// How a piece is coloured; `None` if the files have no colour for it.
/// `stored` reads a texture of the pools.
pub(crate) fn colouring(piece: &Piece, stored: &dyn Fn(u64) -> Option<Texture>) -> Option<Colouring> {
    let found = (piece.albedo != 0).then(|| stored(piece.albedo)).flatten();
    let read = found.and_then(|texture| Some((pixels(&texture)?, texture)));
    if let Some((mut rgba, texture)) = read {
        let mask = if piece.palette.is_some() { MASK_WITH_PALETTE } else { MASK };
        match (picture(&rgba, mask), piece.palette) {
            (Picture::Nothing, _) => {}
            (Picture::Mask, Some(palette)) => {
                put_palette(&mut rgba, palette);
                let picked = palette.map(|c| c.map_or("-".to_owned(), |[r, g, b]| format!("{r:02x}{g:02x}{b:02x}")));
                let name = format!("{} ({})", texture.name, picked.join(" "));
                let plain = super::models::plain_texture(&name, [0; 3]);
                let texture = Texture { width: texture.width, height: texture.height, data: rgba, ..plain };
                return Some(Colouring { texture, picture: true });
            }
            _ => return Some(Colouring { texture: Texture { data: Vec::new(), ..texture }, picture: true }),
        }
    }
    Some(Colouring { texture: plain(piece.colour.or(piece.picked)?), picture: false })
}

/// How far apart (of 255, over the channels) the average colour of a piece and the first colour of its
/// materials are at most: what is farther has a print or a pattern that is not read. Of five eighths of
/// the pieces with both it is less.
const SAME: u32 = 32;

/// Whether the colours of the set of materials are those of the piece; without an average colour
/// nothing speaks against them.
pub(crate) fn fits(piece: &Piece, slots: &super::surfaces::Slots) -> bool {
    let (Some(average), Some(first)) = (piece.colour, slots[0]) else { return true };
    let apart: u32 = first.iter().zip(average).map(|(a, b)| u32::from(a.abs_diff(b))).sum();
    apart <= SAME * 3
}

/// A plain texture of an average colour, named after it.
fn plain([r, g, b]: [u8; 3]) -> Texture {
    super::models::plain_texture(&format!("{r:02x}{g:02x}{b:02x} (average colour)"), [r, g, b])
}

/// The average colour of a texture, without its transparency.
pub(crate) fn average(texture: &Texture) -> Option<Texture> {
    let rgba = pixels(texture)?;
    let all = rgba.as_chunks::<4>().0;
    let sum = |c: usize| all.iter().map(|pixel| usize::from(pixel[c])).sum::<usize>();
    let mean = |c: usize| sum(c).checked_div(all.len()).map(|mean| mean as u8);
    Some(plain([mean(0)?, mean(1)?, mean(2)?]))
}

#[cfg(test)]
mod tests;
