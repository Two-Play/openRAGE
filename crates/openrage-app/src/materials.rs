//! Looking at and changing the materials of a model: the numbers and textures of its shaders, their preset and
//! when they are drawn. The same for every game; what one cannot do is refused with the reason.
//!
//! A preset (`.sps`) names a shader and when it is drawn. A model's numbers and textures are those of its shader, so
//! only another preset of the same shader can take the place of one.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail, ensure};
use rage_crypto::GtaVKeys;
use rage_formats::materials::{self, Change, Edit, Group, Layout, Material, Output, Param, Value};
use rage_resource::Resource;
use rage_rpf::EntryKind;
use rage_rpf::vfs::Node;

use crate::install::{Op, apply_at};
use crate::textures::loose;

mod presets;
mod text;

pub use presets::{Preset, Presets};
pub use text::{BUCKETS, bucket, change, number, show};

/// The files whose materials can be changed.
const EXTENSIONS: [&str; 9] = ["ydr", "yft", "ydd", "wdr", "wft", "wdd", "#dr", "#ft", "#dd"];

/// Whether `name` is that of a model whose materials can be changed.
pub fn is_model(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, ext)| EXTENSIONS.iter().any(|e| ext.eq_ignore_ascii_case(e)))
}

fn extension(name: &str) -> String {
    name.rsplit('.').next().unwrap_or_default().to_ascii_lowercase()
}

/// A model file.
struct File {
    resource: Resource,
    layout: Layout,
    /// The flags in its header (GTA IV: only the first; GTA V).
    flags: (u32, u32),
    /// The file itself, where a changed one is made from it (Red Dead Redemption 2, GTA VI).
    data: Vec<u8>,
    ext: String,
}

/// The materials of a model.
pub struct Materials {
    pub layout: Layout,
    /// One per drawable that has shaders of its own.
    pub groups: Vec<Group>,
}

impl File {
    /// A whole file, as it is on disk after Extract.
    fn from_bytes(data: Vec<u8>, name: &str) -> Result<Self> {
        ensure!(is_model(name), "{name} is not a model whose materials can be changed");
        let ext = extension(name);
        let word = |at: usize| data.get(at..at + 4).and_then(|b| b.try_into().ok()).map(u32::from_le_bytes);
        let (resource, flags) = match data.get(..4) {
            Some(b"RSC\x05") => (Resource::from_rsc5(&data)?, (word(8).unwrap_or(0), 0)),
            Some(b"RSC7") => (Resource::from_rsc7(&data)?, word(8).zip(word(12)).context("the file is cut off")?),
            _ => {
                if let Some(resource) = rage_rpf::rpf8::parse_resource_file(&data) {
                    return Ok(Self { resource, layout: Layout::Rdr2, flags: (0, 0), data, ext });
                }
                let (bytes, trailer) =
                    rage_rpf::rpf9::loose::split(&data).with_context(|| format!("{name} is not a model"))?;
                let (system, graphics) =
                    bytes.split_at_checked(trailer.parts().0 as usize).context("the file is cut off")?;
                let resource = Resource { version: 0, system: system.to_vec(), graphics: graphics.to_vec() };
                return Ok(Self { resource, layout: Layout::Gta6, flags: (0, 0), data, ext });
            }
        };
        let layout = materials::layout_of(&resource, &data)?;
        Ok(Self { resource, layout, flags, data: Vec::new(), ext })
    }

    fn of_node(node: Node, vpath: &str) -> Result<Self> {
        ensure!(is_model(vpath), "{vpath} is not a model whose materials can be changed");
        match node {
            Node::PlainFile(path) => Self::from_bytes(loose::bytes(&path)?, vpath),
            Node::Gta4File(archive, id) => Self::from_bytes(archive.read(id)?, vpath),
            Node::Rpf8File(rpf, i) => {
                let entry = rpf.entries().and_then(|e| e.get(i)).with_context(|| format!("{vpath} not found"))?.clone();
                Self::from_bytes(rpf.resource_file(&entry)?, vpath)
            }
            Node::Rpf9File(rpf, i) => Self::from_bytes(crate::rpf9::file(&rpf, i)?, vpath),
            Node::ArchiveFile(rpf, id) => {
                let EntryKind::Resource { system_flags, graphics_flags, .. } = rpf.entry(id).kind else {
                    bail!("{vpath} is not a resource")
                };
                let resource = rpf.read_resource(id)?;
                let layout = materials::layout_of(&resource, b"RSC7")?;
                let flags = (system_flags, graphics_flags);
                Ok(Self { resource, layout, flags, data: Vec::new(), ext: extension(vpath) })
            }
            _ => bail!("{vpath} is not a file"),
        }
    }

    fn materials(&self) -> Result<Materials> {
        let groups = materials::read(&self.resource, self.layout, &self.ext).context("reading the materials")?;
        Ok(Materials { layout: self.layout, groups })
    }

