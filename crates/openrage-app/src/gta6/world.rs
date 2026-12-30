//! The map of GTA VI: where its map files (`.#map`) are, what they place, and
//! the models for it.
//!
//! A map file covers a small piece of the world, and there are more than
//! 160,000, so reading all of them takes a few minutes. What is needed of
//! them is kept (`<cache dir>/openrage/gta6-world-<game>.bin`) until the search
//! index changes.
//!
//! A map file places objects one by one and in lists of instances (rocks,
//! trees: 26 million places in all). Objects and lists form levels of detail:
//! each may name another that stands for it from afar, in the same file or in
//! one the file names. How far an object is seen is said by its map file or
//! else by its kind (`.#typ`). `docs/scarlett-engine-notes.md` has what the
//! game does with these.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use crate::world::Levels;
use anyhow::{Context, Result};
use rage_core::bytes::LeRead;
use rage_core::hash::joaat;
use rage_formats::drawable::Drawable;
use rage_formats::math::{self, Mat4};
use rage_rpf::Rpf9;
use rage_rpf::vfs::Node as Node9;
use rayon::prelude::*;

use super::tints;
use crate::models::LoadedModel;
use crate::world::MapScene;

const MAGIC: &[u8; 8] = b"ORG6MAP4";

/// Levels of detail: the models seen close, and the ones that stand for whole
/// neighbourhoods from afar.
const CLOSE: [u8; 2] = [0, 5];
/// The level the whole map is shown in from afar. Two more stand above it (4
/// and 6), for whole regions.
const FAR: u8 = 3;
/// The level of the objects that stand for close ones.
const NEXT: u8 = 1;

/// Where one of a list of instances stands: three rows of four numbers, the
/// place last in each.
pub type Rows = [f32; 12];

/// Each row is one of the model's axes, then one coordinate of its place.
fn rows_matrix(r: &Rows) -> Mat4 {
    [r[0], r[1], r[2], 0.0, r[4], r[5], r[6], 0.0, r[8], r[9], r[10], 0.0, r[3], r[7], r[11], 1.0]
}

/// The arrays of a map file that are not read as text: the instances.
const FOLDED: [&str; 1] = ["InstanceList"];
/// The bytes of an instance; its place is the first 48.
const INSTANCE: usize = 64;

/// What a map file in an archive places.
fn map_of(rpf: &Rpf9, i: usize) -> Option<Placements> {
    let (text, folded) = crate::metadata::folded_from_rpf9(rpf, i, &FOLDED).ok()?;
    Some(read_map_with(&text, &folded))
}
/// How well textures are read in views of many models.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quality {
    /// Seen from kilometres away.
    Far,
    Near,
    /// From up close: normal and specular maps too.
    Close,
}

impl Quality {
    fn side(self) -> u32 {
        match self {
            Self::Far => 256,
            Self::Near => 512,
            Self::Close => 1024,
        }
    }
}

/// Something a map file places.
#[derive(Debug, Clone, Default, PartialEq)]
struct Object {
    /// Hash of the model's name; once settled, that of the model in its colours ([`tints::key`]).
    model: u32,
    /// The row of the model's palettes that colours it.
    tint: u16,
    position: [f32; 3],
    rotation: [f32; 4],
    scale: [f32; 2],
    /// From how far it is seen (metres); 0 if the file does not say.
    far: f32,
    /// A list of instances (rocks, trees) stands in these places, not in the
    /// one above, which is the middle of them.
    instances: Vec<Rows>,
}

impl Object {
    fn transform(&self) -> Mat4 {
        let [x, y, z, w] = self.rotation;
        let [flat, high] = self.scale;
        math::from_trs(self.position, [-x, -y, -z, w], [flat, flat, high])
    }

    /// Where its model stands: once, or once for each instance.
    fn places(&self, out: &mut Vec<Mat4>) {
        if self.instances.is_empty() {
            out.push(self.transform());
        } else {
            out.extend(self.instances.iter().map(rows_matrix));
        }
    }
}

/// An object that stands for others from afar: for those whose parent it is.
#[derive(Debug, Clone, PartialEq)]
struct Node {
    /// The map file (the hash of its name) and the place in it.
    key: (u32, u32),
    parent: Option<(u32, u32)>,
    level: u8,
    /// Nearer than this, the others are shown.
    reach: f32,
    /// A list of instances whose places are read with its map file when the
    /// camera is near: there are ten million of them.
    listed: bool,
    object: Object,
}

/// A map file that is read when the camera is near.
#[derive(Debug, Clone, Default, PartialEq)]
struct MapFile {
    path: String,
    /// The box around what it places.
    lo: [f32; 3],
    hi: [f32; 3],
    /// How far from that box the game wants the file (metres).
    margin: f32,
}

/// What is kept of the map files.
#[derive(Debug, Default, PartialEq)]
pub struct Map {
    /// The map files with close objects, or with lists of instances that
    /// stand for close ones.
    files: Vec<MapFile>,
    /// The objects that stand for others from afar.
    nodes: Vec<Node>,
    /// Models in dictionaries, by the hash of their name: the dictionary and
    /// the place in it.
    children: HashMap<u32, (String, u16)>,
    /// From how far each kind of object is seen, by the hash of its name
    /// (from the `.#typ` files).
    far: HashMap<u32, f32>,
    /// Kinds whose model has another name.
    assets: HashMap<u32, u32>,
}

impl Map {
    /// From how far an object is seen: what its map file says, or else what
    /// its kind says; 0 if neither does.
    fn far_of(&self, object: &Object) -> f32 {
        if object.far > 0.0 { object.far } else { self.far.get(&object.model).copied().unwrap_or(0.0) }
    }

    /// An object as it is drawn: with its model's name and how far it is seen.
    fn settled(&self, mut object: Object) -> Object {
        object.far = self.far_of(&object);
        object.model = tints::key(self.assets.get(&object.model).copied().unwrap_or(object.model), object.tint);
        object
    }
}

/// Files of the index, by the archive they are in.
fn by_archive(list: Vec<(String, String)>, keep: impl Fn(&str) -> bool) -> BTreeMap<String, Vec<String>> {
    let mut found: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (_, vpath) in list.into_iter().filter(|(_, v)| keep(v)) {
        if let Some((archive, file)) = vpath.rsplit_once(".rpf/") {
            found.entry(format!("{archive}.rpf")).or_default().push(file.to_owned());
        }
    }
    found
}

fn each_file(
    game: &Path,
    archives: &BTreeMap<String, Vec<String>>,
    work: impl Fn(&Rpf9, usize, String) + Sync,
    done: &(dyn Fn() + Sync),
) {
    archives.par_iter().for_each(|(archive, files)| {
        let Ok((Node9::Rpf9Dir(rpf, _), _)) = rage_mods::resolve(game, archive, None) else { return };
        let Ok(entries) = rpf.entries() else { return };
        files.par_iter().for_each(|file| {
            if let Some(i) = rpf.find(&entries, file) {
                work(&rpf, i, format!("{archive}/{file}"));
            }
            done();
        });
    });
}

