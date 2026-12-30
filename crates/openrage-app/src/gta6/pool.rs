//! Changing single textures of GTA VI's texture pools (`.ttpf`).
//!
//! A pool can be several GB large, and not all of what its tables say is
//! known, so it is never copied or written. A changed texture is kept as a DDS
//! file named by the texture's key, `pool_textures/<key>.dds` in the mods
//! folder. Models name textures by the same key, so OpenRAGE shows it on every
//! model that uses it and in every pool that has it. This is OpenRAGE's own
//! form: the game does not know it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use anyhow::{Context, Result, bail};
use rage_formats::dds;
use rage_formats::drawable6::texture_name;
use rage_formats::texture::Texture;
use rage_formats::ttpf::Pool;
use rage_formats::ytd::TextureDictionary;
use rage_formats::ytd_write::{Edit, EditResult};
use rage_rpf::vfs;

use crate::install::{mods_dir_path, put_loose_in, remove_loose_in};
use crate::journal::Journal;

/// The folder of the changed textures, in the mods folder.
pub const FOLDER: &str = "pool_textures";

/// The changed textures: per key, the file and when it was written.
pub type Changed = HashMap<u64, (PathBuf, SystemTime)>;

/// The changed textures of a game, read again when the mods folder changed.
#[derive(Default)]
pub(crate) struct Watched(Mutex<Option<(Stamp, Arc<Changed>)>>);

type Stamp = [Option<SystemTime>; 2];

impl Watched {
    pub(crate) fn get(&self, game_dir: &Path) -> Arc<Changed> {
        let mut known = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let now = stamp(game_dir);
        if let Some((then, changed)) = known.as_ref()
            && *then == now
        {
            return Arc::clone(changed);
        }
        let changed = Arc::new(changed(game_dir));
        *known = Some((now, Arc::clone(&changed)));
        changed
    }
}

/// When a change was last recorded, and when a file last came or went.
fn stamp(game_dir: &Path) -> Stamp {
    let Some(mods) = rage_mods::mods_dir(game_dir) else { return [None; 2] };
    [".openrage/journal", FOLDER].map(|dir| std::fs::metadata(mods.join(dir)).and_then(|m| m.modified()).ok())
}

/// The changed textures in the mods folder.
pub fn changed(game_dir: &Path) -> Changed {
    let folder = rage_mods::mods_dir(game_dir).and_then(|mods| vfs::find_case_insensitive(&mods, FOLDER));
    let files = folder.and_then(|dir| std::fs::read_dir(dir).ok()).into_iter().flatten().flatten();
    files
        .filter_map(|file| {
            let name = file.file_name().to_string_lossy().to_ascii_lowercase();
            let key = key_of(name.strip_suffix(".dds")?)?;
            Some((key, (file.path(), file.metadata().ok()?.modified().ok()?)))
        })
        .collect()
}

fn key_of(name: &str) -> Option<u64> {
    (name.len() == 16).then(|| u64::from_str_radix(name, 16).ok()).flatten()
}

/// A changed texture, without the levels larger than `side` pixels.
pub(crate) fn read(file: &Path, name: String, side: Option<u32>) -> Result<Texture> {
    let data = std::fs::read(file).with_context(|| format!("reading {}", file.display()))?;
    let mut texture = dds::from_dds(&name, &data).with_context(|| format!("{}", file.display()))?;
    let Some(side) = side.filter(|_| texture.depth == 1) else { return Ok(texture) };
    while texture.levels > 1 && texture.width.max(texture.height) > side {
        let largest = texture.level_size(0).filter(|size| *size < texture.data.len()).context("an unknown format")?;
        texture.data.drain(..largest);
        texture.levels -= 1;
        (texture.width, texture.height) = ((texture.width / 2).max(1), (texture.height / 2).max(1));
    }
    Ok(texture)
}

/// The changed texture in the place of number `index` of a pool, named like the pool's.
pub fn shown(file: &Path, index: usize) -> Result<Texture> {
    read(file, format!("{index:06}"), None)
}

