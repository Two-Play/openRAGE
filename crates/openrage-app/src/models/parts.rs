//! Parts and names that several model loaders make the same way.

use rage_formats::drawable::Drawable;
use rage_formats::math::{self, Mat4};

use super::{Part, default_visibility, grid_layout, is_ped_dictionary, ped_group};

/// One part per drawable, in order, without a group or bone: at `layout[i]`,
/// shown when `i < shown`.
pub(super) fn plain_parts(drawables: &[(String, Drawable)], layout: &[Mat4], shown: usize) -> Vec<Part> {
    drawables
        .iter()
        .enumerate()
        .map(|(i, (n, _))| Part {
            name: n.clone(),
            group: String::new(),
            drawable: i,
            transform: layout[i],
            visible: i < shown,
            bone: None,
        })
        .collect()
}

/// The parts of a drawable dictionary: peds are assembled in place, other
/// dictionaries are laid out in a grid.
pub(super) fn dictionary_parts(drawables: &[(String, Drawable)]) -> Vec<Part> {
    let names: Vec<String> = drawables.iter().map(|(n, _)| n.clone()).collect();
    let layout = if is_ped_dictionary(&names) { vec![math::IDENTITY; drawables.len()] } else { grid_layout(drawables) };
    default_visibility(&names)
        .into_iter()
        .enumerate()
        .map(|(i, visible)| Part {
            name: names[i].clone(),
            group: ped_group(&names[i]),
            drawable: i,
            transform: layout[i],
            visible,
            bone: None,
        })
        .collect()
}

/// Adds a ped component (`stem`, its drawable) as a shown part in place.
pub(super) fn push_component(
    drawables: &mut Vec<(String, Drawable)>,
    parts: &mut Vec<Part>,
    stem: String,
    d: Drawable,
) {
    parts.push(Part {
        name: stem.clone(),
        group: ped_group(&stem),
        drawable: drawables.len(),
        transform: math::IDENTITY,
        visible: true,
        bone: None,
    });
    drawables.push((stem, d));
}

/// The name of a dictionary entry by its hash, `<stem>#<hash>` when that has no
/// known name (the map finds it by that), `<stem>#<index>` when the hash is 0.
pub(super) fn hashed_label(hash: u32, stem: &str, index: usize) -> String {
    if hash == 0 {
        return format!("{stem}#{index}");
    }
    let label = rage_formats::names::value(hash);
    if label.starts_with("hash_") { format!("{stem}#{hash:08x}") } else { label }
}
