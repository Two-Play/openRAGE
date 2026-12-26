//! Parts the viewer, and so a glTF export, shows with a file though they are of others: a streamed ped's fragment
//! holds only a stand-in, its body is in dictionaries. They must not end up in the file.

use anyhow::{Result, bail};
use rage_resource::Resource;

use super::{Replacement, ext_of};
use crate::models::{self, LoadedModel};
use crate::obj::{ObjMesh, find_name, without_triangles};

/// Takes the parts of other files out of `levels`; an error if nothing is left.
pub(super) fn leave_out(
    levels: &mut [Vec<ObjMesh>],
    model: &LoadedModel,
    original: &Resource,
    vpath: &str,
    out: &mut Replacement,
) -> Result<()> {
    let name = vpath.rsplit('/').next().unwrap_or(vpath).to_ascii_lowercase();
    let stem = name.rsplit_once('.').map_or(name.as_str(), |(stem, _)| stem);
    let Ok((own, parts)) = models::own_parts(original, stem, &ext_of(vpath)) else { return Ok(()) };
    let own: Vec<String> = own.into_iter().map(|(n, _)| n).chain(parts.into_iter().map(|p| p.name)).collect();
    let guests: Vec<String> =
        model.drawables.iter().map(|(n, _)| n.clone()).filter(|n| find_name(&own, n).is_none()).collect();
    let left_out = without_guests(levels, &guests);
    if left_out.is_empty() {
        return Ok(());
    }
    let what = format!("{} of other files, which are only shown with {name}", left_out.join(", "));
    if levels.iter().flatten().all(|m| m.indices.is_empty()) {
        bail!("the model has only the parts {what}: replace those files, or export {name} as OBJ");
    }
    out.warnings.push(format!("left out: the parts {what}"));
    Ok(())
}

/// The names of the parts that were taken out.
fn without_guests(levels: &mut [Vec<ObjMesh>], guests: &[String]) -> Vec<String> {
    let mut left_out: Vec<String> = Vec::new();
    for mesh in levels.iter_mut().flatten() {
        let guest: Vec<bool> = mesh.part_names.iter().map(|p| find_name(guests, p).is_some()).collect();
        let is_out = |part: u16| guest.get(usize::from(part)).copied().unwrap_or(false);
        let mut found: Vec<u16> = mesh.parts.iter().copied().filter(|&p| is_out(p)).collect();
        found.dedup();
        for part in &found {
            let name = &mesh.part_names[usize::from(*part)];
            if !left_out.contains(name) {
                left_out.push(name.clone());
            }
        }
        if !found.is_empty() {
            *mesh = without_triangles(std::mem::take(mesh), is_out);
        }
    }
    levels.iter_mut().for_each(|l| l.retain(|m| !m.indices.is_empty()));
    left_out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_of_other_files_are_taken_out() {
        let triangle = |parts: [u16; 6]| ObjMesh {
            positions: vec![[0.0; 3]; 6],
            indices: (0..6).collect(),
            part_names: vec!["body".into(), "head_000_r".into()],
            parts: parts.to_vec(),
            ..Default::default()
        };
        let guests = ["head_000_r".to_owned()];
        let mut levels = [vec![triangle([0, 0, 0, 1, 1, 1]), triangle([1; 6])]];
        assert_eq!(without_guests(&mut levels, &guests), guests);
        assert_eq!(levels[0].len(), 1);
        assert_eq!(levels[0][0].indices.len(), 3);
        assert!(without_guests(&mut levels, &guests).is_empty());
    }
}
