//! GTA VI: the textures of models, which are in the texture pools.
//!
//! A model's shader names a texture by a 64-bit key; each texture pool
//! (`.ttpf`, see [`rage_formats::ttpf`]) lists the keys of its textures. So
//! the pools of a game are read once into a catalog of key → pool and number.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use rage_formats::drawable::Drawable;
use rage_formats::drawable::param::{
    BUMP_TEX, DIFFUSE_TEX, DIFFUSE_TEX2, LAYER_1_TEX, LOOKUP_TEX, SPECULAR_TEX, TERRAIN_ATLAS,
};
use rage_formats::drawable6::texture_name;
use rage_formats::texture::Texture;
use rage_formats::texture::alias::{self, AliasTable, AliasTables};
use rage_rpf::Rpf9;
use rage_formats::ttpf::Pool;
use rage_formats::ytd::{Layout, TextureDictionary};

/// Textures on a model are read at most this many pixels wide and high.
const MAX_SIDE: u32 = 1024;
/// A model gets at most this many textures.
const MAX_TEXTURES: usize = 64;

/// Where the textures of a game are: per key, the pool and the number in it.
#[derive(Default)]
pub struct Catalog {
    pools: Vec<(PathBuf, Pool)>,
    by_key: HashMap<u64, (usize, usize)>,
    /// Keys that stand for others; looked up before the pools.
    aliases: AliasTables,
}

impl Catalog {
    /// Reads the tables of all texture pools below `game_dir`.
    fn build(game_dir: &Path) -> Catalog {
        let mut files = Vec::new();
        crate::detect::collect_archives(game_dir, &["ttpf"], &mut files);
        let mut catalog = Catalog { aliases: read_aliases(game_dir), ..Catalog::default() };
        for file in files {
            let Ok(pool) = Pool::open(&file) else { continue };
            for (number, key) in pool.keys().iter().enumerate().filter(|(_, key)| **key != 0) {
                // The same texture can be in several pools: the first one that has data wins.
                let has_data = pool.descriptor(number).is_some_and(|d| d.base.is_some());
                let known = catalog
                    .by_key
                    .get(key)
                    .is_some_and(|(p, n)| catalog.pools[*p].1.descriptor(*n).is_some_and(|d| d.base.is_some()));
                if !known && (has_data || !catalog.by_key.contains_key(key)) {
                    catalog.by_key.insert(*key, (catalog.pools.len(), number));
                }
            }
            catalog.pools.push((file, pool));
        }
        catalog
    }

    pub fn len(&self) -> usize {
        self.by_key.len()
    }

    /// Whether the texture a shader naming this key gets is in a pool.
    pub fn contains(&self, key: u64) -> bool {
        self.locate(key).is_some()
    }

    /// The alias tables loaded with the catalog.
    pub fn aliases(&self) -> &AliasTables {
        &self.aliases
    }

    /// Adds an alias table (the engine's tables are in archives, see [`read_aliases`]).
    pub fn add_alias_table(&mut self, table: AliasTable) {
        self.aliases.push(table);
    }

    /// Where the texture a shader names is: alias tables first, then the pools.
    fn locate(&self, key: u64) -> Option<(u64, (usize, usize))> {
        let key = self.aliases.resolve(key);
        Some((key, *self.by_key.get(&key)?))
    }

    pub fn is_empty(&self) -> bool {
        self.by_key.is_empty()
    }

    /// The texture with this key, with mip levels, the same for all that use
    /// it at the time.
    pub fn shared(&self, key: u64, side: u32) -> Option<Arc<Texture>> {
        type Known = HashMap<(u64, u32), Weak<Texture>>;
        static KNOWN: OnceLock<Mutex<Known>> = OnceLock::new();
        let lock = || KNOWN.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
        if let Some(known) = lock().get(&(key, side)).and_then(Weak::upgrade) {
            return Some(known);
        }
        let (_, (pool, number)) = self.locate(key)?;
        let mut texture = self.pools[pool].1.texture_with_mips(number, Some(side)).ok()?;
        texture.name = texture_name(key);
        let mut known = lock();
        // Another thread may have been quicker.
        if let Some(theirs) = known.get(&(key, side)).and_then(Weak::upgrade) {
            return Some(theirs);
        }
        let texture = Arc::new(texture);
        if known.len().is_power_of_two() {
            known.retain(|_, t| t.strong_count() > 0);
        }
        known.insert((key, side), Arc::downgrade(&texture));
        Some(texture)
    }

