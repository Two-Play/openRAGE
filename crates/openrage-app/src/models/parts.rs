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
    let ped = is_ped_dictionary(&names);
    let layout = if ped { vec![math::IDENTITY; drawables.len()] } else { grid_layout(drawables) };
    let mut shown = default_visibility(&names);
    if ped {
        show_a_whole_head(drawables, &mut shown);
        hide_what_lies_apart(drawables, &mut shown);
    }
    shown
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

/// Drawables with fewer triangles stand for nothing (one or two, wherever they are).
const NOTHING: usize = 4;

/// A few peds have nothing for their first head (Johnny Klebitz): the first real one is shown.
fn show_a_whole_head(drawables: &[(String, Drawable)], shown: &mut [bool]) {
    let is_head = |i: &usize| drawables[*i].0.starts_with("head_");
    let is_real = |i: &usize| drawables[*i].1.triangle_count() >= NOTHING;
    let Some(first) = (0..drawables.len()).find(|i| is_head(i) && shown[*i]).filter(|i| !is_real(i)) else { return };
    let real = (0..drawables.len()).filter(|i| is_head(i) && is_real(i)).min_by_key(|i| &drawables[*i].0);
    if let Some(real) = real {
        (shown[first], shown[real]) = (false, true);
    }
}

type Box3 = [[f32; 3]; 2];

fn box_of(drawable: &Drawable) -> Option<Box3> {
    let points = drawable.meshes.iter().flat_map(|m| &m.positions);
    points.fold(None, |b: Option<Box3>, p| Some(b.map_or([*p; 2], |b| joined(b, [*p; 2]))))
}

fn joined([lo, hi]: Box3, [lo2, hi2]: Box3) -> Box3 {
    [std::array::from_fn(|k| lo[k].min(lo2[k])), std::array::from_fn(|k| hi[k].max(hi2[k]))]
}

/// How far apart two boxes lie along the axis where they do most.
fn gap([lo, hi]: Box3, [lo2, hi2]: Box3) -> f32 {
    (0..3).map(|k| (lo[k] - hi2[k]).max(lo2[k] - hi[k])).fold(0.0, f32::max)
}

/// Components that lie farther from the ped's body than this (metres) are put away.
const APART: f32 = 0.5;

/// Some peds keep a component they do not wear metres above their head (a moustache, a scrap of hair).
fn hide_what_lies_apart(drawables: &[(String, Drawable)], shown: &mut [bool]) {
    let is_body = |n: &str| ["head_", "uppr_", "lowr_", "feet_"].iter().any(|c| n.starts_with(c));
    let boxes: Vec<Option<Box3>> = drawables.iter().map(|(_, d)| box_of(d)).collect();
    let bodies = (0..drawables.len()).filter(|i| shown[*i] && is_body(&drawables[*i].0)).filter_map(|i| boxes[i]);
    let Some(body) = bodies.reduce(joined) else { return };
    for (i, shown) in shown.iter_mut().enumerate() {
        *shown &= is_body(&drawables[i].0) || boxes[i].is_none_or(|b| gap(b, body) <= APART);
    }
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
pub(crate) fn hashed_label(hash: u32, stem: &str, index: usize) -> String {
    if hash == 0 {
        return format!("{stem}#{index}");
    }
    let label = rage_formats::names::value(hash);
    if label.starts_with("hash_") { format!("{stem}#{hash:08x}") } else { label }
}
