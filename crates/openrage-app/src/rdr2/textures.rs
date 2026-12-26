//! Changing Red Dead Redemption 2's texture dictionaries (`.ytd`) and the textures inside its models (`.ydr`,
//! `.yft`, `.ydd`), in an archive or already replaced in `lml/replace`.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, ensure};
use rage_formats::texture::Texture;
use rage_formats::ytd_rdr2::{self, Edited};
use rage_formats::ytd_write::{Edit, EditResult};
use rage_formats::{drawable, embed_rdr2};
use rage_resource::Resource;

/// A dictionary in an archive, as entry `i` of `rpf`.
pub(crate) fn edit_packed(rpf: Arc<rage_rpf::Rpf8>, i: usize, vpath: &str, edits: &[Edit]) -> Result<EditResult> {
    let entry = rpf.entries().and_then(|e| e.get(i)).with_context(|| format!("{vpath} not found"))?.clone();
    edit_file(&rpf.resource_file(&entry)?, vpath, edits)?.with_context(|| format!("{vpath} is not a resource"))
}

/// A dictionary already replaced in `lml/replace` (an `RSC8` file); `None`
/// when there is no file at `path` or it is not one.
pub(crate) fn edit_replaced(path: &Path, vpath: &str, edits: &[Edit]) -> Result<Option<EditResult>> {
    match std::fs::read(path) {
        Ok(file) => edit_file(&file, vpath, edits),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
    }
}

/// Changes the dictionary, or the textures of the model, in an `RSC8` file; `None` when `file` is not one.
fn edit_file(file: &[u8], vpath: &str, edits: &[Edit]) -> Result<Option<EditResult>> {
    let Some(res) = rage_rpf::rpf8::parse_resource_file(file) else { return Ok(None) };
    let edited = match crate::textures::gta5_model_ext(vpath) {
        Some(ext) => edit_model(&res, ext, edits).with_context(|| vpath.to_owned())?,
        None => {
            let dict = rage_formats::ytd::parse_rdr2(&res).context("reading the texture dictionary")?;
            ytd_rdr2::apply(&res, &dict, edits)?
        }
    };
    Ok(Some(EditResult {
        file: with_pages(file, &edited.resource),
        in_place: edited.in_place,
        replaced: edited.replaced,
        added: edited.added,
        removed: edited.removed,
    }))
}

/// Replaces textures of a model (`ext`: `ydr`, `yft`, `ydd`) and reads them again.
pub fn edit_model(res: &Resource, ext: &str, edits: &[Edit]) -> Result<Edited> {
    let dicts = drawable::embedded_texture_dicts_rdr2(res, ext)?;
    ensure!(!dicts.is_empty(), "the model has no textures of its own");
    let edited = embed_rdr2::apply(res, &dicts, edits)?;
    check_model(res, &edited.resource, &dicts, edits).context("reading the changed model again")?;
    Ok(edited)
}

/// Whether each list of textures of the changed model reads as the old one with `edits`.
fn check_model(old: &Resource, new: &Resource, dicts: &[u64], edits: &[Edit]) -> Result<()> {
    for &at in dicts {
        let before = rage_formats::ytd::parse_rdr2_at(old, at)?;
        let after = rage_formats::ytd::parse_rdr2_at(new, at)?;
        ensure!(after.errors.is_empty() && after.textures.len() == before.textures.len(), "a texture is gone");
        for (was, is) in before.textures.iter().zip(&after.textures) {
            // The last edit of a name counts.
            let edit = edits.iter().rev().find_map(|e| match e {
                Edit::Set(t) if t.name.eq_ignore_ascii_case(&was.name) => Some(t),
                _ => None,
            });
            let want = edit.unwrap_or(was);
            let shape = |t: &Texture| (t.width, t.height, t.levels, t.format);
            let size = is.data.len();
            ensure!(
                is.name == was.name && shape(is) == shape(want) && want.data.get(..size) == Some(&is.data[..]),
                "{} reads back wrong",
                was.name
            );
        }
    }
    Ok(())
}

/// What the check of one model found ([`check_model_writer`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Checked {
    pub textures: usize,
    /// Whether a texture of twice the size had room.
    pub grown: bool,
}

