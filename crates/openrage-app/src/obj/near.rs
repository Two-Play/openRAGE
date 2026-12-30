//! What the original has at the vertex nearest to a new one.

use std::collections::HashMap;

/// Values at points, found by place.
#[derive(Debug, Clone)]
pub(super) struct Near<T> {
    points: Vec<[f32; 3]>,
    values: Vec<T>,
    min: [f32; 3],
    cell: f32,
    cells: HashMap<[i32; 3], Vec<u32>>,
}

impl<T: Copy> Near<T> {
    /// `None` without a point; those that are no numbers are left out.
    pub(super) fn new(found: impl IntoIterator<Item = ([f32; 3], T)>) -> Option<Self> {
        let finite = |(p, _): &([f32; 3], T)| p.iter().all(|v| v.is_finite());
        let (points, values): (Vec<[f32; 3]>, Vec<T>) = found.into_iter().filter(finite).unzip();
        if points.is_empty() {
            return None;
        }
        let (mut min, mut max) = ([f32::MAX; 3], [f32::MIN; 3]);
        for p in &points {
            for k in 0..3 {
                min[k] = min[k].min(p[k]);
                max[k] = max[k].max(p[k]);
            }
        }
        // About four points per cell.
        let volume = (0..3).map(|k| (max[k] - min[k]).max(1e-3)).product::<f32>();
        let cell = (volume / points.len() as f32 * 4.0).cbrt().max(1e-3);
        let mut cells: HashMap<[i32; 3], Vec<u32>> = HashMap::new();
        let mut w = Self { points, values, min, cell, cells: HashMap::new() };
        for (i, p) in w.points.iter().enumerate() {
            cells.entry(w.cell_of(*p)).or_default().push(i as u32);
        }
        w.cells = cells;
        Some(w)
    }

    /// The values of every point at `p` (cloth over a body has several there), up to what an export rounds.
    pub(super) fn at(&self, p: [f32; 3]) -> impl Iterator<Item = T> {
        const NEAR: f32 = 1e-4;
        let (low, high) = (self.cell_of(p.map(|v| v - NEAR)), self.cell_of(p.map(|v| v + NEAR)));
        let cells = (low[0]..=high[0])
            .flat_map(move |x| (low[1]..=high[1]).flat_map(move |y| (low[2]..=high[2]).map(move |z| [x, y, z])));
        let near = move |i: &u32| (0..3).all(|k| (self.points[*i as usize][k] - p[k]).abs() <= NEAR);
        cells
            .flat_map(|c| self.cells.get(&c).into_iter().flatten().copied())
            .filter(near)
            .map(|i| self.values[i as usize])
    }

    fn cell_of(&self, p: [f32; 3]) -> [i32; 3] {
        std::array::from_fn(|k| ((p[k] - self.min[k]) / self.cell).floor().clamp(-1e6, 1e6) as i32)
    }

    /// The value of the point nearest to `p`.
    pub(super) fn nearest(&self, p: [f32; 3]) -> T {
        let c = self.cell_of(p);
        let (mut best, mut best_d) = (0usize, f32::MAX);
        let d2 = |q: [f32; 3]| (0..3).map(|k| (q[k] - p[k]) * (q[k] - p[k])).sum::<f32>();
        // Rings of cells around p until no closer point can be in the next one.
        for r in 0..=8i32 {
            for x in -r..=r {
                for y in -r..=r {
                    for z in -r..=r {
                        if x.abs().max(y.abs()).max(z.abs()) != r {
                            continue;
                        }
                        if let Some(list) = self.cells.get(&[c[0] + x, c[1] + y, c[2] + z]) {
                            for &i in list {
                                let d = d2(self.points[i as usize]);
                                if d < best_d {
                                    (best, best_d) = (i as usize, d);
                                }
                            }
                        }
                    }
                }
            }
            let reach = r as f32 * self.cell;
            if best_d < f32::MAX && best_d <= reach * reach {
                break;
            }
        }
        // Far from the original mesh: search everything.
        let reach = 8.0 * self.cell;
        if best_d > reach * reach {
            for (i, q) in self.points.iter().enumerate() {
                let d = d2(*q);
                if d < best_d {
                    (best, best_d) = (i, d);
                }
            }
        }
        self.values[best]
    }
}