/// The part of the text between two others.
fn between<'a>(line: &'a str, start: &str, end: &str) -> Option<&'a str> {
    line.strip_prefix(start)?.split(end).next()
}

fn attributes<const N: usize>(line: &str, names: [&str; N]) -> Option<[f32; N]> {
    let mut out = [0.0; N];
    for (out, name) in out.iter_mut().zip(names) {
        let at = line.find(&format!(" {name}=\""))? + name.len() + 3;
        *out = line[at..].split('"').next()?.parse().ok()?;
    }
    Some(out)
}

/// The hash a name in the XML stands for.
fn name_hash(name: &str) -> u32 {
    let hash = name.strip_prefix("hash_").filter(|h| h.len() == 8).and_then(|h| u32::from_str_radix(h, 16).ok());
    hash.unwrap_or_else(|| joaat(name))
}

/// What a map file holds.
#[derive(Default)]
struct Placements {
    /// Hash of the file's name.
    name: u32,
    /// The box around what it places.
    extent: Option<[[f32; 3]; 2]>,
    /// How far around that box the file is wanted: the game's box for that
    /// is wider by this.
    margin: f32,
    /// In the order of the file: its objects, then its lists of instances.
    /// What stands for an object is named by its place in this order.
    entries: Vec<Entry>,
}

/// A placed object with its place among the levels of detail.
struct Entry {
    level: u8,
    parent: Option<(u32, u32)>,
    reach: f32,
    object: Object,
}

impl Entry {
    /// A list of instances that stands for close objects.
    fn is_listed(&self) -> bool {
        self.level == NEXT && !self.object.instances.is_empty()
    }
}

impl Placements {
    fn has_close(&self) -> bool {
        self.entries.iter().any(|e| CLOSE.contains(&e.level))
    }

    /// Whether the file is read when the camera is near.
    fn is_streamed(&self) -> bool {
        self.entries.iter().any(|e| CLOSE.contains(&e.level) || e.is_listed())
    }

    fn close(self) -> impl Iterator<Item = Object> {
        self.entries.into_iter().filter(|e| CLOSE.contains(&e.level)).map(|e| e.object)
    }
}

/// What a map file places. The XML is read by lines: there is a lot of it,
/// and it is our own.
fn read_map(xml: &str) -> Placements {
    read_map_with(xml, &[])
}

/// [`read_map`] of a text whose instances were kept as bytes (`folded`).
fn read_map_with(xml: &str, folded: &[Vec<u8>]) -> Placements {
    let mut reader = MapReader {
        folded,
        map: Placements::default(),
        lo: None,
        hi: None,
        wanted: [None, None],
        now: Object { rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 2], ..Object::default() },
        parents: Vec::new(),
        in_parents: false,
        in_entities: false,
        in_extensions: false,
        rows: None,
        reach: 0.0,
        parent_index: -1.0,
    };
    for line in xml.lines().map(str::trim) {
        reader.line(line);
    }
    reader.map.extent = reader.lo.zip(reader.hi).map(|(lo, hi)| [lo, hi]);
    reader.map.margin = reader.margin();
    reader.map
}

/// The `value` attribute of a line.
fn value(line: &str) -> Option<f32> {
    attributes(line, ["value"]).map(|[v]| v)
}

/// State of [`read_map`] between the lines of a map file.
struct MapReader<'a> {
    /// The instances that the text only counts.
    folded: &'a [Vec<u8>],
    map: Placements,
    lo: Option<[f32; 3]>,
    hi: Option<[f32; 3]>,
    /// The box in which the game wants the file.
    wanted: [Option<[f32; 3]>; 2],
    now: Object,
    /// The files with the objects that stand for this one's.
    parents: Vec<u32>,
    in_parents: bool,
    in_entities: bool,
    in_extensions: bool,
    /// The numbers of an instance's place read so far.
    rows: Option<Vec<f32>>,
    reach: f32,
    parent_index: f32,
}

impl MapReader<'_> {
    /// The instances of a list, from their bytes.
    fn folded_line(&mut self, line: &str) {
        let number = between(line, "<InstanceList folded=\"", "\"").and_then(|n| n.parse::<usize>().ok());
        let (Some(bytes), Some(entry)) = (number.and_then(|n| self.folded.get(n)), self.map.entries.last_mut()) else {
            return;
        };
        let rows =
            bytes.as_chunks::<INSTANCE>().0.iter().map(|b| std::array::from_fn(|k| b.f32_at(k * 4).unwrap_or(0.0)));
        entry.object.instances.extend(rows);
    }

    /// How much wider the box is in which the game wants the file.
    fn margin(&self) -> f32 {
        let ([Some(wide_lo), Some(wide_hi)], Some(lo), Some(hi)) = (self.wanted, self.lo, self.hi) else { return 0.0 };
        (0..3).map(|k| (lo[k] - wide_lo[k]).max(wide_hi[k] - hi[k])).fold(0.0, f32::max)
    }

    /// A line of an instance's place; they end with `</InstMat>`.
    fn row_line(&mut self, line: &str) {
        let Some(rows) = &mut self.rows else { return };
        if line != "</InstMat>" {
            rows.extend(line.split(',').filter_map(|v| v.trim().parse::<f32>().ok()));
            return;
        }
        let rows = self.rows.take().unwrap_or_default();
        if let (Ok(rows), Some(entry)) = (Rows::try_from(rows), self.map.entries.last_mut()) {
            entry.object.instances.push(rows);
        }
    }

    fn line(&mut self, line: &str) {
        if self.rows.is_some() {
            self.row_line(line);
        } else if self.in_extensions {
            self.in_extensions = line != "</extensions>";
        } else if self.in_entities {
            self.entity_line(line);
        } else {
            self.outer_line(line);
        }
    }

    /// A line between `<entities>` and `</entities>`.
    fn entity_line(&mut self, line: &str) {
        if line == "<extensions>" || line.starts_with("<extensions ") && !line.ends_with("/>") {
            self.in_extensions = true;
        } else if line == "</entities>" || line == "</PropInstanceList>" {
            self.in_entities = false;
        } else if line == "<InstMat>" {
            self.rows = Some(Vec::with_capacity(12));
        } else if line.starts_with("<InstanceList folded=") {
            self.folded_line(line);
        } else if let Some(name) = between(line, "<archetypeName>", "<") {
            self.now.model = name_hash(name);
        } else {
            self.entity_field(line);
        }
    }

    fn entity_field(&mut self, line: &str) {
        if line.starts_with("<position ") {
            self.now.position = attributes(line, ["x", "y", "z"]).unwrap_or_default();
        } else if line.starts_with("<rotation ") {
            self.now.rotation = attributes(line, ["x", "y", "z", "w"]).unwrap_or([0.0, 0.0, 0.0, 1.0]);
        } else if line.starts_with("<scaleXY ") {
            self.now.scale[0] = value(line).unwrap_or(1.0);
        } else if line.starts_with("<scaleZ ") {
            self.now.scale[1] = value(line).unwrap_or(1.0);
        } else if line.starts_with("<tintValue ") {
            self.now.tint = value(line).unwrap_or(0.0) as u16;
        } else if line.starts_with("<parentIndex ") {
            self.parent_index = value(line).unwrap_or(-1.0);
        } else if line.starts_with("<childLodDist ") {
            self.reach = value(line).unwrap_or(0.0);
        } else if line.starts_with("<lodDist ") {
            self.now.far = value(line).unwrap_or(0.0).max(0.0);
        } else {
            self.entity_lod(line);
        }
    }

    fn entity_lod(&mut self, line: &str) {
        if line.starts_with("<lodLevel ") {
            let level = value(line).map_or(u8::MAX, |v| v as u8);
            self.map.entries.push(Entry { level, parent: None, reach: self.reach, object: self.now.clone() });
            // An instance list has no such value, and must not take that of the object before it.
            self.now.tint = 0;
        } else if line.starts_with("<hash_84799847 ")
            && let (Some(entry), Some(file)) = (self.map.entries.last_mut(), value(line))
            && self.parent_index >= 0.0
        {
            // In one of the files this one names, or (-1) in this file.
            let file = if file >= 0.0 { self.parents.get(file as usize).copied() } else { Some(self.map.name) };
            entry.parent = file.map(|file| (file, self.parent_index as u32));
        }
    }

    /// A line outside the entities and their extensions.
    fn outer_line(&mut self, line: &str) {
        // The lists of instances come after the objects, and count on from them.
        if line.starts_with("<entities>") || line.starts_with("<entities ") || line.starts_with("<PropInstanceList ") {
            self.in_entities = !line.ends_with("/>");
        } else if line == "<hash_75D16ADF>" {
            self.in_parents = true;
        } else if line == "</hash_75D16ADF>" {
            self.in_parents = false;
        } else if let Some(name) = between(line, "<Item>", "<").filter(|_| self.in_parents) {
            self.parents.push(name_hash(name));
        } else if let Some(name) = between(line, "<name>", "<").filter(|_| self.map.name == 0) {
            self.map.name = name_hash(name);
        } else if line.starts_with("<streamingExtentsMin") {
            self.wanted[0] = attributes(line, ["x", "y", "z"]);
        } else if line.starts_with("<streamingExtentsMax") {
            self.wanted[1] = attributes(line, ["x", "y", "z"]);
        } else if line.starts_with("<entitiesExtentsMin") {
            self.lo = attributes(line, ["x", "y", "z"]);
        } else if line.starts_with("<entitiesExtentsMax") {
            self.hi = attributes(line, ["x", "y", "z"]);
        }
    }
}