    /// The picture of four terrain layers side by side (see
    /// [`rage_formats::drawable::terrain_atlas_name`]), each `side / 2` wide
    /// and high, the same for all that use it at the time.
    pub fn atlas(&self, name: &str, side: u32) -> Option<Arc<Texture>> {
        type Known = HashMap<(String, u32), Weak<Texture>>;
        static KNOWN: OnceLock<Mutex<Known>> = OnceLock::new();
        let lock = || KNOWN.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
        let key = (name.to_owned(), side);
        if let Some(known) = lock().get(&key).and_then(Weak::upgrade) {
            return Some(known);
        }
        let layers = rage_formats::drawable::terrain_atlas_layers(name)?;
        let half = (side / 2).max(4);
        let mut textures = Vec::with_capacity(4);
        for layer in layers {
            textures.push(self.shared(u64::from_str_radix(layer, 16).ok()?, half)?);
        }
        let [a, b, c, d] = [0, 1, 2, 3].map(|k| &*textures[k]);
        let atlas = Arc::new(crate::render::terrain_atlas(name, [a, b, c, d], side)?);
        let mut known = lock();
        if known.len().is_power_of_two() {
            known.retain(|_, t| t.strong_count() > 0);
        }
        known.insert(key, Arc::downgrade(&atlas));
        Some(atlas)
    }

    /// The texture with this key, named by the key.
    pub fn texture(&self, key: u64) -> Option<rage_formats::texture::Texture> {
        let (_, (pool, number)) = self.locate(key)?;
        let mut texture = self.pools[pool].1.texture(number, Some(MAX_SIDE)).ok()?;
        texture.name = texture_name(key);
        Some(texture)
    }
}

/// The textures of a terrain model, by name. The engine does not read them
/// from the model: they are the textures of the model's cell, by their names
/// (`docs/scarlett-engine-notes.md`, "Map tiles"). `file` is the model's name,
/// `<cell>_<part>_hd`, `_lod` or `_slod_children`; the colour is the part's
/// (`<cell>_lod_<part>_ab`) else the cell's far one, the normal map the part's
/// else the cell's (`<cell>_nm`). `None` if it is not a terrain model.
pub fn terrain_textures(catalog: &Catalog, file: &str) -> Option<(u64, Option<u64>)> {
    use rage_rpf::rpf9::names::{hash64, terrain::model_cell};
    let (cell, part) = model_cell(file)?;
    let first = |names: &[String]| names.iter().map(|n| hash64(n.as_bytes())).find(|k| catalog.contains(*k));
    let colour = first(&[format!("{cell}_lod_{part:03}_ab"), format!("{cell}_slod_ab")])?;
    let normal = first(&[format!("{cell}_lod_{part:03}_nm"), format!("{cell}_nm"), format!("{cell}_slod_nm")]);
    Some((colour, normal))
}

/// Gives the shaders of a terrain model that bind no colour the colour and
/// normal map of their cell; see [`terrain_textures`]. Returns whether it did.
pub fn bind_terrain(game_dir: &Path, file: &str, drawables: &mut [(String, Drawable)]) -> bool {
    if rage_rpf::rpf9::names::terrain::model_cell(file).is_none() {
        return false;
    }
    let Some((colour, normal)) = terrain_textures(&catalog(game_dir), file) else { return false };
    let mut bound = false;
    for shader in drawables.iter_mut().flat_map(|(_, d)| &mut d.shaders).filter(|s| s.sampler(DIFFUSE_TEX).is_none()) {
        for (parameter, key) in [(DIFFUSE_TEX, Some(colour)), (BUMP_TEX, normal)] {
            if let Some(key) = key.filter(|_| shader.sampler(parameter).is_none()) {
                let name = texture_name(key);
                shader.samplers.push((parameter, name.clone()));
                if !shader.textures.contains(&name) {
                    shader.textures.push(name);
                }
            }
        }
        bound = true;
    }
    bound
}

/// Archives nest at most this deep.
const MAX_DEPTH: usize = 5;