/// Checks the writer on one model, in memory; `None` when it has no textures of its own. Every texture
/// written over itself must leave each byte as it was. Then the first one gets other pixels, a smaller size
/// and twice the size: each must read back, with no byte changed outside its structure, its pixels and the
/// page count.
pub fn check_model_writer(res: &Resource, ext: &str) -> Result<Option<Checked>> {
    let dicts = drawable::embedded_texture_dicts_rdr2(res, ext)?;
    let mut all = Vec::new();
    for &at in &dicts {
        all.extend(rage_formats::ytd::parse_rdr2_at(res, at)?.textures);
    }
    let Some(first) = all.first().cloned() else { return Ok(None) };
    if dicts.len() == 1 {
        let own: Vec<Edit> = all.iter().cloned().map(Edit::Set).collect();
        let same = edit_model(res, ext, &own)?;
        ensure!(
            same.in_place && same.resource.system == res.system && same.resource.graphics == res.graphics,
            "writing the textures over themselves changed the model"
        );
    }
    let write = |t: Texture| -> Result<Edited> {
        let edited = edit_model(res, ext, &[Edit::Set(t)])?;
        only_texture_changed(res, &edited.resource, &dicts, &first.name)?;
        Ok(edited)
    };
    let mut planted = first.clone();
    planted.data.iter_mut().for_each(|b| *b ^= 0x5A);
    // Another part of a dictionary can have a smaller texture of the same name, which then moves.
    let shape = |t: &Texture| (t.width, t.height, t.levels, t.format);
    let alike = all.iter().filter(|t| t.name.eq_ignore_ascii_case(&first.name)).all(|t| shape(t) == shape(&first));
    let in_place = write(planted)?.in_place;
    ensure!(in_place || !alike, "a texture of the same shape was not written in place");
    let sized = |width: u32, height: u32| -> Result<Texture> {
        let mut t = Texture { width, height, levels: 1, ..first.clone() };
        t.data = (0..t.expected_size().context("unsupported format")?).map(|i| (i * 7 % 251) as u8).collect();
        Ok(t)
    };
    if first.width >= 8 && first.height >= 8 {
        write(sized((first.width / 2).next_multiple_of(4), (first.height / 2).next_multiple_of(4))?)?;
    }
    let grown = match write(sized(first.width * 2, first.height * 2)?) {
        Ok(_) => true,
        Err(e) if format!("{e:#}").contains("no room for larger ones") => false,
        Err(e) => return Err(e),
    };
    Ok(Some(Checked { textures: all.len(), grown }))
}

/// Whether `new` differs from `old` only in the texture `name` of the lists at `dicts` and the page count.
fn only_texture_changed(old: &Resource, new: &Resource, dicts: &[u64], name: &str) -> Result<()> {
    let info = old.u64(Resource::ROOT + 8)?;
    let mut allowed = Vec::new();
    allowed.push(info + 9..info + 10);
    for &at in dicts {
        let dict = rage_formats::ytd::parse_rdr2_at(old, at)?;
        for (i, t) in dict.textures.iter().enumerate().filter(|(_, t)| t.name.eq_ignore_ascii_case(name)) {
            let structure = old.u64(old.u64(at + 0x30)? + i as u64 * 8)?;
            let room = u64::from(old.u32(structure + 8)?) * u64::from(old.u32(structure + 12)?);
            ensure!(room as usize >= t.data.len(), "{name}: pixels outside their room");
            allowed.push(structure..structure + 0xB0);
            allowed.push(dict.stored[i].data_ptr..dict.stored[i].data_ptr + room);
        }
    }
    for (base, a, b) in [(Resource::ROOT, &old.system, &new.system), (0x6000_0000, &old.graphics, &new.graphics)] {
        ensure!(b.len() >= a.len(), "the model got shorter");
        for (i, _) in a.iter().zip(b).enumerate().filter(|(_, (x, y))| x != y) {
            let at = base + i as u64;
            ensure!(allowed.iter().any(|r| r.contains(&at)), "a byte outside the texture changed, at {at:#x}");
        }
    }
    Ok(())
}

/// The `RSC8` file `file` with the pages of `res` instead of its own: the
/// header says their sizes and that they are not compressed, all else in it
/// (the version among it) stays.
pub fn with_pages(file: &[u8], res: &Resource) -> Vec<u8> {
    let info = u32::from_le_bytes([file[4], file[5], file[6], file[7]]);
    let mut out = file[..4].to_vec();
    out.extend(rage_rpf::rpf8::uncompressed_info(info).to_le_bytes());
    for (at, pages) in [(8, &res.system), (12, &res.graphics)] {
        let old = u32::from_le_bytes([file[at], file[at + 1], file[at + 2], file[at + 3]]);
        // The lowest four bits are half of the version; sizes are multiples of 16.
        let size = pages.len().next_multiple_of(16) as u32;
        out.extend((size | (old & 0xF)).to_le_bytes());
    }
    for pages in [&res.system, &res.graphics] {
        out.extend(pages);
        out.resize(out.len().next_multiple_of(16), 0);
    }
    out
}