/// The hashes of the names of a dictionary's models.
fn dictionary(system: &[u8]) -> Vec<u32> {
    let list = system.u64_at(32).and_then(|p| usize::try_from(p.checked_sub(0x5000_0000)?).ok());
    let count = system.u16_at(40).unwrap_or(0);
    let Some(list) = list else { return Vec::new() };
    (0..usize::from(count)).map_while(|i| system.u32_at(list.checked_add(i * 4)?)).collect()
}

/// How far the objects that a node stands for are seen, by the node's key.
type Seen = Vec<((u32, u32), f32)>;

/// What a map file gives to the map, with how far the objects are seen that
/// each of its nodes stands for.
fn file_part(map: &Map, vpath: String, placements: Placements) -> (Option<MapFile>, Vec<Node>, Seen) {
    let file = placements.extent.filter(|_| placements.is_streamed()).map(|[lo, hi]| MapFile {
        path: vpath,
        lo,
        hi,
        margin: placements.margin,
    });
    let name = placements.name;
    let (mut nodes, mut seen) = (Vec::new(), Vec::new());
    for (k, e) in placements.entries.into_iter().enumerate() {
        let listed = e.is_listed();
        let mut object = map.settled(e.object);
        if let Some(parent) = e.parent {
            seen.push((parent, object.far));
        }
        if CLOSE.contains(&e.level) {
            continue;
        }
        if listed {
            object.instances = Vec::new();
        }
        nodes.push(Node { key: (name, k as u32), parent: e.parent, level: e.level, reach: e.reach, listed, object });
    }
    (file, nodes, seen)
}

/// A node that does not say from how near the objects it stands for are
/// shown lets each be seen as far as it says itself.
fn settle_reach(nodes: &mut [Node], seen: Vec<((u32, u32), f32)>) {
    let mut farthest: HashMap<(u32, u32), f32> = HashMap::new();
    for (parent, far) in seen {
        let known = farthest.entry(parent).or_insert(far);
        *known = known.max(far);
    }
    for node in nodes.iter_mut().filter(|n| n.reach <= 0.0) {
        node.reach = farthest.get(&node.key).copied().unwrap_or(0.0);
    }
}

fn build(game: &Path, index: &rage_index::Index, progress: &(dyn Fn(usize, usize) + Sync)) -> Result<Map> {
    let maps = by_archive(index.files_with_extensions(&[".#map"])?, |_| true);
    let kinds = by_archive(index.files_with_extensions(&[".#typ"])?, |_| true);
    // The packs have dictionaries of map models, too.
    let dictionaries = by_archive(index.files_with_extensions(&[".#dd"])?, |_| true);
    let total = maps.values().chain(dictionaries.values()).chain(kinds.values()).map(Vec::len).sum();
    let count = AtomicUsize::new(0);
    let done = || {
        let n = count.fetch_add(1, Ordering::Relaxed) + 1;
        if n.is_multiple_of(500) {
            progress(n, total);
        }
    };
    let types = Mutex::new(types::Types::default());
    each_file(
        game,
        &kinds,
        |rpf, i, _| {
            let Ok(xml) = crate::metadata::from_rpf9(rpf, i) else { return };
            types.lock().unwrap_or_else(|e| e.into_inner()).extend(types::read_types(&xml.text));
        },
        &done,
    );
    let types = types.into_inner().unwrap_or_else(|e| e.into_inner());
    let kinds = Map { far: types.far, assets: types.assets, ..Map::default() };
    let parts = Mutex::new((Vec::new(), Vec::new(), Vec::new()));
    each_file(
        game,
        &maps,
        |rpf, i, vpath| {
            let Some(placements) = map_of(rpf, i) else { return };
            let (file, nodes, seen) = file_part(&kinds, vpath, placements);
            let mut parts = parts.lock().unwrap_or_else(|e| e.into_inner());
            parts.0.extend(file);
            parts.1.extend(nodes);
            parts.2.extend(seen);
        },
        &done,
    );
    let (files, mut nodes, seen) = parts.into_inner().unwrap_or_else(|e| e.into_inner());
    settle_reach(&mut nodes, seen);
    let map = Mutex::new(Map { files, nodes, ..kinds });
    let lock = || map.lock().unwrap_or_else(|e| e.into_inner());
    each_file(
        game,
        &dictionaries,
        |rpf, i, vpath| {
            let Ok(entries) = rpf.entries() else { return };
            let Some((system, _)) = rpf.resource_parts(&entries[i]) else { return };
            let Ok(start) = rpf.read_start(&entries[i], system as usize) else { return };
            let names = dictionary(&start);
            let mut map = lock();
            // A name in two dictionaries: the one of the map's own folders,
            // or else the first by path, so that every build gives the same.
            let rank = |path: &str| (!path.contains("/map/"), path.to_owned());
            for (k, name) in names.into_iter().enumerate() {
                let known = map.children.entry(name).or_insert_with(|| (vpath.clone(), k as u16));
                if rank(&vpath) < rank(&known.0) {
                    *known = (vpath.clone(), k as u16);
                }
            }
        },
        &done,
    );
    let mut map = map.into_inner().unwrap_or_else(|e| e.into_inner());
    map.files.sort_by(|a, b| a.path.cmp(&b.path));
    map.nodes.sort_by_key(|n| n.key);
    Ok(map)
}