/// Every alias table of the game: the entries with the tables' name hash, in
/// all archives, in the order of the files.
pub fn read_aliases(game_dir: &Path) -> AliasTables {
    let mut files = Vec::new();
    crate::detect::collect_archives(game_dir, &["rpf"], &mut files);
    let mut tables = AliasTables::default();
    // The tables are in the texture archive and in the packs; reading every nested archive takes minutes.
    let holds_tables = |f: &&PathBuf| {
        let name = f.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_ascii_lowercase();
        let in_pack = f.parent().and_then(Path::file_name).is_some_and(|d| d.eq_ignore_ascii_case("pack"));
        in_pack || name == "textures.rpf" || name == "packs.rpf"
    };
    for file in files.iter().filter(holds_tables).filter(|f| Rpf9::file_is_rpf9(f)) {
        if let Ok(rpf) = Rpf9::open(file) {
            tables_in(&rpf, &mut tables, 0);
        }
    }
    tables
}

fn tables_in(rpf: &Rpf9, tables: &mut AliasTables, depth: usize) {
    let Ok(entries) = rpf.entries() else { return };
    let hash = format!("{:016x}", alias::NAME_HASH);
    for entry in entries.iter() {
        if rpf.is_archive(entry) {
            if depth < MAX_DEPTH
                && let Ok(child) = rpf.open_child(entry)
            {
                tables_in(&child, tables, depth + 1);
            }
        } else if rpf.entry_name(entry).to_ascii_lowercase().contains(&hash)
            && let Ok(data) = rpf.read(entry)
            && let Some(table) = AliasTable::parse(&data)
        {
            tables.push(table);
        }
    }
}

/// The catalog of a game's texture pools; read on first use and kept.
pub fn catalog(game_dir: &Path) -> Arc<Catalog> {
    static CATALOGS: OnceLock<Mutex<HashMap<PathBuf, Arc<Catalog>>>> = OnceLock::new();
    let mut catalogs = CATALOGS.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    Arc::clone(
        catalogs
            .entry(game_dir.to_path_buf())
            .or_insert_with(|| Arc::new(rage_rpf::in_own_threads(|| Catalog::build(game_dir)))),
    )
}

/// The names of the textures of shaders, of these kinds.
fn names<'a>(drawables: &'a [(String, Drawable)], wanted: &[u32]) -> Vec<&'a str> {
    let mut names: Vec<&str> = drawables
        .iter()
        .flat_map(|(_, d)| &d.shaders)
        .flat_map(|s| &s.samplers)
        .filter(|(parameter, _)| wanted.contains(parameter))
        .map(|(_, name)| name.as_str())
        .collect();
    names.sort_unstable();
    names.dedup();
    names.truncate(MAX_TEXTURES);
    names
}

