//! Which vertices of the template a new mesh still has.

use std::collections::HashMap;

use super::{FORMAT_FLOAT2, FORMAT_FLOAT3, NewMesh, Slot};

/// How far a vertex may be from the template's to be the same one: text files round.
const STEP: f32 = 1e-4;
/// The same for its texture coordinates.
const UV_STEP: f32 = 1e-3;

/// The template's vertices by where they are. Several can be at one place (a seam): then the texture
/// coordinates and, among those that agree, the order in the file decide.
pub(super) struct SameVertices {
    cells: HashMap<[i64; 3], Vec<usize>>,
    positions: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
}

fn floats<const N: usize>(slots: &[Slot], slot: usize, format: u8) -> Vec<[f32; N]> {
    let Some(s) = slots.iter().find(|s| s.slot == slot && s.format == format) else { return Vec::new() };
    let value = |v: &[u8], k: usize| f32::from_le_bytes(v[k * 4..k * 4 + 4].try_into().unwrap_or_default());
    s.stream.chunks_exact(N * 4).map(|v| std::array::from_fn(|k| value(v, k))).collect()
}

fn cell(p: [f32; 3]) -> [i64; 3] {
    p.map(|v| (v / STEP).round() as i64)
}

fn close<const N: usize>(a: [f32; N], b: [f32; N], step: f32) -> bool {
    (0..N).all(|k| (a[k] - b[k]).abs() <= step)
}

impl SameVertices {
    pub(super) fn new(slots: &[Slot]) -> Self {
        let positions = floats::<3>(slots, 0, FORMAT_FLOAT3);
        let mut cells: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
        for (i, p) in positions.iter().enumerate() {
            cells.entry(cell(*p)).or_default().push(i);
        }
        Self { cells, positions, uvs: floats::<2>(slots, 28, FORMAT_FLOAT2) }
    }

    /// The template's vertex that vertex `i` of `mesh` is.
    pub(super) fn of(&self, mesh: &NewMesh, i: usize) -> Option<usize> {
        let p = mesh.positions[i];
        let centre = cell(p);
        let around = (-1..=1).flat_map(|x| (-1..=1).flat_map(move |y| (-1..=1).map(move |z| [x, y, z])));
        let fits = |&k: &usize| {
            let same_uv = match (mesh.uvs.get(i), self.uvs.get(k)) {
                (Some(new), Some(old)) => close(*new, *old, UV_STEP),
                _ => true,
            };
            close(p, self.positions[k], STEP) && same_uv
        };
        // The cell itself first: most vertices are exactly there.
        let near = std::iter::once([0; 3]).chain(around);
        near.filter_map(|d| self.cells.get(&[0, 1, 2].map(|k| centre[k] + d[k])))
            .find_map(|list| list.iter().copied().find(fits))
    }
}