fn cache_path(game: &Path) -> Option<PathBuf> {
    crate::paths::game_cache(game, "gta6-world", "bin")
}

fn encode(map: &Map, stamp: i64) -> Vec<u8> {
    let mut out = Vec::from(MAGIC);
    out.extend(stamp.to_le_bytes());
    let text = |out: &mut Vec<u8>, s: &str| {
        out.extend((s.len() as u32).to_le_bytes());
        out.extend(s.as_bytes());
    };
    let floats = |out: &mut Vec<u8>, v: &[f32]| v.iter().for_each(|f| out.extend(f.to_le_bytes()));
    out.extend((map.files.len() as u32).to_le_bytes());
    for file in &map.files {
        text(&mut out, &file.path);
        floats(&mut out, &file.lo);
        floats(&mut out, &file.hi);
        floats(&mut out, &[file.margin]);
    }
    out.extend((map.nodes.len() as u32).to_le_bytes());
    for n in &map.nodes {
        let parent = n.parent.unwrap_or((u32::MAX, u32::MAX));
        let level = u32::from(n.level) | u32::from(n.listed) << 8;
        let (model, tint) = tints::of(n.object.model);
        for v in [n.key.0, n.key.1, parent.0, parent.1, level, model, u32::from(tint)] {
            out.extend(v.to_le_bytes());
        }
        floats(&mut out, &[n.reach, n.object.far]);
        floats(&mut out, &n.object.position);
        floats(&mut out, &n.object.rotation);
        floats(&mut out, &n.object.scale);
        out.extend((n.object.instances.len() as u32).to_le_bytes());
        n.object.instances.iter().for_each(|rows| floats(&mut out, rows));
    }
    // Dictionaries once, then their models.
    let mut by_path: BTreeMap<&str, Vec<(u32, u16)>> = BTreeMap::new();
    for (name, (path, k)) in &map.children {
        by_path.entry(path).or_default().push((*name, *k));
    }
    out.extend((by_path.len() as u32).to_le_bytes());
    for (path, models) in by_path {
        text(&mut out, path);
        out.extend((models.len() as u32).to_le_bytes());
        for (name, k) in models {
            out.extend(name.to_le_bytes());
            out.extend(u32::from(k).to_le_bytes());
        }
    }
    out.extend((map.far.len() as u32).to_le_bytes());
    for (name, far) in &map.far {
        out.extend(name.to_le_bytes());
        out.extend(far.to_le_bytes());
    }
    out.extend((map.assets.len() as u32).to_le_bytes());
    for (name, asset) in &map.assets {
        out.extend(name.to_le_bytes());
        out.extend(asset.to_le_bytes());
    }
    out
}

fn decode(data: &[u8], stamp: i64) -> Option<Map> {
    let rest = data.strip_prefix(MAGIC)?.strip_prefix(&stamp.to_le_bytes())?;
    let mut reader = Reader { data: rest, at: 0 };
    let mut map = Map::default();
    reader.read_files(&mut map)?;
    reader.read_nodes(&mut map)?;
    reader.read_dictionaries(&mut map)?;
    reader.read_kinds(&mut map)?;
    Some(map)
}

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn floats<const N: usize>(&mut self) -> Option<[f32; N]> {
        let mut out = [0.0; N];
        for f in &mut out {
            *f = f32::from_bits(self.number()?);
        }
        Some(out)
    }

    fn read_files(&mut self, map: &mut Map) -> Option<()> {
        for _ in 0..self.number()? {
            let path = self.text()?;
            let (lo, hi, [margin]) = (self.floats()?, self.floats()?, self.floats()?);
            map.files.push(MapFile { path, lo, hi, margin });
        }
        Some(())
    }

    fn read_nodes(&mut self, map: &mut Map) -> Option<()> {
        for _ in 0..self.number()? {
            map.nodes.push(self.read_node()?);
        }
        Some(())
    }

    fn read_node(&mut self) -> Option<Node> {
        let (key, parent) = (self.pair()?, self.pair()?);
        let (level, model, tint) = (self.number()?, self.number()?, self.number()? as u16);
        let [reach, far] = self.floats()?;
        let mut object = self.read_object(tints::key(model, tint))?;
        object.tint = tint;
        object.far = far;
        let parent = (parent.0 != u32::MAX).then_some(parent);
        Some(Node { key, parent, level: level as u8, reach, listed: level >> 8 == 1, object })
    }

    fn pair(&mut self) -> Option<(u32, u32)> {
        Some((self.number()?, self.number()?))
    }

    fn read_object(&mut self, model: u32) -> Option<Object> {
        let mut object = Object {
            model,
            position: self.floats()?,
            rotation: self.floats()?,
            scale: self.floats()?,
            ..Object::default()
        };
        // No more than the data can hold: a cut-off file must not ask for memory.
        let count = (self.number()? as usize).min(self.data.len() / 48);
        for _ in 0..count {
            object.instances.push(self.floats()?);
        }
        Some(object)
    }

    fn read_kinds(&mut self, map: &mut Map) -> Option<()> {
        for _ in 0..self.number()? {
            let (name, far) = (self.number()?, f32::from_bits(self.number()?));
            map.far.insert(name, far);
        }
        for _ in 0..self.number()? {
            let (name, asset) = self.pair()?;
            map.assets.insert(name, asset);
        }
        Some(())
    }

    fn read_dictionaries(&mut self, map: &mut Map) -> Option<()> {
        for _ in 0..self.number()? {
            let path = self.text()?;
            for _ in 0..self.number()? {
                let (name, k) = (self.number()?, self.number()?);
                map.children.insert(name, (path.clone(), k as u16));
            }
        }
        Some(())
    }

    fn number(&mut self) -> Option<u32> {
        let v = self.data.u32_at(self.at)?;
        self.at += 4;
        Some(v)
    }

    fn text(&mut self) -> Option<String> {
        let len = self.number()? as usize;
        let bytes = self.data.get(self.at..self.at.checked_add(len)?)?;
        self.at += len;
        String::from_utf8(bytes.to_vec()).ok()
    }
}

