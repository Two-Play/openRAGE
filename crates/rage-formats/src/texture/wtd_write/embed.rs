//! A texture dictionary for a model that has none, and new ones as files of their own.

use super::*;

/// The first words of the structures, as most of the game's files have them.
/// They differ between its files (five values each), so the game cannot
/// depend on them; like the block pointers, it sets them when loading.
const DICTIONARY_CLASS: u32 = 0x006A_08A0;
const TEXTURE_CLASS: u32 = 0x006B_1D94;
/// The RSC5 type of a texture dictionary.
const KIND: u32 = 8;

/// The header of the game's empty dictionaries: one system page of 4 KB.
const EMPTY_FLAGS: u32 = 0xC000_0010;
/// Where they have the block map, which the game fills in while it loads.
const BLOCK_MAP: usize = 0x20;

/// A new dictionary with these textures (or none), as a standalone RSC5 file.
pub fn create(textures: &[Texture]) -> Result<Vec<u8>, ResourceError> {
    let mut system = vec![0; 0x1000];
    put_u32(&mut system, 0x00, DICTIONARY_CLASS);
    put_u32(&mut system, 0x04, Resource::ROOT as u32 + BLOCK_MAP as u32);
    put_u32(&mut system, 0x0C, 1);
    let res = Resource { version: KIND, system, graphics: Vec::new() };
    let empty = rage_resource::write_rsc5(KIND, EMPTY_FLAGS, &res.system, &[])?;
    if textures.is_empty() {
        return Ok(empty);
    }
    let edits: Vec<Edit> = textures.iter().cloned().map(Edit::Set).collect();
    let dict = crate::ytd::parse_gta4(&res)?;
    Ok(apply(&res, KIND, EMPTY_FLAGS, &dict, &edits)?.file)
}

/// Gives the model `res` a dictionary with `textures` and stores its address at `at`.
pub fn add_embedded(res: &Resource, flags: u32, at: u64, textures: &[Texture]) -> Result<Vec<u8>, ResourceError> {
    if res.u32(at)? != 0 || textures.is_empty() {
        return Err(bad("the model has a texture dictionary already"));
    }
    let edits: Vec<Edit> = textures.iter().cloned().map(Edit::Set).collect();
    check_edits(&edits)?;
    let mut sorted: Vec<&Texture> = textures.iter().collect();
    sorted.sort_by_key(|t| name_hash(&t.name));
    let count = u16::try_from(sorted.len()).map_err(|_| bad("too many textures"))?;

    let mut out = Rsc5Editor::new(res, flags)?;
    let hashes = out.add_system(sorted.iter().flat_map(|t| name_hash(&t.name).to_le_bytes()).collect());
    let list = out.add_system(vec![0; sorted.len() * 4]);
    for (i, t) in sorted.into_iter().enumerate() {
        let texture = add_texture(&mut out, t)?;
        out.point(At::In(list, i * 4), texture);
    }
    let mut root = vec![0; 0x20];
    put_u32(&mut root, 0x00, DICTIONARY_CLASS);
    put_u32(&mut root, 0x0C, 1);
    for counts in [0x14, 0x1C] {
        put_u16(&mut root, counts, count);
        put_u16(&mut root, counts + 2, count);
    }
    let root = out.add_system(root);
    out.point(At::In(root, 0x10), hashes);
    out.point(At::In(root, 0x18), list);
    out.point(At::Kept(at), root);
    out.build()
}

pub(super) fn add_texture(out: &mut Rsc5Editor, tex: &Texture) -> Result<Block, ResourceError> {
    let size = tex.expected_size().ok_or_else(|| bad(format!("{}: unsupported format", tex.name)))?;
    let mut t = vec![0; Layout::Gta4.texture_size()];
    put_u32(&mut t, 0x00, TEXTURE_CLASS);
    put_u16(&mut t, 0x0A, 1);
    for scale in [0x28, 0x2C, 0x30] {
        t[scale..scale + 4].copy_from_slice(&1.0f32.to_le_bytes());
    }
    put_shape(&mut t, tex);
    let t = out.add_system(t);
    let name = out.add_system(stored_name(&tex.name));
    out.point(At::In(t, 0x14), name);
    let data = out.add_graphics(tex.data[..size].to_vec());
    out.point(At::In(t, 0x48), data);
    Ok(t)
}