    /// The whole changed file. What was written is read again and compared before it is given out.
    fn edited(&self, edits: &[Edit]) -> Result<Vec<u8>> {
        let file = match materials::apply(&self.resource, self.layout, &self.ext, self.flags, edits)? {
            Output::File(file) => file,
            Output::Resource(new) if self.layout == Layout::Gta6 => {
                let mut file = new.system;
                file.extend(&new.graphics);
                // What says how to read it stays: the parts are as large as before.
                file.extend(self.data.get(file.len()..).unwrap_or_default());
                file
            }
            Output::Resource(new) => crate::rdr2::textures::with_pages(&self.data, &new),
        };
        let again = Self::from_bytes(file.clone(), &format!("model.{}", self.ext)).context("reading it again")?;
        check(&again.materials()?.groups, edits).context("the changed model reads back wrong; nothing was written")?;
        Ok(file)
    }
}

/// Whether the materials read as `edits` want them; of several changes of one thing the last counts.
fn check(groups: &[Group], edits: &[Edit]) -> Result<()> {
    let target = |e: &Edit| {
        let what = match &e.change {
            Change::Numbers(i, _) | Change::Texture(i, _) => Some(*i),
            Change::Bucket(_) | Change::Preset(..) => None,
        };
        (e.group, e.material, what)
    };
    for (n, e) in edits.iter().enumerate() {
        if edits[n + 1..].iter().any(|later| target(later) == target(e)) {
            continue;
        }
        let m = groups.get(e.group).and_then(|g| g.materials.get(e.material)).context("a material is gone")?;
        let read = |i: usize| m.params.get(i).map(|p| &p.value);
        let same = match &e.change {
            Change::Numbers(i, want) => {
                let alike = |(a, b): (&f32, &f32)| a == b || (a.is_nan() && b.is_nan());
                matches!(read(*i), Some(Value::Numbers(v)) if v.len() == want.len() && v.iter().zip(want).all(alike))
            }
            Change::Texture(i, want) => {
                let lower = |n: &Option<String>| n.as_ref().map(|n| n.to_ascii_lowercase());
                matches!(read(*i), Some(Value::Texture { name, .. }) if lower(name) == lower(want))
            }
            Change::Bucket(want) => m.bucket == *want,
            Change::Preset(want, bucket) => {
                m.bucket == *bucket
                    && m.preset.as_ref().is_some_and(|p| {
                        p.eq_ignore_ascii_case(want)
                            || *p == materials::unknown_preset(materials::preset_hash(&want.to_ascii_lowercase()))
                    })
            }
        };
        ensure!(same, "{}", m.shader);
    }
    Ok(())
}

/// Refuses presets that are not of the shader the material has, or that say something else about when it is drawn.
fn check_presets(groups: &[Group], presets: &Presets, edits: &[Edit]) -> Result<()> {
    for e in edits {
        let Change::Preset(name, bucket) = &e.change else { continue };
        let material = groups.get(e.group).and_then(|g| g.materials.get(e.material)).context("no such material")?;
        let preset = presets.fitting(material, name)?;
        ensure!(preset.bucket == *bucket, "{name} is drawn in bucket {}, not {bucket}", preset.bucket);
    }
    Ok(())
}

/// The materials of the model at `vpath`, as the game sees it.
pub fn read(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, vpath: &str) -> Result<Materials> {
    File::of_node(rage_mods::resolve(game_dir, vpath, keys)?.0, vpath)?.materials()
}

/// The materials of a model file that lies on disk.
pub fn read_on_disk(path: &Path) -> Result<Materials> {
    File::from_bytes(loose::bytes(path)?, &path.to_string_lossy())?.materials()
}

/// The model at `vpath` with `edits`, without writing it. `presets` are the game's ([`Presets::of_game`]).
pub fn edited(
    game_dir: &Path,
    keys: Option<Arc<GtaVKeys>>,
    vpath: &str,
    presets: &Presets,
    edits: &[Edit],
) -> Result<Vec<u8>> {
    let file = File::of_node(rage_mods::resolve(game_dir, vpath, keys)?.0, vpath)?;
    check_presets(&file.materials()?.groups, presets, edits)?;
    file.edited(edits)
}

/// Changes the model at `vpath` in the mods folder (GTA IV: the update folder or, when chosen, the game files), to
/// be undone like any other change.
pub fn apply(
    game_dir: &Path,
    keys: Option<Arc<GtaVKeys>>,
    vpath: &str,
    presets: &Presets,
    edits: &[Edit],
) -> Result<PathBuf> {
    let file = edited(game_dir, keys.clone(), vpath, presets, edits)?;
    let name = vpath.rsplit('/').next().unwrap_or(vpath);
    let description = format!("Changed materials of {name}");
    if crate::install::split(game_dir, vpath).is_none() {
        return crate::textures::write_loose(game_dir, vpath, &file, &description);
    }
    Ok(apply_at(game_dir, keys, vpath, Op::Set(file), &description)?.path)
}

/// A model file on disk with `edits`. A preset needs those of the game.
pub fn edited_on_disk(path: &Path, presets: &Presets, edits: &[Edit]) -> Result<Vec<u8>> {
    let file = File::from_bytes(loose::bytes(path)?, &path.to_string_lossy())?;
    check_presets(&file.materials()?.groups, presets, edits)?;
    file.edited(edits)
}

/// Changes a model file on disk that belongs to no game folder. The file as it was before its first change stays
/// beside it ([`loose::backup_of`]).
pub fn apply_on_disk(path: &Path, presets: &Presets, edits: &[Edit]) -> Result<()> {
    loose::change_on_disk(path, |_| edited_on_disk(path, presets, edits))
}

#[cfg(test)]
mod tests;