/// The game's map: kept, or read from its map files. `progress` gets the files
/// read and their number.
pub fn load(game: &Path, progress: &(dyn Fn(usize, usize) + Sync)) -> Result<Arc<Map>> {
    static LOADED: Mutex<Option<(PathBuf, i64, Arc<Map>)>> = Mutex::new(None);
    let index = open_index(game)?;
    let stamp = index.changed_at()?.unwrap_or(0) ^ super::install::changed_map_files(game);
    let mut loaded = LOADED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((of, at, map)) = &*loaded
        && of == game
        && *at == stamp
    {
        return Ok(Arc::clone(map));
    }
    let path = cache_path(game).context("no cache directory")?;
    let map = match std::fs::read(&path).ok().and_then(|data| decode(&data, stamp)) {
        Some(map) => map,
        None => {
            let map = rage_rpf::in_own_threads(|| build(game, &index_of(game)?, progress))?;
            let partial = path.with_extension("bin.part");
            // The cache only saves time.
            let _ = std::fs::write(&partial, encode(&map, stamp)).and_then(|()| std::fs::rename(&partial, &path));
            map
        }
    };
    let map = Arc::new(map);
    *loaded = Some((game.to_path_buf(), stamp, Arc::clone(&map)));
    Ok(map)
}

fn index_of(game: &Path) -> Result<rage_index::Index> {
    let path = crate::index_path(game).filter(|p| p.exists()).context("the search index is not built yet")?;
    Ok(rage_index::Index::open(&path)?)
}

fn open_index(game: &Path) -> Result<rage_index::Index> {
    let index = index_of(game)?;
    anyhow::ensure!(index.is_complete()?, "the search index is still being built");
    Ok(index)
}

/// Where a model is.
#[derive(Debug, Clone)]
enum Source {
    File(String),
    Child(String, u16),
}

/// The files of models, by the hash of their name.
fn model_files(game: &Path) -> Result<HashMap<u32, String>> {
    let list = open_index(game)?.files_with_extensions(&[".#dr", ".#ft"])?;
    let mut found = HashMap::with_capacity(list.len());
    for (name, vpath) in list {
        if let Some((stem, _)) = name.rsplit_once('.') {
            found.entry(joaat(stem)).or_insert(vpath);
        }
    }
    Ok(found)
}

/// A loaded model: the hash of its name, its name, and itself.
pub type Loaded = (u32, String, LoadedModel);

/// Where the game's models are.
struct Models<'a> {
    game: &'a Path,
    files: &'a HashMap<u32, String>,
    map: &'a Map,
    /// The archives opened before, to be used again.
    opened: Option<&'a Opened>,
}

/// Archives models were read from, by their paths. Opening one takes far
/// longer than reading a model from it (a fifth of a second against a few
/// milliseconds), and a map is read a few models at a time.
type Opened = Mutex<HashMap<String, Arc<Rpf9>>>;

/// No more opened archives than this are kept.
const OPENED_MOST: usize = 2048;

impl Models<'_> {
    fn source(&self, model: u32) -> Option<Source> {
        let (model, _) = tints::of(model);
        let file = self.files.get(&model).map(|file| Source::File(file.clone()));
        file.or_else(|| self.map.children.get(&model).map(|(file, k)| Source::Child(file.clone(), *k)))
    }

    /// The archive at this path, opened now or before.
    fn open(&self, archive: &str) -> Option<Arc<Rpf9>> {
        let kept = |opened: &Opened| opened.lock().unwrap_or_else(|e| e.into_inner()).get(archive).cloned();
        if let Some(rpf) = self.opened.and_then(kept) {
            return Some(rpf);
        }
        let Ok((Node9::Rpf9Dir(rpf, _), _)) = rage_mods::resolve(self.game, archive, None) else { return None };
        if let Some(opened) = self.opened {
            let mut opened = opened.lock().unwrap_or_else(|e| e.into_inner());
            if opened.len() >= OPENED_MOST {
                opened.clear();
            }
            opened.insert(archive.to_owned(), Arc::clone(&rpf));
        }
        Some(rpf)
    }

    /// Loads models; those that cannot be read are left out.
    fn load(&self, wanted: &[u32], quality: Quality, progress: &(dyn Fn(usize, usize) + Sync)) -> Vec<Loaded> {
        // Archives are opened once: that takes longer than reading a model.
        let mut archives: BTreeMap<String, Vec<(String, u32, Source)>> = BTreeMap::new();
        for &model in wanted {
            let Some(source) = self.source(model) else { continue };
            let (Source::File(vpath) | Source::Child(vpath, _)) = &source;
            if let Some((archive, file)) = vpath.rsplit_once(".rpf/") {
                archives.entry(format!("{archive}.rpf")).or_default().push((file.to_owned(), model, source));
            }
        }
        let total = archives.values().map(Vec::len).sum();
        let count = &AtomicUsize::new(0);
        progress(0, total);
        archives
            .into_par_iter()
            .flat_map(|(archive, files)| {
                let opened = self.open(&archive).and_then(|rpf| rpf.entries().ok().map(|entries| (rpf, entries)));
                files.into_par_iter().filter_map(move |(file, model, source)| {
                    let loaded = opened.as_ref().and_then(|(rpf, entries)| {
                        let i = rpf.find(entries, &file)?;
                        crate::progress::quietly(|| load_model(self.game, rpf, i, &source, tints::of(model).1, quality))
                            .ok()
                    });
                    progress(count.fetch_add(1, Ordering::Relaxed) + 1, total);
                    loaded.map(|(name, loaded)| (model, name, loaded))
                })
            })
            .collect()
    }
}

/// Puts objects together: every model once, with all its places.
fn scene(
    game: &Path,
    map: &Map,
    objects: &[Object],
    quality: Quality,
    progress: &(dyn Fn(usize, usize) + Sync),
) -> Result<MapScene> {
    let files = model_files(game)?;
    let models = Models { game, files: &files, map, opened: None };
    let mut places: HashMap<u32, Vec<Mat4>> = HashMap::new();
    for o in objects {
        o.places(places.entry(o.model).or_default());
    }
    let (wanted, unknown): (Vec<u32>, Vec<u32>) = places.keys().partition(|m| models.source(**m).is_some());
    let mut missing: Vec<(String, usize)> =
        unknown.into_iter().map(|m| (rage_formats::names::value(tints::of(m).0), places[&m].len())).collect();
    missing.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let loaded = models.load(&wanted, quality, progress);
    let models = loaded
        .into_iter()
        .map(|(model, name, loaded)| (name, loaded, places.remove(&model).unwrap_or_default()))
        .collect();
    Ok(MapScene { models, objects: objects.len(), missing })
}