/// The pool `vpath` names: `….ttpf`, or a page of one as the window lists it
/// (`….ttpf/000128-000191`).
pub fn pool_of(vpath: &str) -> Option<&str> {
    let is_pool = |path: &str| path.to_ascii_lowercase().ends_with(".ttpf");
    let page = |text: &str| text.bytes().all(|b| b.is_ascii_digit() || b == b'-');
    match vpath.rsplit_once('/') {
        Some((pool, rest)) if is_pool(pool) && page(rest) => Some(pool),
        _ => is_pool(vpath).then_some(vpath),
    }
}

fn open(game_dir: &Path, vpath: &str) -> Result<Pool> {
    let pool = pool_of(vpath).with_context(|| format!("{vpath} is no texture pool"))?;
    let file = vfs::find_case_insensitive(game_dir, pool).with_context(|| format!("{pool}: not found"))?;
    Pool::open(&file).with_context(|| pool.to_owned())
}

/// The number and key of the texture called `name`: its number in the pool, or its key.
fn find(pool: &Pool, name: &str) -> Option<(usize, u64)> {
    let number = match key_of(name) {
        Some(key) => pool.keys().iter().position(|k| *k == key)?,
        None => name.parse().ok()?,
    };
    pool.keys().get(number).filter(|key| **key != 0).map(|key| (number, *key))
}

/// The texture called `name` with all its levels, as OpenRAGE shows it.
pub(crate) fn texture(game_dir: &Path, vpath: &str, name: &str) -> Result<Texture> {
    let pool = open(game_dir, vpath)?;
    let (number, key) = find(&pool, name).with_context(|| format!("{vpath} has no texture {name}"))?;
    match changed(game_dir).get(&key) {
        Some((file, _)) => read(file, name.to_owned(), None),
        None => original(&pool, number, name),
    }
}

/// The pool's own texture; refused if its largest level cannot be read.
fn original(pool: &Pool, number: usize, name: &str) -> Result<Texture> {
    let texture = pool.texture_with_mips(number, None)?;
    if pool.descriptor(number).is_none_or(|d| (d.width, d.height) != (texture.width, texture.height)) {
        bail!("{name}: only a smaller level of this texture can be read, so it cannot be replaced");
    }
    Ok(Texture { name: name.to_owned(), ..texture })
}

/// Textures of a pool as a dictionary: those `names` calls, changed ones in place of the pool's.
pub fn dictionary(game_dir: &Path, vpath: &str, names: &[&str]) -> Result<TextureDictionary> {
    let textures = names.iter().map(|name| texture(game_dir, vpath, name)).collect::<Result<_>>()?;
    Ok(super::textures::dictionary(textures))
}

/// The textures of a page of a pool (`….ttpf/000128-000191`), as OpenRAGE shows them; those
/// that cannot be read are counted in the errors.
pub fn page(game_dir: &Path, vpath: &str) -> Result<TextureDictionary> {
    let range = vpath.rsplit_once('/').and_then(|(_, page)| page.split_once('-'));
    let Some((Ok(from), Ok(to))) = range.map(|(a, b)| (a.parse::<usize>(), b.parse::<usize>())) else {
        bail!("name the textures wanted, for example {vpath}/000000-000063");
    };
    let pool = open(game_dir, vpath)?;
    let changed = changed(game_dir);
    let (mut textures, mut errors) = (Vec::new(), Vec::new());
    for number in from..pool.len().min(to.saturating_add(1)) {
        let modded = pool.keys().get(number).and_then(|key| changed.get(key));
        let read = match modded {
            Some((file, _)) => shown(file, number),
            None => pool.texture_with_mips(number, None).map_err(Into::into),
        };
        match read {
            Ok(texture) => textures.push(texture),
            Err(e) => errors.push(format!("{number:06}: {e:#}")),
        }
    }
    Ok(TextureDictionary { errors, ..super::textures::dictionary(textures) })
}

