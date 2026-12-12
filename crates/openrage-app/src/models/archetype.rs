//! Textures a GTA V model finds through its archetype: the `.ytyp` next to
//! it names the texture dictionary of each model, which often is not named
//! like the model (the yacht's light rigs `apa_mp_apa_y1_l1a` … take theirs
//! from `apa_mp_apa_yacht_light.ytd`).

use std::path::Path;
use std::sync::Arc;

use rage_core::hash::joaat;
use rage_crypto::GtaVKeys;
use rage_rpf::vfs::Node;
use rage_rpf::{EntryId, Rpf7};

use super::LoadedModel;

/// Adds to `model` (from file `vpath`) the dictionary its archetype names,
/// when it still lacks textures and that lies in the same folder. For a
/// model shown on its own: map scenes give theirs the archetypes' dictionaries.
pub fn add_folder_dictionary(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, vpath: &str, model: &mut LoadedModel) {
    if !model.lacks_textures() {
        return;
    }
    let Ok((Node::ArchiveFile(rpf, id), _)) = rage_mods::resolve(game_dir, vpath, keys) else { return };
    let dir = rpf.entry(id).parent.unwrap_or(Rpf7::ROOT);
    let name = rpf.entry(id).name.clone();
    let stem = name.split('.').next().unwrap_or(&name);
    let Some(wanted) = dictionary_of(&rpf, dir, stem) else { return };
    for id in rpf.children(dir) {
        let file = rpf.entry(id).name.clone();
        let Some(ytd_stem) = file.strip_suffix(".ytd") else { continue };
        let base = ytd_stem.strip_suffix("+hi").unwrap_or(ytd_stem);
        if joaat(&base.to_ascii_lowercase()) != wanted
            || model.external.iter().any(|(n, _)| n.eq_ignore_ascii_case(&file))
        {
            continue;
        }
        if let Some(dict) = rpf.read_resource(id).ok().and_then(|r| rage_formats::ytd::parse(&r).ok()) {
            model.add_textures(file, dict);
        }
    }
}

/// The hash of the texture dictionary that a `.ytyp` in `dir` gives model `stem`.
fn dictionary_of(rpf: &Rpf7, dir: EntryId, stem: &str) -> Option<u32> {
    rpf.children(dir).filter(|&id| rpf.entry(id).name.to_ascii_lowercase().ends_with(".ytyp")).find_map(|id| {
        let xml = crate::metadata::from_bytes(&rpf.read(id).ok()?).ok()?.text;
        crate::assets::props::texture_dictionary(&xml, stem)
    })
}