fn load_model(
    game: &Path,
    rpf: &Rpf9,
    i: usize,
    source: &Source,
    tint: u16,
    quality: Quality,
) -> Result<(String, LoadedModel)> {
    let (Source::File(vpath) | Source::Child(vpath, _)) = source;
    let mut drawables: Vec<(String, Drawable)> = crate::gta6_models::load(rpf, i)?;
    crate::gta6_textures::bind_far_terrain(game, &mut drawables);
    crate::gta6_textures::bind_letters(game, &mut drawables);
    if let Source::Child(_, k) = source {
        let k = usize::from(*k);
        anyhow::ensure!(k < drawables.len(), "no such model in the dictionary");
        drawables = vec![drawables.swap_remove(k)];
    }
    drawables.iter_mut().for_each(|(_, d)| tints::show(d, usize::from(tint)));
    super::glass::colour(game, &mut drawables);
    let name = match source {
        Source::File(_) => vpath.rsplit('/').next().unwrap_or(vpath).to_owned(),
        Source::Child(..) => drawables[0].0.clone(),
    };
    let textures = crate::gta6_textures::shared_for(game, &drawables, quality.side(), quality == Quality::Close);
    let mut model = LoadedModel::from_drawables(drawables);
    model.set_shared(textures);
    Ok((name.trim_end_matches(".#dr").trim_end_matches(".#ft").to_owned(), model))
}

/// The whole map, as it looks from afar.
pub fn overview(game: &Path, progress: &Progress) -> Result<MapScene> {
    let map = load(game, &|done, total| progress("Reading the game's map files", done, total))?;
    let far: Vec<Object> = map.nodes.iter().filter(|n| n.level == FAR).map(|n| n.object.clone()).collect();
    anyhow::ensure!(!far.is_empty(), "the map files of this game have no distant view");
    scene(game, &map, &far, Quality::Far, &|done, total| progress("Loading the map's models", done, total))
}

/// Gets what is being done, how much of it is done, and how much there is.
pub type Progress<'a> = dyn Fn(&str, usize, usize) + Sync + 'a;

/// How far around a map file's objects its surroundings are shown (metres).
pub const AROUND: f32 = 120.0;

/// A map file, with what the others place around it.
pub fn place(game: &Path, vpath: &str, around: f32, progress: &Progress) -> Result<MapScene> {
    let own = read_map(&crate::metadata::load(game, None, vpath)?.text);
    let map = load(game, &|done, total| progress("Reading the game's map files", done, total))?;
    let (extent, has_close) = (own.extent, own.has_close());
    let mut objects: Vec<Object> =
        if has_close { own.close().collect() } else { own.entries.into_iter().map(|e| e.object).collect() };
    objects = objects.into_iter().map(|o| map.settled(o)).collect();
    if let Some([lo, hi]) = extent.filter(|_| has_close) {
        let middle = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
        let near = |p: &[f32; 3]| (0..2).all(|k| (p[k] - middle[k]).abs() <= around);
        let others = map.files.iter().filter(|f| {
            f.path != vpath && (0..2).all(|k| f.lo[k] <= middle[k] + around && f.hi[k] >= middle[k] - around)
        });
        let others = by_archive(others.map(|f| (String::new(), f.path.clone())).collect(), |_| true);
        let found = Mutex::new(Vec::new());
        each_file(
            game,
            &others,
            |rpf, i, _| {
                let Some(placements) = map_of(rpf, i) else { return };
                let near = placements.close().filter(|o| near(&o.position)).map(|o| map.settled(o));
                found.lock().unwrap_or_else(|e| e.into_inner()).extend(near);
            },
            &|| {},
        );
        objects.extend(found.into_inner().unwrap_or_else(|e| e.into_inner()));
    }
    scene(game, &map, &objects, Quality::Near, &|done, total| progress("Loading the map's models", done, total))
}

/// How near the camera a close object has to be when nothing says from how
/// far it is seen (metres).
const NEAR: f32 = 200.0;
/// The farthest a map file is read from. A few objects are seen from
/// kilometres away; their files are not read for them alone.
const MARGIN_MOST: f32 = 600.0;
/// How near objects have to be that stand for others but have none above them. Those of the two
/// farthest levels are seen from everywhere: nothing else stands where they are.
const ALONE: [f32; 4] = [0.0, 800.0, f32::MAX, f32::MAX];
/// Models wanted from farther away than this are seen from afar only (metres).
const AFAR: f32 = 1500.0;

/// The whole map in the detail that fits where the camera is.
pub struct Lod {
    game: PathBuf,
    map: Arc<Map>,
    files: HashMap<u32, String>,
    /// The archives its models were read from so far.
    opened: Opened,
    /// Nodes by their key.
    by_key: HashMap<(u32, u32), u32>,
    /// What each node stands for, among the nodes.
    children: Vec<Vec<u32>>,
    roots: Vec<u32>,
}

/// What is read of a map file near the camera: its close objects with the
/// node they are part of, and the places of its lists of instances that are
/// nodes.
#[derive(Default)]
pub struct Close {
    objects: Vec<(Option<u32>, Object)>,
    lists: Vec<(u32, Vec<Rows>)>,
}

/// What to draw: models with their places, and what is missing for more
/// detail, the most wanted first.
#[derive(Default)]
pub struct Cut {
    pub draw: HashMap<u32, Vec<Mat4>>,
    pub wanted: Vec<u32>,
    /// How many of the wanted ones are near; the rest only shows from afar.
    pub near: usize,
    /// The level of detail each drawn model is placed as (0: a close object).
    pub levels: HashMap<u32, u8>,
}

/// From how far something is seen that nothing stands for: what it says, or
/// else `unsaid`.
fn alone(far: f32, unsaid: f32) -> f32 {
    if far > 0.0 { far } else { unsaid }
}

fn distance(a: &[f32; 3], b: &[f32; 3]) -> f32 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt()
}

/// How far a point is from a box.
fn distance_to_box(p: &[f32; 3], lo: &[f32; 3], hi: &[f32; 3]) -> f32 {
    distance(p, &std::array::from_fn(|k| p[k].clamp(lo[k], hi[k].max(lo[k]))))
}

impl Lod {
    pub fn open(game: &Path, progress: &Progress) -> Result<Self> {
        let map = load(game, &|done, total| progress("Reading the game's map files", done, total))?;
        Ok(Self::new(game, map, model_files(game)?))
    }

    fn new(game: &Path, map: Arc<Map>, files: HashMap<u32, String>) -> Self {
        let by_key: HashMap<(u32, u32), u32> = map.nodes.iter().enumerate().map(|(i, n)| (n.key, i as u32)).collect();
        let mut children = vec![Vec::new(); map.nodes.len()];
        let mut roots = Vec::new();
        for (i, node) in map.nodes.iter().enumerate() {
            // Only of a higher level, so there are no circles.
            let parent = node.parent.and_then(|key| by_key.get(&key).copied());
            match parent.filter(|p| map.nodes[*p as usize].level > node.level) {
                Some(p) => children[p as usize].push(i as u32),
                None => roots.push(i as u32),
            }
        }
        Self { game: game.to_owned(), map, files, opened: Opened::default(), by_key, children, roots }
    }

