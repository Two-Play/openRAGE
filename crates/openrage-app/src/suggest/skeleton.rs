//! The skeleton of a model file, for [`super::skeleton_tags`].

use std::path::Path;
use std::sync::Arc;

use rage_crypto::GtaVKeys;
use rage_formats::drawable::{self, Drawable, Fragment, Skeleton};
use rage_resource::{Resource, ResourceError};
use rage_rpf::vfs::Node;

use super::model_stem;

/// A parser of one model format.
type Parser<T> = fn(&Resource) -> Result<T, ResourceError>;

/// The model parsers of one game.
struct Formats {
    fragment: Parser<Fragment>,
    drawable: Parser<Drawable>,
    dictionary: Parser<Vec<(u32, Drawable)>>,
}

const GTA5: Formats =
    Formats { fragment: drawable::parse_fragment, drawable: drawable::parse_ydr, dictionary: drawable::parse_ydd };

const RDR2: Formats = Formats {
    fragment: drawable::parse_fragment_rdr2,
    drawable: drawable::parse_ydr_rdr2,
    dictionary: drawable::parse_ydd_rdr2,
};

/// The skeleton of the model at `vpath` (GTA V or RDR2), if it has one.
pub(super) fn load(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, vpath: &str) -> Option<Skeleton> {
    let (node, _) = rage_mods::resolve(game_dir, vpath, keys).ok()?;
    match node {
        Node::Rpf8File(rpf, i) => rdr2_skeleton(&rpf, i),
        Node::ArchiveFile(rpf, id) => gta5_skeleton(&rpf, id, vpath),
        _ => None,
    }
}

/// The skeleton a model file holds, by its extension (`.yft`, `.ydr`, else a
/// drawable dictionary). A dictionary without one of its own takes `fallback`'s.
fn model_skeleton(
    lower: &str,
    res: &Resource,
    formats: &Formats,
    fallback: impl FnOnce() -> Option<Skeleton>,
) -> Option<Skeleton> {
    if lower.ends_with(".yft") {
        return (formats.fragment)(res).ok()?.drawable.skeleton;
    }
    if lower.ends_with(".ydr") {
        return (formats.drawable)(res).ok()?.skeleton;
    }
    let own = (formats.dictionary)(res).ok()?.into_iter().find_map(|(_, d)| d.skeleton);
    own.or_else(fallback)
}

/// The skeleton of a GTA V model; pedestrian drawable dictionaries take the
/// skeleton from the fragment next to them.
fn gta5_skeleton(rpf: &rage_rpf::Rpf7, id: rage_rpf::EntryId, vpath: &str) -> Option<Skeleton> {
    let res = rpf.read_resource(id).ok()?;
    model_skeleton(&vpath.to_ascii_lowercase(), &res, &GTA5, || {
        let dir = rpf.entry(id).parent.unwrap_or(rage_rpf::Rpf7::ROOT);
        let tid = rpf.find_child(dir, &format!("{}.yft", model_stem(vpath)))?;
        drawable::parse_fragment(&rpf.read_resource(tid).ok()?).ok()?.drawable.skeleton
    })
}

/// The skeleton of an RDR2 model: a fragment's, a drawable's, a drawable
/// dictionary's own or its ped's base skeleton, or a ped's (outfit file).
fn rdr2_skeleton(rpf: &rage_rpf::Rpf8, i: usize) -> Option<Skeleton> {
    let full = rpf.entry_name(i);
    let stem = model_stem(&full);
    if crate::models::is_rdr2_ped_file(&full, rpf.display_name()) {
        let game = crate::rdr2::game_folder(rpf.path())?;
        return crate::models::rdr2_ped_skeleton(&game, &crate::models::rdr2_ped_name(&game, &full, stem));
    }
    let res = rpf.read_resource(rpf.entries()?.get(i)?).ok()?;
    model_skeleton(&full.to_ascii_lowercase(), &res, &RDR2, || crate::models::rdr2_base_skeleton(rpf, &stem))
}
