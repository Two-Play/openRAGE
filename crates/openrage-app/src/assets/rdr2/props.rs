//! Props of Red Dead Redemption 2: the models of the prop archives with their archetypes, laid out as in GTA V.

use std::path::Path;

use super::super::Asset;
use super::super::props::{Found, PROPS_RDR2, model_file, parse_ytyp};
use super::{File, files};

/// Archives with nothing the player sees: samples of the materials, boxes that measure the size of doors and cover,
/// trials.
const HELPERS: [&str; 3] = ["/props/assetviewer/", "/p_standards.rpf/", "/s_prop_tests.rpf/"];
/// Among what can be picked up lie blocks as large as the things (`cyl_d12h6_7y`). The things start so.
const PICKUPS: &str = "/s_pickups.rpf/";
const THINGS: [&str; 5] = ["s_", "p_", "w_", "mp0", "prop_"];

pub(super) fn catalogue(game_dir: &Path) -> Vec<Asset> {
    let inside = |path: &str| path.contains(PROPS_RDR2);
    let wanted = |path: &str| {
        path.contains(PROPS_RDR2) && !is_helper(path) && (path.ends_with(".ytyp") || model_file(path).is_some())
    };
    let files = files::find(game_dir, &inside, &wanted);
    let mut found = Found::default();
    for (path, xml) in definitions(&files) {
        found.archetypes.extend(parse_ytyp(&xml).into_iter().map(|(hash, fields)| (hash, (path.clone(), fields))));
    }
    for file in &files {
        if let Some((stem, fragment)) = model_file(&file.path) {
            let entry = found.models.entry(stem).or_default();
            entry.0.push(file.path.clone());
            entry.1 = fragment;
        }
    }
    found.props()
}

/// The archetype files as XML, in the order the game reads them.
fn definitions(files: &[File]) -> Vec<(String, String)> {
    use rayon::prelude::*;
    let is_one = |file: &&File| file.path.to_ascii_lowercase().ends_with(".ytyp");
    files.par_iter().filter(is_one).filter_map(|file| Some((file.path.clone(), file.xml()?))).collect()
}

/// Whether the model at this lower-case path is there for those who make the game, or stands in for another one: the
/// shapes things collide with, and what trains carry as seen from far away.
fn is_helper(path: &str) -> bool {
    let (folder, file) = path.rsplit_once('/').unwrap_or_default();
    let name = file.split('.').next().unwrap_or(file);
    HELPERS.iter().any(|archive| path.contains(archive))
        || name.starts_with("collision_")
        || name.starts_with("scripted")
        || name.contains("deleteme")
        || path.contains("/props/vehicle_props/") && name.ends_with("_low")
        || path.contains(PICKUPS) && !folder.ends_with("/hash") && !THINGS.iter().any(|start| name.starts_with(start))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers_are_no_props() {
        let is = |path: &str| is_helper(&format!("levels_3.rpf/levels/rdr3/props/{path}"));
        assert!(is("structure/p_standards.rpf/p_zz_h.ydr"));
        assert!(is("lev_des/s_pickups.rpf/cyl_d1h2z.ydr") && !is("lev_des/s_pickups.rpf/s_zzmap01x.ydr"));
        assert!(!is("lev_des/s_pickups.rpf/hash/00c0ffe1.ydr"));
        assert!(is("vehicle_props/zz.rpf/p_zzload_low.ydr") && !is("generic/zz.rpf/p_zzwall_low.ydr"));
        assert!(is("lev_des/zz.rpf/collision_zz.ydr") && !is("generic/zz.rpf/p_zzchair01x.yft"));
    }
}