    /// From how far a node is seen that has none above it: as far as it
    /// says. The far levels are seen from everywhere: nothing else stands
    /// where they are.
    fn alone(&self, node: &Node) -> f32 {
        let unsaid = ALONE[usize::from(node.level.min(FAR))];
        if node.level < FAR { alone(node.object.far, unsaid) } else { unsaid }
    }

    /// The models of the levels seen from afar.
    pub fn far(&self) -> Vec<u32> {
        let far = self.map.nodes.iter().filter(|n| n.level >= FAR).map(|n| n.object.model);
        far.collect::<HashSet<u32>>().into_iter().collect()
    }

    /// Whether the game has this model.
    pub fn has_model(&self, model: u32) -> bool {
        let (model, _) = tints::of(model);
        self.files.contains_key(&model) || self.map.children.contains_key(&model)
    }

    /// Loads models.
    pub fn load(&self, models: &[u32], quality: Quality, progress: &(dyn Fn(usize, usize) + Sync)) -> Vec<Loaded> {
        let of = Models { game: &self.game, files: &self.files, map: &self.map, opened: Some(&self.opened) };
        of.load(models, quality, progress)
    }

    /// The map files to read near a place: as the game does, those whose box,
    /// made wider by how far their objects are seen, holds the place.
    pub fn near(&self, eye: &[f32; 3], range: f32) -> HashSet<u32> {
        let near = |f: &&MapFile| {
            let margin = if f.margin > 0.0 { f.margin.min(MARGIN_MOST) } else { NEAR };
            distance_to_box(eye, &f.lo, &f.hi) < margin * range
        };
        (0..).zip(&self.map.files).filter(|(_, f)| near(f)).map(|(i, _)| i).collect()
    }

    /// What is read of one map file.
    fn close_of(&self, placements: Placements) -> Close {
        let mut close = Close::default();
        let name = placements.name;
        for (k, e) in placements.entries.into_iter().enumerate() {
            if CLOSE.contains(&e.level) {
                let node = e.parent.and_then(|key| self.by_key.get(&key).copied());
                close.objects.push((node, self.map.settled(e.object)));
            } else if e.is_listed()
                && let Some(node) = self.by_key.get(&(name, k as u32))
            {
                close.lists.push((*node, e.object.instances));
            }
        }
        close
    }

    /// Reads the close objects of map files.
    pub fn read(&self, files: &[u32]) -> Vec<(u32, Close)> {
        let number: HashMap<&str, u32> =
            files.iter().map(|i| (self.map.files[*i as usize].path.as_str(), *i)).collect();
        let by_archive = by_archive(number.keys().map(|p| (String::new(), (*p).to_owned())).collect(), |_| true);
        let found = Mutex::new(Vec::new());
        each_file(
            &self.game,
            &by_archive,
            |rpf, i, vpath| {
                let Some(&number) = number.get(vpath.as_str()) else { return };
                let Some(placements) = map_of(rpf, i) else { return };
                let close = self.close_of(placements);
                found.lock().unwrap_or_else(|e| e.into_inner()).push((number, close));
            },
            &|| {},
        );
        found.into_inner().unwrap_or_else(|e| e.into_inner())
    }

    /// What to draw from a place, `range` times as far in detail as the game
    /// does, of the models there are, with the close
    /// objects read so far. An object gives way to those it stands for when
    /// all of them are there.
    pub fn cut<'a>(
        &self,
        eye: &[f32; 3],
        range: f32,
        loaded: &dyn Fn(u32) -> bool,
        unreadable: &dyn Fn(u32) -> bool,
        close: impl Iterator<Item = &'a Close>,
    ) -> Cut {
        self.cut_as(Levels::Auto, eye, range, (loaded, unreadable), close)
    }

    /// [`Lod::cut`] with only some of the levels: [`Levels::Detail`] draws
    /// the close objects there are without falling back to what stands in
    /// for them, [`Levels::StandIns`] never the close objects.
    pub fn cut_as<'a>(
        &self,
        levels: Levels,
        eye: &[f32; 3],
        range: f32,
        (loaded, unreadable): (&dyn Fn(u32) -> bool, &dyn Fn(u32) -> bool),
        close: impl Iterator<Item = &'a Close>,
    ) -> Cut {
        let mut of_node: HashMap<u32, Vec<&Object>> = HashMap::new();
        let mut cut = Choice {
            lod: self,
            eye,
            range,
            loaded,
            unreadable,
            levels,
            close: HashMap::new(),
            lists: HashMap::new(),
            draw: Vec::new(),
            wanted: HashMap::new(),
        };
        for close in close {
            cut.lists.extend(close.lists.iter().map(|(node, rows)| (*node, rows.as_slice())));
            for (node, object) in &close.objects {
                match node {
                    Some(node) => of_node.entry(*node).or_default().push(object),
                    None if levels != Levels::StandIns
                        && distance(eye, &object.position) < alone(object.far, NEAR) * range
                        && cut.take(object) =>
                    {
                        cut.draw.push((object, None, 0))
                    }
                    None => {}
                }
            }
        }
        cut.close = of_node;
        for &root in &self.roots {
            let node = &self.map.nodes[root as usize];
            if distance(eye, &node.object.position) < self.alone(node) * range {
                cut.visit(root);
            }
        }
        let mut wanted: Vec<(u32, f32)> = cut.wanted.into_iter().collect();
        wanted.sort_by(|a, b| a.1.total_cmp(&b.1));
        let mut draw: HashMap<u32, Vec<Mat4>> = HashMap::new();
        let mut levels = HashMap::new();
        for (object, rows, level) in cut.draw {
            levels.insert(object.model, level);
            let places = draw.entry(object.model).or_default();
            match rows {
                Some(rows) => places.extend(rows.iter().map(rows_matrix)),
                None => object.places(places),
            }
        }
        let near = wanted.partition_point(|(_, far)| *far < AFAR * range);
        Cut { draw, wanted: wanted.into_iter().map(|(m, _)| m).collect(), near, levels }
    }
}

/// A cut in the making.
struct Choice<'a> {
    lod: &'a Lod,
    eye: &'a [f32; 3],
    range: f32,
    loaded: &'a dyn Fn(u32) -> bool,
    unreadable: &'a dyn Fn(u32) -> bool,
    levels: Levels,
    close: HashMap<u32, Vec<&'a Object>>,
    /// The places of the lists of instances read so far, by their node.
    lists: HashMap<u32, &'a [Rows]>,
    /// What is drawn: an object, the places of a list read for it, and its level.
    draw: Vec<(&'a Object, Option<&'a [Rows]>, u8)>,
    /// Models to load, with how near they are.
    wanted: HashMap<u32, f32>,
}

