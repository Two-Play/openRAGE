//! GTA VI: the colours of props and buildings whose pictures are only shades.
//!
//! Such a model carries its palettes ([`TintPalette`]). The blue of a vertex's shading is the
//! number of its slot; which row counts, a map says for each object (`tintValue`), and the first
//! does where nothing says so.

use std::collections::{BTreeMap, HashMap, HashSet};

use std::sync::RwLock;

use rage_core::hash::joaat;
use rage_formats::drawable::{Drawable, Mesh, Tint, TintPalette, param};

use super::surfaces::with_triangles;

/// The palette a shader names, by its number.
fn palette_of(drawable: &Drawable, shader: u16) -> Option<usize> {
    let name = drawable.shaders.get(usize::from(shader))?.sampler(param::TINT_PALETTE_TEX)?;
    drawable.palettes.iter().position(|p| p.name == name)
}

/// The slots of a mesh with their triangles; none when its vertices do not say.
fn by_slot(mesh: &Mesh) -> BTreeMap<u8, Vec<u32>> {
    let mut slots: BTreeMap<u8, Vec<u32>> = BTreeMap::new();
    let count = mesh.positions.len();
    if mesh.shading.len() == count && mesh.indices.iter().all(|i| (*i as usize) < count) {
        for triangle in mesh.indices.chunks(3) {
            slots.entry(mesh.shading[triangle[0] as usize][2]).or_default().extend_from_slice(triangle);
        }
    }
    slots
}

/// Gives each slot of a palette a shader of its own in the colour of the first row, and splits
/// the meshes that mix slots.
pub(crate) fn split(mut drawable: Drawable) -> Drawable {
    if drawable.palettes.is_empty() {
        return drawable;
    }
    let mut own: HashMap<(u16, u8), u16> = HashMap::new();
    let mut meshes = Vec::with_capacity(drawable.meshes.len());
    for mesh in std::mem::take(&mut drawable.meshes) {
        let slots = palette_of(&drawable, mesh.shader).map(|p| (p, by_slot(&mesh)));
        let Some((palette, slots)) = slots.filter(|(_, slots)| !slots.is_empty()) else {
            meshes.push(mesh);
            continue;
        };
        for (slot, triangles) in &slots {
            let shader = *own.entry((mesh.shader, *slot)).or_insert_with(|| {
                let mut shader = drawable.shaders[usize::from(mesh.shader)].clone();
                let colour = drawable.palettes[palette].colour(0, *slot);
                shader.tint = Some(Tint { palette, slot: *slot, colour: colour.unwrap_or(WHITE) });
                drawable.shaders.push(shader);
                (drawable.shaders.len() - 1) as u16
            });
            let mut part = if slots.len() == 1 { mesh.clone() } else { with_triangles(&mesh, triangles) };
            part.shader = shader;
            meshes.push(part);
        }
    }
    drawable.meshes = meshes;
    drop_unused(&mut drawable, own.keys().map(|(shader, _)| *shader).collect());
    drawable
}

/// A slot without a colour leaves the picture as it is.
const WHITE: [u8; 3] = [255; 3];

/// Takes away those of the `replaced` shaders no mesh uses any more, so exports carry no unused materials.
fn drop_unused(drawable: &mut Drawable, replaced: Vec<u16>) {
    let used = |i: u16| !replaced.contains(&i) || drawable.meshes.iter().any(|m| m.shader == i);
    let kept: Vec<bool> = (0..drawable.shaders.len()).map(|i| used(i as u16)).collect();
    let place = |shader: u16| kept[..usize::from(shader).min(kept.len())].iter().filter(|k| **k).count() as u16;
    drawable.meshes.iter_mut().for_each(|m| m.shader = place(m.shader));
    let mut kept = kept.iter();
    drawable.shaders.retain(|_| kept.next().copied().unwrap_or(true));
}

/// Shows row `row` of the palettes.
pub(crate) fn show(drawable: &mut Drawable, row: usize) {
    for tint in drawable.shaders.iter_mut().filter_map(|s| s.tint.as_mut()) {
        let colour = drawable.palettes.get(tint.palette).and_then(|p| p.colour(row, tint.slot));
        tint.colour = colour.unwrap_or(WHITE);
    }
}

/// The models a map shows in another row than the first, by their [`key`].
static KEYS: RwLock<BTreeMap<u32, (u32, u16)>> = RwLock::new(BTreeMap::new());

/// One number for a model (the hash of its name) in the colours of a row: a map draws and loads
/// each on its own. In the first row it is the model's.
pub(crate) fn key(model: u32, row: u16) -> u32 {
    if row == 0 {
        return model;
    }
    let key = joaat(&format!("{model:08x}+{row}"));
    let known = KEYS.read().unwrap_or_else(|e| e.into_inner()).contains_key(&key);
    if !known {
        KEYS.write().unwrap_or_else(|e| e.into_inner()).insert(key, (model, row));
    }
    key
}

/// The model and the row of a [`key`].
pub(crate) fn of(key: u32) -> (u32, u16) {
    KEYS.read().unwrap_or_else(|e| e.into_inner()).get(&key).copied().unwrap_or((key, 0))
}

/// The rows to choose from, each look once.
pub(crate) fn rows(drawables: &[(String, Drawable)]) -> Vec<usize> {
    let used: Vec<(&TintPalette, u8)> = drawables
        .iter()
        .flat_map(|(_, d)| d.shaders.iter().filter_map(|s| s.tint).map(|t| (d.palettes.get(t.palette), t.slot)))
        .filter_map(|(palette, slot)| Some((palette?, slot)))
        .collect();
    let most = used.iter().map(|(palette, _)| palette.rows()).max().unwrap_or(0);
    let mut seen = HashSet::new();
    (0..most)
        .filter(|row| {
            let look: Vec<_> = used.iter().map(|(palette, slot)| palette.colour(*row, *slot)).collect();
            // Rows nobody filled have no colour at all.
            look.iter().any(Option::is_some) && seen.insert(look)
        })
        .collect()
}

#[cfg(test)]
mod tests;
