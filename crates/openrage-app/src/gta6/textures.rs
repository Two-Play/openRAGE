//! GTA VI: the textures of models, which are in the texture pools.
//!
//! A model's shader names a texture by a 64-bit key; each texture pool
//! (`.ttpf`, see [`rage_formats::ttpf`]) lists the keys of its textures. So
//! the pools of a game are read once into a catalog of key → pool and number.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::SystemTime;

use rage_formats::drawable::Drawable;
use rage_formats::drawable::param::{
    BUMP_TEX, DIFFUSE_TEX, DIFFUSE_TEX2, FAR_TERRAIN_NORMAL, LAYER_1_TEX, LOOKUP_TEX, SPECULAR_TEX, TERRAIN_ATLAS,
    TERRAIN_FAR,
};
use rage_formats::drawable6::texture_name;
use rage_formats::texture::alias::{self, AliasTable, AliasTables};
use rage_formats::texture::{Format, Texture};
use rage_formats::ttpf::Pool;
use rage_formats::ytd::{Layout, TextureDictionary};
use rage_rpf::Rpf9;

use super::{pool, signs};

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
    game_dir: PathBuf,
    /// Textures of the mods folder that take the place of the pools'.
    changed: pool::Watched,
}

impl Catalog {
    /// Reads the tables of all texture pools below `game_dir`.
    fn build(game_dir: &Path) -> Catalog {
        let mut files = Vec::new();
        crate::detect::collect_archives(game_dir, &["ttpf"], &mut files);
        let mut catalog =
            Catalog { aliases: read_aliases(game_dir), game_dir: game_dir.to_path_buf(), ..Catalog::default() };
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

    /// The changed texture in the place of a pool's, and when it was written.
    fn changed(&self, key: u64) -> Option<(PathBuf, SystemTime)> {
        self.changed.get(&self.game_dir).get(&key).cloned()
    }

    pub fn is_empty(&self) -> bool {
        self.by_key.is_empty()
    }

    /// The texture with this key, with mip levels, the same for all that use
    /// it at the time.
    pub fn shared(&self, key: u64, side: u32) -> Option<Arc<Texture>> {
        type Known = HashMap<(u64, u32, Option<SystemTime>), Weak<Texture>>;
        static KNOWN: OnceLock<Mutex<Known>> = OnceLock::new();
        let lock = || KNOWN.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
        let (own, (pool, number)) = self.locate(key)?;
        let changed = self.changed(own);
        let known_as = (key, side, changed.as_ref().map(|(_, when)| *when));
        if let Some(known) = lock().get(&known_as).and_then(Weak::upgrade) {
            return Some(known);
        }
        let replaced = changed.and_then(|(file, _)| pool::read(&file, texture_name(key), Some(side)).ok());
        let mut texture = match replaced {
            Some(texture) => texture,
            None => self.pools[pool].1.texture_with_mips(number, Some(side)).ok()?,
        };
        texture.name = texture_name(key);
        let mut known = lock();
        // Another thread may have been quicker.
        if let Some(theirs) = known.get(&known_as).and_then(Weak::upgrade) {
            return Some(theirs);
        }
        let texture = Arc::new(texture);
        if known.len().is_power_of_two() {
            known.retain(|_, t| t.strong_count() > 0);
        }
        known.insert(known_as, Arc::downgrade(&texture));
        Some(texture)
    }

    /// The picture of four terrain layers side by side (see
    /// [`rage_formats::drawable::terrain_atlas_name`]), each `side / 2` wide
    /// and high, the same for all that use it at the time.
    pub fn atlas(&self, name: &str, side: u32) -> Option<Arc<Texture>> {
        let layers = rage_formats::drawable::terrain_atlas_layers(name)?;
        let written = layers.iter().map(|layer| self.written(layer)).collect();
        kept(name, side, written, || {
            let half = (side / 2).max(4);
            let mut textures = Vec::with_capacity(4);
            for layer in layers {
                textures.push(self.shared(u64::from_str_radix(layer, 16).ok()?, half)?);
            }
            let [a, b, c, d] = [0, 1, 2, 3].map(|k| &*textures[k]);
            crate::render::terrain_atlas(name, [a, b, c, d], side)
        })
    }

    /// When the changed texture in the place of the one a shader names was written.
    fn written(&self, name: &str) -> Option<SystemTime> {
        let (own, _) = self.locate(u64::from_str_radix(name, 16).ok()?)?;
        self.changed(own).map(|(_, when)| when)
    }

    /// The texture a shader names: one of the pools, or the letters of a sign.
    fn named(&self, name: &str, side: u32) -> Option<Arc<Texture>> {
        match name.strip_prefix(signs::PREFIX) {
            Some(key) => kept(name, side, vec![self.written(key)], || self.letters(key)),
            None => self.shared(u64::from_str_radix(name, 16).ok()?, side),
        }
    }

    fn letters(&self, key: &str) -> Option<Texture> {
        signs::letters(&self.texture(u64::from_str_radix(key, 16).ok()?)?)
    }

    /// Whether the texture with this key is large enough to hold letters.
    fn holds_letters(&self, key: u64) -> bool {
        let descriptor = self.locate(key).and_then(|(_, (pool, number))| self.pools[pool].1.descriptor(number));
        descriptor.is_some_and(|d| d.width >= signs::LEAST && d.height >= signs::LEAST)
    }

    /// How the texture with this key is stored.
    pub(crate) fn format(&self, key: u64) -> Option<Format> {
        let (_, (pool, number)) = self.locate(key)?;
        self.pools[pool].1.descriptor(number).map(|d| Format(d.format))
    }

    /// The texture with this key, named by the key.
    pub fn texture(&self, key: u64) -> Option<rage_formats::texture::Texture> {
        let (own, (pool, number)) = self.locate(key)?;
        let replaced =
            self.changed(own).and_then(|(file, _)| pool::read(&file, texture_name(key), Some(MAX_SIDE)).ok());
        let mut texture = match replaced {
            Some(texture) => texture,
            None => self.pools[pool].1.texture(number, Some(MAX_SIDE)).ok()?,
        };
        texture.name = texture_name(key);
        Some(texture)
    }
}

/// A made picture, the same for all that use it at the time. `written`: when the changed textures it
/// is made of were written; it is made again after a change.
fn kept(
    name: &str,
    side: u32,
    written: Vec<Option<SystemTime>>,
    make: impl FnOnce() -> Option<Texture>,
) -> Option<Arc<Texture>> {
    type Known = HashMap<(String, u32, Vec<Option<SystemTime>>), Weak<Texture>>;
    static KNOWN: OnceLock<Mutex<Known>> = OnceLock::new();
    let lock = || KNOWN.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    let key = (name.to_owned(), side, written);
    if let Some(known) = lock().get(&key).and_then(Weak::upgrade) {
        return Some(known);
    }
    let made = Arc::new(make()?);
    let mut known = lock();
    if known.len().is_power_of_two() {
        known.retain(|_, t| t.strong_count() > 0);
    }
    known.insert(key, Arc::downgrade(&made));
    Some(made)
}

/// Every alias table of the game: the entries with the tables' name hash in
/// `textures.rpf` and in the archive of each pack (`pack/<name>/<name>.rpf`),
/// in the order of the files. They are entries of those archives themselves.
pub fn read_aliases(game_dir: &Path) -> AliasTables {
    let mut files = Vec::new();
    crate::detect::collect_archives(game_dir, &["rpf"], &mut files);
    let holds_tables = |f: &&PathBuf| {
        let relative = f.strip_prefix(game_dir).unwrap_or(f);
        let name = relative.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let in_pack =
            relative.parent().is_some_and(|d| d.components().any(|c| c.as_os_str().eq_ignore_ascii_case("pack")));
        in_pack || name.eq_ignore_ascii_case("textures.rpf")
    };
    let mut tables = AliasTables::default();
    for file in files.iter().filter(holds_tables).filter(|f| Rpf9::file_is_rpf9(f)) {
        if let Ok(rpf) = Rpf9::open(file) {
            tables_in(&rpf, &mut tables);
        }
    }
    tables
}

fn tables_in(rpf: &Rpf9, tables: &mut AliasTables) {
    let Ok(entries) = rpf.entries() else { return };
    let hash = format!("{:016x}", alias::NAME_HASH);
    for entry in entries.iter().filter(|e| !rpf.is_archive(e)) {
        if rpf.entry_name(entry).to_ascii_lowercase().contains(&hash)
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
    // And its cell from afar.
    names.extend(names_of(drawables, TERRAIN_FAR));
    if names.is_empty() && atlases.is_empty() {
        return Vec::new();
    }
    let catalog = catalog(game_dir);
    let found = names.iter().filter_map(|n| catalog.named(n, side));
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
        let texture = match name.strip_prefix(signs::PREFIX) {
            Some(key) => catalog.letters(key),
            None => u64::from_str_radix(name, 16).ok().and_then(|key| catalog.texture(key)),
        };
        textures.extend(texture);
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

/// The colour of far terrain whose normal map has the key `normal`: the
/// texture named like it, `_ab` for `_nm`. The engine binds it by that name;
/// a shader does not always name it (`docs/scarlett-engine-notes.md`, "How
/// a terrain model gets its cell's textures"). `model` is the model's name.
fn far_terrain_colour(model: &str, normal: u64) -> Option<u64> {
    use rage_rpf::rpf9::names::{hash64, terrain::far_texture_stems};
    let stems = far_texture_stems(model);
    let stem = stems.iter().find(|stem| hash64(format!("{stem}_nm").as_bytes()) == normal)?;
    Some(hash64(format!("{stem}_ab").as_bytes()))
}

/// Lets the shaders of road signs show their letters.
pub(crate) fn bind_letters(game_dir: &Path, drawables: &mut [(String, Drawable)]) {
    if drawables.iter().any(|(_, d)| signs::has_map(d)) {
        let catalog = catalog(game_dir);
        drawables.iter_mut().for_each(|(_, d)| signs::bind(d, &|key| catalog.holds_letters(key)));
    }
}

/// Gives the shaders of far terrain the colour of their ground. Some name
/// another picture as their colour (what stands on the ground, seen from
/// above) and leave the ground's to the engine; see [`far_terrain_colour`].
/// Returns how many shaders were changed.
pub fn bind_far_terrain(game_dir: &Path, drawables: &mut [(String, Drawable)]) -> usize {
    let far = |d: &Drawable| d.shaders.iter().any(|s| s.sampler(FAR_TERRAIN_NORMAL).is_some() || s.terrain().is_some());
    if !drawables.iter().any(|(_, d)| far(d)) {
        return 0;
    }
    let catalog = catalog(game_dir);
    let known = |key: u64| catalog.locate(key).is_some();
    drawables.iter_mut().map(|(name, d)| bind_far_colours(name, d, &known) + bind_cell_colours(name, d, &known)).sum()
}

/// Gives the shaders of near terrain (`<cell>_<part>_hd`, in four layers) the
/// picture of their cell from afar ([`rage_formats::drawable::Shader::terrain_far`]).
/// Returns how many shaders were changed.
fn bind_cell_colours(model: &str, drawable: &mut Drawable, known: &dyn Fn(u64) -> bool) -> usize {
    let stem = model.rsplit('/').next().unwrap_or(model);
    let stem = stem.split_once('.').map_or(stem, |(stem, _)| stem);
    let Some(cell) = stem.strip_suffix("_hd").and_then(|s| s.rsplit_once('_')).map(|(cell, _)| cell) else { return 0 };
    let key = rage_rpf::rpf9::names::hash64(format!("{cell}_slod_ab").as_bytes());
    if !rage_rpf::rpf9::names::terrain::is_cell(cell) || !known(key) {
        return 0;
    }
    let mut bound = 0;
    for shader in drawable.shaders.iter_mut().filter(|s| s.terrain().is_some() && s.terrain_far().is_none()) {
        let name = texture_name(key);
        if !shader.textures.contains(&name) {
            shader.textures.push(name.clone());
        }
        shader.samplers.push((TERRAIN_FAR, name));
        bound += 1;
    }
    bound
}

fn bind_far_colours(model: &str, drawable: &mut Drawable, known: &dyn Fn(u64) -> bool) -> usize {
    let mut bound = 0;
    for shader in &mut drawable.shaders {
        let key = |name: &str| u64::from_str_radix(name, 16).ok();
        let Some(normal) = shader.sampler(FAR_TERRAIN_NORMAL).and_then(key) else { continue };
        let Some(colour) = far_terrain_colour(model, normal).filter(|c| known(*c)) else { continue };
        let Some(old) = shader.sampler(DIFFUSE_TEX).map(str::to_owned) else { continue };
        if key(&old) == Some(colour) {
            continue;
        }
        let new = texture_name(colour);
        for (_, name) in shader.samplers.iter_mut().filter(|(p, _)| *p == DIFFUSE_TEX) {
            name.clone_from(&new);
        }
        for name in shader.textures.iter_mut().filter(|n| **n == old) {
            name.clone_from(&new);
        }
        bound += 1;
    }
    bound
}

#[cfg(test)]
mod tests {
    #[test]
    fn far_terrain_gets_the_colour_named_like_its_normal_map() {
        use rage_formats::drawable::Shader;
        use rage_rpf::rpf9::names::hash64;
        let key = |name: &str| texture_name(hash64(name.as_bytes()));
        let shader = |colour: &str, normal: &str| Shader {
            textures: vec![colour.to_owned()],
            samplers: vec![(DIFFUSE_TEX, colour.to_owned()), (FAR_TERRAIN_NORMAL, normal.to_owned())],
            ..Shader::default()
        };
        let other = texture_name(7);
        let mut d = Drawable {
            shaders: vec![
                shader(&other, &key("s14_e04_lod_005_nm")),
                shader(&other, &key("s14_e04_slod_nm")),
                // Named after another cell, and no far terrain at all: left alone.
                shader(&other, &key("s15_e04_slod_nm")),
                Shader { samplers: vec![(DIFFUSE_TEX, other.clone())], ..Shader::default() },
            ],
            ..Drawable::default()
        };
        assert_eq!(bind_far_colours("s14_e04_014_lod.#dr", &mut d, &|_| true), 2);
        let colours: Vec<&str> = d.shaders.iter().filter_map(|s| s.sampler(DIFFUSE_TEX)).collect();
        assert_eq!(colours, [key("s14_e04_lod_005_ab"), key("s14_e04_slod_ab"), other.clone(), other.clone()]);
        assert_eq!(d.shaders[0].textures, [key("s14_e04_lod_005_ab")]);
        // Already the right one, or a colour no pool has: nothing changes.
        assert_eq!(bind_far_colours("s14_e04_014_lod", &mut d, &|_| true), 0);
        let mut d = Drawable { shaders: vec![shader(&other, &key("s14_e04_slod_nm"))], ..Drawable::default() };
        assert_eq!(bind_far_colours("s14_e04_003_slod", &mut d, &|_| false), 0);
        assert_eq!(bind_far_colours("prop_barrel", &mut d, &|_| true), 0);
        // A whole cell from farther away, and a block of cells.
        for (model, stem) in [("n01_w06_slod2", "n01_w06_slod2"), ("n13_w05_n14_w06_slod3", "n13_w05_n14_w06_slod3")] {
            let mut d = Drawable { shaders: vec![shader(&other, &key(&format!("{stem}_nm")))], ..Drawable::default() };
            assert_eq!(bind_far_colours(model, &mut d, &|_| true), 1);
            assert_eq!(d.shaders[0].sampler(DIFFUSE_TEX), Some(key(&format!("{stem}_ab")).as_str()));
        }
    }

    #[test]
    fn near_terrain_gets_the_picture_of_its_cell_from_afar() {
        use rage_formats::drawable::{Shader, terrain_atlas_name};
        use rage_rpf::rpf9::names::hash64;
        let layers = || Shader {
            samplers: vec![(TERRAIN_ATLAS, terrain_atlas_name(["01", "02", "03", "04"]))],
            ..Shader::default()
        };
        let mut d = Drawable { shaders: vec![layers(), Shader::default()], ..Drawable::default() };
        assert_eq!(bind_cell_colours("a.rpf/s03_w09_021_hd.#dr", &mut d, &|_| true), 1);
        let far = texture_name(hash64(b"s03_w09_slod_ab"));
        assert_eq!(d.shaders[0].terrain_far(), Some(far.as_str()));
        assert_eq!((d.shaders[0].textures.as_slice(), d.shaders[1].terrain_far()), ([far].as_slice(), None));
        // Once is enough; far models, others and cells without the picture are left alone.
        assert_eq!(bind_cell_colours("s03_w09_021_hd", &mut d, &|_| true), 0);
        for (name, known) in [("s03_w09_021_lod", true), ("prop_rock_hd", true), ("s03_w09_021_hd", false)] {
            let mut d = Drawable { shaders: vec![layers()], ..Drawable::default() };
            assert_eq!(bind_cell_colours(name, &mut d, &|_| known), 0, "{name}");
        }
    }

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
    fn layers_named_by_keys_that_are_not_known_give_no_picture() {
        let catalog = Catalog::default();
        let name = rage_formats::drawable::terrain_atlas_name(["01", "02", "03", "04"]);
        assert!(catalog.atlas(&name, 16).is_none());
        assert!(catalog.atlas("no atlas", 16).is_none());
    }
}