/// The names bound to one parameter of the shaders of drawables.
fn names_of(drawables: &[(String, Drawable)], wanted: u32) -> Vec<&str> {
    let mut names: Vec<&str> =
        drawables.iter().flat_map(|(_, d)| &d.shaders).filter_map(|s| s.sampler(wanted)).collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// The textures of drawables, shared with other models: their colours, with
/// `all` normal and specular maps too.
pub fn shared_for(game_dir: &Path, drawables: &[(String, Drawable)], side: u32, all: bool) -> Vec<Arc<Texture>> {
    let wanted: &[u32] = if all {
        &[DIFFUSE_TEX, DIFFUSE_TEX2, LAYER_1_TEX, BUMP_TEX, SPECULAR_TEX]
    } else if side > 256 {
        &[DIFFUSE_TEX, DIFFUSE_TEX2, LAYER_1_TEX]
    } else {
        &[DIFFUSE_TEX]
    };
    let atlases = names_of(drawables, TERRAIN_ATLAS);
    let mut names = names(drawables, wanted);
    // Terrain: the picture of how its layers mix, repeated like them.
    let lookups = if atlases.is_empty() { Vec::new() } else { names_of(drawables, LOOKUP_TEX) };
    names.extend(lookups.iter().copied());
    if names.is_empty() && atlases.is_empty() {
        return Vec::new();
    }
    let catalog = catalog(game_dir);
    let found = names.iter().filter_map(|n| catalog.shared(u64::from_str_radix(n, 16).ok()?, side));
    // Not the white stand-ins for a colour the game computes.
    let stands_in = |t: &Texture| {
        t.width <= 8
            && t.to_rgba().is_some_and(|rgba| rgba.as_chunks::<4>().0.iter().all(|p| p[..3].iter().all(|c| *c > 225)))
    };
    let mut textures: Vec<Arc<Texture>> = found.filter(|t| !stands_in(t)).collect();
    // The layers of terrain side by side: half as large as other textures, each layer a quarter of that.
    textures.extend(atlases.iter().filter_map(|a| catalog.atlas(a, side / 2)));
    textures
}

/// The textures the shaders of these drawables name, from the pools of the
/// game: a dictionary of them, `None` if none was found.
pub fn for_drawables(game_dir: &Path, drawables: &[(String, Drawable)]) -> Option<TextureDictionary> {
    let names = names(drawables, &[DIFFUSE_TEX, DIFFUSE_TEX2, LAYER_1_TEX, BUMP_TEX, SPECULAR_TEX]);
    if names.is_empty() {
        return None;
    }
    let catalog = catalog(game_dir);
    let total = names.len();
    let mut textures = Vec::new();
    for (i, name) in names.into_iter().enumerate() {
        crate::progress::set("Loading textures", i as u64, total as u64);
        if let Some(texture) = u64::from_str_radix(name, 16).ok().and_then(|key| catalog.texture(key)) {
            textures.push(texture);
        }
    }
    (!textures.is_empty()).then(|| dictionary(textures))
}

/// A dictionary of these textures.
pub(crate) fn dictionary(textures: Vec<Texture>) -> TextureDictionary {
    TextureDictionary {
        textures,
        errors: Vec::new(),
        layout: Layout::Enhanced,
        version: 0,
        root: Vec::new(),
        stored: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(pairs: &[(u64, u64)]) -> AliasTable {
        let mut data = b"EDUP".to_vec();
        data.extend((pairs.len() as u32).to_le_bytes());
        for (k, t) in pairs {
            data.extend(k.to_le_bytes());
            data.extend(t.to_le_bytes());
        }
        AliasTable::parse(&data).unwrap()
    }

    #[test]
    fn an_alias_is_looked_up_before_the_pools() {
        let mut catalog = Catalog::default();
        catalog.by_key.insert(20, (0, 3));
        catalog.by_key.insert(10, (1, 4));
        catalog.add_alias_table(table(&[(10, 20), (30, 40)]));
        // 10 is also a pool key, but the alias wins.
        assert_eq!(catalog.locate(10), Some((20, (0, 3))));
        assert_eq!(catalog.locate(20), Some((20, (0, 3))));
        // An alias whose target is in no pool gives nothing.
        assert_eq!(catalog.locate(30), None);
        assert_eq!(catalog.locate(99), None);
    }

    #[test]
    fn a_terrain_model_gets_the_colour_and_normal_map_of_its_cell() {
        use rage_rpf::rpf9::names::hash64;
        let mut catalog = Catalog::default();
        for (i, name) in ["n01_e01_nm", "n01_e01_slod_ab", "n01_e01_lod_003_ab"].iter().enumerate() {
            catalog.by_key.insert(hash64(name.as_bytes()), (0, i));
        }
        let (colour, normal) = terrain_textures(&catalog, "n01_e01_003_hd.#dr").unwrap();
        assert_eq!(colour, hash64(b"n01_e01_lod_003_ab"));
        assert_eq!(normal, Some(hash64(b"n01_e01_nm")));
        // A part without a colour of its own gets the cell's far one.
        assert_eq!(terrain_textures(&catalog, "n01_e01_004_lod").unwrap().0, hash64(b"n01_e01_slod_ab"));
        // Not a terrain model, or a cell without textures.
        assert!(terrain_textures(&catalog, "prop_barrel").is_none());
        assert!(terrain_textures(&catalog, "s05_w05_001_hd").is_none());
    }

    #[test]
    fn layers_named_by_keys_that_are_not_known_give_no_picture() {
        let catalog = Catalog::default();
        let name = rage_formats::drawable::terrain_atlas_name(["01", "02", "03", "04"]);
        assert!(catalog.atlas(&name, 16).is_none());
        assert!(catalog.atlas("no atlas", 16).is_none());
    }
}

