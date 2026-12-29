//! The textures of GTA V particle dictionaries (`.ypt`).
//!
//! A particle dictionary is changed like a model with textures of its own: nothing in it moves
//! ([`rage_formats::model_textures`]). Its particle rules point at the textures they use, so one that
//! is in use can be replaced but not removed.

use anyhow::{Context, Result, bail, ensure};
use rage_formats::texture::Texture;
use rage_formats::ypt::{self, ParticleDictionary};
use rage_formats::ytd::{Layout, TextureDictionary};
use rage_formats::ytd_write::{Edit, EditResult};
use rage_resource::Resource;

use super::{TextureKey, no_room, signature_of, texture_key, textures_match};

/// Changes the textures of the particle dictionary `res`, whose page flags are `flags`.
pub(super) fn edit(res: &Resource, vpath: &str, flags: (u32, u32), edits: &[Edit]) -> Result<EditResult> {
    let (before, textures) = open(res)?.with_context(|| format!("{vpath} has no textures"))?;
    let edited = apply(res, &textures, flags, edits)?;
    let expect = expected(&textures, edits);
    check(&before, expect, &edited.file).with_context(|| format!("{vpath}: reading the changed file again"))?;
    Ok(edited)
}

/// The dictionary and its textures; `None` when it has none.
fn open(res: &Resource) -> Result<Option<(ParticleDictionary, TextureDictionary)>> {
    let before = ypt::parse(res)?;
    ensure!(
        before.errors.is_empty(),
        "parts of the particle dictionary cannot be read ({}); refusing to change it",
        before.errors[0]
    );
    let textures = before.textures.clone();
    Ok(textures.map(|t| (before, t)))
}

fn apply(res: &Resource, textures: &TextureDictionary, flags: (u32, u32), edits: &[Edit]) -> Result<EditResult> {
    let list = ypt::texture_list(res)?;
    let used = ypt::textures_in_use(res)?;
    for e in edits {
        if let Edit::Remove(name) = e
            && used.iter().any(|u| u.eq_ignore_ascii_case(name))
        {
            bail!("{name} is used by the particles of this dictionary: it can be replaced, not removed");
        }
    }
    let enhanced = textures.layout == Layout::Enhanced;
    Ok(rage_formats::model_textures::apply(res, flags.0, flags.1, enhanced, &[list], edits)?)
}

/// What the textures of `before` are after `edits`.
fn expected(before: &TextureDictionary, edits: &[Edit]) -> Vec<TextureKey> {
    let mut list: Vec<Texture> = before.textures.clone();
    for e in edits {
        match e {
            Edit::Remove(name) => list.retain(|t| !t.name.eq_ignore_ascii_case(name)),
            Edit::Rename { from, to } => {
                list.iter_mut().filter(|t| t.name.eq_ignore_ascii_case(from)).for_each(|t| t.name.clone_from(to));
            }
            Edit::Set(new) => {
                let mut new = new.clone();
                new.format = before.layout.stored_format(new.format);
                new.data.truncate(new.expected_size().unwrap_or(new.data.len()));
                match list.iter_mut().find(|t| t.name.eq_ignore_ascii_case(&new.name)) {
                    Some(old) => *old = new,
                    None => list.push(new),
                }
            }
        }
    }
    list.iter().map(texture_key).collect()
}

/// Effects, rules and models, which no texture edit changes.
fn rest(d: &ParticleDictionary) -> (&[String], &[String], &[String], Vec<String>) {
    let models = d.drawables.iter().map(|(hash, model)| format!("{hash:08x} {}", signature_of(model))).collect();
    (&d.effects, &d.emitters, &d.particles, models)
}

/// Reads the written file again: the textures must be `expect` and all else as `before`.
fn check(before: &ParticleDictionary, expect: Vec<TextureKey>, file: &[u8]) -> Result<()> {
    let after = ypt::parse(&Resource::from_rsc7(file)?)?;
    ensure!(after.errors.is_empty(), "{}", after.errors.join("; "));
    ensure!(rest(before) == rest(&after), "effects, rules or models changed");
    let same = match &after.textures {
        Some(t) => t.errors.is_empty() && textures_match(expect, t),
        None => expect.is_empty(),
    };
    ensure!(same, "a texture reads back wrong");
    Ok(())
}

/// What the check of one particle dictionary found (`openrage verify --textures --rebuild`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Checked {
    pub textures: usize,
    /// Textures the particles point at, which cannot be removed.
    pub in_use: usize,
    /// Whether a texture of twice the size fitted into added pages.
    pub grown: bool,
}

/// Checks the writer on one particle dictionary, in memory; `None` when it has no textures. Every texture
/// written over itself must leave each byte as it was; the first one with other pixels, one of twice the
/// size and an added one must read back, with all else unchanged.
pub fn check_writer(res: &Resource, flags: (u32, u32)) -> Result<Option<Checked>> {
    let Some((before, textures)) = open(res)? else { return Ok(None) };
    let all: Vec<Edit> = textures.textures.iter().cloned().map(Edit::Set).collect();
    let same = Resource::from_rsc7(&apply(res, &textures, flags, &all)?.file)?;
    ensure!(
        same.system == res.system && same.graphics == res.graphics,
        "writing the textures over themselves changed it"
    );
    let try_edit = |edit: Edit| -> Result<bool> {
        let edits = [edit];
        match apply(res, &textures, flags, &edits) {
            Ok(r) => check(&before, expected(&textures, &edits), &r.file).map(|()| true),
            Err(e) if e.downcast_ref().is_some_and(no_room) => Ok(false),
            Err(e) => Err(e),
        }
    };
    let first = &textures.textures[0];
    let mut planted = first.clone();
    planted.data.iter_mut().for_each(|b| *b ^= 0x5A);
    ensure!(try_edit(Edit::Set(planted))?, "no room for a texture of the same size");
    let sized = |name: &str, width: u32, height: u32, levels: u32| -> Result<Edit> {
        let mut t = Texture { name: name.into(), width, height, levels, ..first.clone() };
        t.data = (0..t.expected_size().context("unsupported format")?).map(|i| (i * 7 % 251) as u8).collect();
        Ok(Edit::Set(t))
    };
    let grown = try_edit(sized(&first.name, first.width * 2, first.height * 2, first.levels)?)?;
    try_edit(sized("openrage_check", 8, 8, 1)?)?;
    Ok(Some(Checked { textures: textures.textures.len(), in_use: ypt::textures_in_use(res)?.len(), grown }))
}

#[cfg(test)]
mod tests;