#[cfg(test)]
mod tests {
    use rage_formats::texture::{Dimension, Format};
    use rage_rpf::rpf8::{RSC8_MAGIC, parse_resource_file};

    use super::*;

    fn texture(name: &str, side: u32) -> Texture {
        let data = vec![side as u8; (side * side / 2) as usize];
        Texture {
            name: name.into(),
            width: side,
            height: side,
            depth: 1,
            levels: 1,
            format: Format::BC1_UNORM,
            dimension: Dimension::Texture2D,
            usage: 0,
            data,
        }
    }

    /// An `RSC8` file of version 2 with these textures.
    fn file(textures: &[Texture]) -> Vec<u8> {
        let head = [RSC8_MAGIC, 0x1F02, 0, 2].map(u32::to_le_bytes).concat();
        with_pages(&head, &ytd_rdr2::create(textures).unwrap())
    }

    fn names(file: &[u8]) -> Vec<(String, u32)> {
        let dict = rage_formats::ytd::parse_rdr2(&parse_resource_file(file).unwrap()).unwrap();
        assert!(dict.errors.is_empty(), "{:?}", dict.errors);
        let mut out: Vec<_> = dict.textures.iter().map(|t| (t.name.clone(), t.width)).collect();
        out.sort();
        out
    }

    #[test]
    fn a_changed_oodle_file_reads_back() {
        let old = rage_rpf::rpf8::oodle_stored_resource_file(&file(&[texture("a", 64)])).unwrap();
        let new = edit_file(&old, "a.ytd", &[Edit::Set(texture("b", 32))]).unwrap().unwrap();
        assert_eq!(names(&new.file), [("a".to_string(), 64), ("b".to_string(), 32)]);
    }

    #[test]
    fn a_changed_dictionary_is_a_file_with_the_new_sizes() {
        let old = file(&[texture("a", 64), texture("b", 64)]);
        let edits = [Edit::Set(texture("a", 512)), Edit::Set(texture("c", 32)), Edit::Remove("B".into())];
        let new = edit_file(&old, "a.ytd", &edits).unwrap().unwrap();
        assert_eq!((new.in_place, new.replaced, new.added, new.removed), (false, 1, 1, 1));
        assert_eq!(new.file[..8], old[..8]);
        assert_eq!(names(&new.file), [("a".to_string(), 512), ("c".to_string(), 32)]);
        let res = parse_resource_file(&new.file).unwrap();
        assert_eq!(res.version, 2);
        assert_eq!(new.file.len(), 16 + res.system.len() + res.graphics.len());
    }

    #[test]
    fn a_replacement_of_the_same_shape_keeps_the_header() {
        let old = file(&[texture("a", 64)]);
        let mut t = texture("a", 64);
        t.data.fill(9);
        let new = edit_file(&old, "a.ytd", &[Edit::Set(t)]).unwrap().unwrap();
        assert!(new.in_place);
        assert_eq!((new.file.len(), &new.file[..16]), (old.len(), &old[..16]));
        assert_ne!(new.file, old);
    }

    #[test]
    fn a_file_that_is_no_resource_is_told_apart_from_a_broken_dictionary() {
        assert!(edit_file(b"hello", "a.ytd", &[]).unwrap().is_none());
        assert!(edit_replaced(Path::new("this-file-does-not-exist.ytd"), "a.ytd", &[]).unwrap().is_none());
        // A file that is there but cannot be read is an error, not "no file".
        // (Windows does not report reading a folder as such an error.)
        if cfg!(unix) {
            let err = edit_replaced(Path::new(env!("CARGO_MANIFEST_DIR")), "a.ytd", &[]).unwrap_err();
            assert!(err.to_string().starts_with("reading "), "{err}");
        }
        let broken = with_pages(
            &[RSC8_MAGIC, 0x1F02, 0, 2].map(u32::to_le_bytes).concat(),
            &Resource { version: 2, system: Vec::new(), graphics: Vec::new() },
        );
        let err = edit_file(&broken, "a.ytd", &[]).unwrap_err();
        assert!(err.to_string().starts_with("reading the texture dictionary"), "{err}");
    }
}