impl<'a> Choice<'a> {
    fn expects(&self, model: u32) -> bool {
        self.lod.has_model(model) && !(self.unreadable)(model)
    }

    /// Whether an object's model is loaded; otherwise it is wanted. One the
    /// game does not have does not count.
    fn take(&mut self, object: &Object) -> bool {
        if (self.loaded)(object.model) {
            return true;
        }
        if self.expects(object.model) {
            let far = distance(self.eye, &object.position);
            let known = self.wanted.entry(object.model).or_insert(far);
            *known = known.min(far);
        }
        false
    }

    /// Draws a node or what it stands for; gives whether something stands
    /// where it is.
    fn visit(&mut self, node: u32) -> bool {
        let lod = self.lod;
        let (n, children) = (&lod.map.nodes[node as usize], &lod.children[node as usize]);
        if distance(self.eye, &n.object.position) < n.reach * self.range {
            let before = self.draw.len();
            let mut all = true;
            let mut any = false;
            for child in children {
                any = true;
                all &= self.visit(*child);
            }
            let objects = self.close.remove(&node).unwrap_or_default();
            let with_close = self.levels != Levels::StandIns;
            for object in objects.into_iter().filter(|_| with_close) {
                any = true;
                if self.take(object) {
                    self.draw.push((object, None, 0));
                } else {
                    all &= !self.expects(object.model);
                }
            }
            if any && (all || self.levels == Levels::Detail) {
                return true;
            }
            self.draw.truncate(before);
        }
        // A list whose places are not read shows nothing. Farther away than
        // it is seen (or than files are read from), nothing is missing: its
        // file is not read from there, and what it is part of is not held back.
        let rows = if n.listed { self.lists.get(&node).copied() } else { None };
        if n.listed && rows.is_none() {
            let read_from = n.object.far.min(MARGIN_MOST) * self.range;
            return n.object.far > 0.0 && distance(self.eye, &n.object.position) >= read_from;
        }
        if self.take(&n.object) {
            self.draw.push((&n.object, rows, n.level));
            return true;
        }
        !self.expects(n.object.model)
    }
}

mod types;

#[cfg(test)]
mod list_tests;
#[cfg(test)]
mod more_tests;

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<CMapData>
 <name>hash_00000077</name>
 <hash_75D16ADF>
  <Item>hash_00000099</Item>
 </hash_75D16ADF>
 <entitiesExtentsMin x="1" y="2" z="3" />
 <entitiesExtentsMax x="4" y="5" z="6" />
 <entities>
  <Item type="CEntityDef">
   <rotation x="0" y="0" z="0" w="1" />
   <position x="10" y="20" z="30" />
   <archetypeName>Prop_A</archetypeName>
   <scaleXY value="2" />
   <scaleZ value="3" />
   <parentIndex value="-1" />
   <childLodDist value="0" />
   <tintValue value="6" />
   <lodLevel value="5" />
   <hash_84799847 value="-1" />
  </Item>
  <Item type="CEntityDef">
   <extensions>
    <position x="9" y="9" z="9" />
   </extensions>
   <position x="0" y="0" z="0" />
   <archetypeName>hash_0000ABCD</archetypeName>
   <scaleXY value="1" />
   <scaleZ value="1" />
   <parentIndex value="4" />
   <childLodDist value="60" />
   <lodLevel value="2" />
   <hash_84799847 value="0" />
  </Item>
 </entities>
</CMapData>"#;

    #[test]
    fn map_files_are_read() {
        let map = read_map(XML);
        assert_eq!((map.name, map.extent), (0x77, Some([[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]])));
        let [a, b] = &map.entries[..] else { panic!("two entries") };
        assert_eq!((a.level, a.object.model, a.parent), (5, joaat("prop_a"), None));
        assert_eq!(a.object.scale, [2.0, 3.0]);
        assert_eq!((a.object.tint, b.object.tint), (6, 0));
        assert_eq!(a.object.transform()[12..15], [10.0, 20.0, 30.0]);
        assert_eq!((b.level, b.object.model, b.parent, b.reach), (2, 0xABCD, Some((0x99, 4)), 60.0));
    }

    fn node(key: (u32, u32), parent: Option<(u32, u32)>, level: u8, model: u32) -> Node {
        let object = Object { model, rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 2], ..Object::default() };
        Node { key, parent, level, reach: 100.0, listed: false, object }
    }

    #[test]
    fn the_cache_reads_back() {
        let mut list = node((3, 1), None, 2, 9);
        list.object.far = 250.0;
        list.object.instances = vec![[1.5; 12], [2.5; 12]];
        let mut listed = node((3, 2), None, 1, 9);
        listed.listed = true;
        let map = Map {
            files: vec![MapFile { path: "a.rpf/b.#map".into(), lo: [1.0; 3], hi: [2.0; 3], margin: 9.0 }],
            nodes: vec![node((1, 0), None, 3, 7), node((2, 0), Some((1, 0)), 2, 8), list, listed],
            children: HashMap::from([(7, ("c.rpf/d.#dd".to_owned(), 3))]),
            far: HashMap::from([(7, 60.0)]),
            assets: HashMap::from([(8, 9)]),
        };
        let data = encode(&map, 5);
        assert_eq!(decode(&data, 5).unwrap(), map);
        assert!(decode(&data, 6).is_none());
        for n in 0..data.len() {
            assert!(decode(&data[..n], 5).is_none());
        }
    }

    #[test]
    fn detail_follows_the_camera() {
        let map = Map {
            nodes: vec![
                node((1, 0), None, 3, 10),
                node((2, 0), Some((1, 0)), 2, 20),
                node((2, 1), Some((1, 0)), 2, 21),
            ],
            children: HashMap::from([10, 20, 21, 30].map(|m| (m, (String::new(), 0)))),
            ..Map::default()
        };
        let lod = Lod::new(Path::new(""), Arc::new(map), HashMap::new());
        let object = Object { model: 30, rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 2], ..Object::default() };
        let close = Close { objects: vec![(Some(1), object)], ..Close::default() };
        let cut = |at: f32, loaded: &[u32]| {
            let cut = lod.cut(&[at, 0.0, 0.0], 1.0, &|m| loaded.contains(&m), &|_| false, std::iter::once(&close));
            let mut draw: Vec<u32> = cut.draw.into_keys().collect();
            draw.sort_unstable();
            (draw, cut.wanted.len())
        };
        // Afar, the far one; close, what it stands for once all of it is there.
        assert_eq!(cut(500.0, &[10, 20, 21, 30]), (vec![10], 0));
        assert_eq!(cut(50.0, &[10, 20]), (vec![10], 2));
        assert_eq!(cut(50.0, &[10, 20, 21]), (vec![20, 21], 1));
        assert_eq!(cut(50.0, &[10, 20, 21, 30]), (vec![21, 30], 0));
    }
}