/// What a change writes: per key the DDS file, or nothing to take the changed texture away.
type Plan = Vec<(u64, Option<Vec<u8>>)>;

/// Puts changed textures of the pool at `vpath` into the mods folder, or takes them away again.
pub(crate) fn edit(game_dir: &Path, vpath: &str, edits: &[Edit]) -> Result<(EditResult, PathBuf)> {
    if !super::install::is_gta6(game_dir) {
        bail!("{vpath}: texture pools are GTA VI's");
    }
    write(game_dir, vpath, plan(game_dir, vpath, edits)?)
}

/// Writes what was planned, as one step to undo.
fn write(game_dir: &Path, vpath: &str, plan: Plan) -> Result<(EditResult, PathBuf)> {
    let mut result = EditResult { file: Vec::new(), in_place: true, replaced: 0, added: 0, removed: 0 };
    let mut path = PathBuf::new();
    let mut journal = Journal::new(&mods_dir_path(game_dir));
    if plan.len() > 1 {
        let name = journal.step_name(&format!("Changed {} textures of {vpath}", plan.len()));
        journal = journal.one_step(&name);
    }
    for (key, file) in plan {
        let name = texture_name(key);
        let rel = format!("{FOLDER}/{name}.dds");
        match file {
            Some(file) => {
                path = put_loose_in(game_dir, &rel, &file, &format!("Replaced texture {name}"), &journal)?;
                if std::fs::read(&path).ok().as_ref() != Some(&file) {
                    bail!("{} does not hold what was written; undo the change", path.display());
                }
                (result.file, result.replaced) = (file, result.replaced + 1);
            }
            None => {
                remove_loose_in(game_dir, &rel, &format!("Removed the changed texture {name}"), &journal)?;
                path = PathBuf::from(rel);
                result.removed += 1;
            }
        }
    }
    Ok((result, path))
}

/// Checks everything before the first file is written.
fn plan(game_dir: &Path, vpath: &str, edits: &[Edit]) -> Result<Plan> {
    let pool = open(game_dir, vpath)?;
    let changed = changed(game_dir);
    let mut plan = Vec::new();
    for edit in edits {
        let (Edit::Set(Texture { name, .. }) | Edit::Remove(name) | Edit::Rename { from: name, .. }) = edit;
        let (number, key) = find(&pool, name).with_context(|| {
            format!("{vpath} has no texture {name}: textures of pools can be replaced, but not added")
        })?;
        plan.push((
            key,
            match edit {
                Edit::Rename { .. } => bail!("{name}: textures of pools are found by their key and have no name"),
                Edit::Remove(_) if changed.contains_key(&key) => None,
                Edit::Remove(_) => {
                    bail!("{name}: the pool's own textures are never removed, and there is no changed one")
                }
                Edit::Set(texture) => Some(checked(&original(&pool, number, name)?, texture)?),
            },
        ));
    }
    if plan.is_empty() {
        bail!("nothing to do");
    }
    Ok(plan)
}

/// The DDS file of `new`, which must have the shape of the pool's texture and read back the same.
fn checked(old: &Texture, new: &Texture) -> Result<Vec<u8>> {
    let shape = |t: &Texture| (t.width, t.height, t.depth, t.levels, t.format, t.dimension, t.data.len());
    if shape(old) != shape(new) {
        bail!(
            "{} is {}×{} {} with {} mip levels, the new texture {}×{} {} with {}: they must be the same",
            old.name,
            old.width,
            old.height,
            old.format.name(),
            old.levels,
            new.width,
            new.height,
            new.format.name(),
            new.levels
        );
    }
    let file = dds::to_dds(new);
    let again = dds::from_dds(&new.name, &file).context("the new texture does not read back")?;
    if shape(&again) != shape(new) || again.data != new.data {
        bail!("{}: the new texture does not read back as it was given", old.name);
    }
    Ok(file)
}

#[cfg(test)]
mod tests;
