//! What some of GTA IV's peds need to look right: a picture for another skin
//! than the one in their dictionary, and copies of body parts left out.

use rage_formats::drawable::Drawable;
use rage_formats::ytd::TextureDictionary;

use super::Part;

/// What the names of a ped's body parts start with; the others are worn or carried.
pub(super) const BODY: [&str; 6] = ["head_", "hair_", "uppr_", "lowr_", "hand_", "feet_"];

/// A diffuse picture's name without the skin it is for: `head_diff_000_a_` of `head_diff_000_a_uni`.
fn without_skin(name: &str) -> Option<&str> {
    let at = name.rfind('_')? + 1;
    name[..at].to_ascii_lowercase().contains("_diff_").then_some(&name[..at])
}

/// Shaders whose picture is missing take the same one for another skin (`cs_marta` names
/// `head_diff_000_a_uni`, her dictionary has `head_diff_000_a_bla`).
pub(super) fn take_other_skins(drawables: &mut [(String, Drawable)], external: &[(String, TextureDictionary)]) {
    for (_, d) in drawables {
        let own = d.textures.iter().chain(external.iter().map(|(_, t)| t));
        let there: Vec<&str> = own.flat_map(|t| &t.textures).map(|t| t.name.as_str()).collect();
        let mut found: Vec<(String, String)> = Vec::new();
        for name in d.shaders.iter().filter_map(|s| s.base_texture()) {
            if there.iter().any(|t| t.eq_ignore_ascii_case(name)) {
                continue;
            }
            let same_but_skin = |t: &&&str| match (without_skin(t), without_skin(name)) {
                (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
                _ => false,
            };
            if let Some(other) = there.iter().filter(same_but_skin).min_by_key(|t| t.to_ascii_lowercase()) {
                found.push((name.to_owned(), (*other).to_owned()));
            }
        }
        for s in &mut d.shaders {
            for name in s.samplers.iter_mut().map(|(_, n)| n).chain(&mut s.textures) {
                if let Some((_, other)) = found.iter().find(|(missing, _)| missing == name) {
                    name.clone_from(other);
                }
            }
        }
    }
}

/// Whether `b` is `a`, vertex for vertex, perhaps at another place.
fn same_shape(a: &[[f32; 3]], b: &[[f32; 3]]) -> bool {
    const CLOSE: f32 = 0.001;
    let shift = |(p, q): (&[f32; 3], &[f32; 3])| [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
    let mut shifts = a.iter().zip(b).map(shift);
    let Some(first) = shifts.next() else { return false };
    a.len() == b.len() && shifts.all(|s| (0..3).all(|k| (s[k] - first[k]).abs() < CLOSE))
}

/// Hides a piece without a known name (`m_y_genstreet_20#81e2e57d`, a second pair of legs behind the ped) that
/// is a copy of a shown body part.
pub(super) fn hide_copies(drawables: &[(String, Drawable)], parts: &mut [Part]) {
    let shape = |p: &Part| -> Vec<[f32; 3]> {
        drawables[p.drawable].1.meshes.iter().flat_map(|m| m.positions.iter().copied()).collect()
    };
    let (unnamed, body): (Vec<usize>, Vec<usize>) =
        (0..parts.len()).filter(|&i| parts[i].visible).partition(|&i| parts[i].name.contains('#'));
    if unnamed.is_empty() {
        return;
    }
    let is_body = |i: &usize| BODY.iter().any(|kind| parts[*i].name.starts_with(kind));
    let body: Vec<_> = body.into_iter().filter(is_body).map(|i| shape(&parts[i])).collect();
    for i in unnamed {
        let copy = shape(&parts[i]);
        parts[i].visible = !body.iter().any(|part| same_shape(part, &copy));
    }
}
