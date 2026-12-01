//! The loop filter of Bink 2 frames: smoothing flat intra blocks and
//! filtering the edges between blocks.

use super::*;

/// The loop filter. Its result is shown and predicted from.
pub(super) struct Filter<'a> {
    pub(super) flags: u32,
    /// Rows and columns of edges to leave alone.
    pub(super) edges: &'a [Vec<bool>; 2],
    pub(super) mvs: &'a [Mv],
    pub(super) mv_stride: usize,
}

impl Filter<'_> {
    pub(super) fn plane(&self, plane: &mut Plane, blocks: &Blocks, comp: usize) {
        let threshold = (self.flags & 0xFF) as i32 * 8;
        let stride = plane.stride;
        for (i, &info) in blocks.info.iter().enumerate() {
            if info & 0xE000 == 0xE000 {
                let (bx, by) = (i % blocks.stride, i / blocks.stride);
                smooth_block(&mut plane.data[by * 8 * stride + bx * 8..], stride, blocks, bx, by, threshold);
            }
        }
        // Flat alpha blocks are smoothed, but alpha edges not filtered.
        if comp < 3 {
            if self.flags & NO_COLUMN_EDGES == 0 {
                self.block_edges(plane, blocks, comp, true);
            }
            if self.flags & NO_ROW_EDGES == 0 {
                self.block_edges(plane, blocks, comp, false);
            }
        }
    }

    fn block_edges(&self, plane: &mut Plane, blocks: &Blocks, comp: usize, vertical: bool) {
        let s = shift(comp);
        let rows = blocks.info.len() / blocks.stride;
        let (dx, dy) = (usize::from(vertical), usize::from(!vertical));
        for by in dy..rows {
            for bx in dx..blocks.stride {
                if self.edge_skipped(&Edge { s, comp, vertical, bx, by, rows }) {
                    continue;
                }
                let Some((sa, sb)) = self.edge_strengths(blocks, s, (bx - dx, by - dy), (bx, by)) else { continue };
                let at = by * 8 * plane.stride + bx * 8;
                let (step, next) = if vertical { (1, plane.stride) } else { (plane.stride, 1) };
                filter_edge!(plane.data, at, step, next, sa, sb, clip);
            }
        }
    }

    /// Whether an edge is one to leave alone.
    fn edge_skipped(&self, edge: &Edge) -> bool {
        let &Edge { s, comp, vertical, bx, by, rows } = edge;
        let off = |list: &[bool], i: usize| list.get(i).copied().unwrap_or(true);
        if vertical {
            off(&self.edges[1], (bx << s) - 1)
        } else if comp == 0 && by == rows - 1 {
            // The flag of the last luma row does not apply.
            by > self.edges[0].len()
        } else {
            off(&self.edges[0], (by << s) - 1)
        }
    }

    /// The filter strengths on both sides of the edge between blocks `a`
    /// and `b`; `None` when it is not filtered.
    fn edge_strengths(&self, blocks: &Blocks, s: usize, a: (usize, usize), b: (usize, usize)) -> Option<(u16, u16)> {
        let (ia, ib) = (blocks.info[a.1 * blocks.stride + a.0], blocks.info[b.1 * blocks.stride + b.0]);
        let (mut sa, mut sb) = (edge_strength(ia), edge_strength(ib));
        if (ia | ib) & 0x8000 == 0 && self.motion_differs(s, a, b) {
            (sa, sb) = (2, 2);
        }
        (!(sa == sb && (sa == 0 || sa == 3))).then_some((sa, sb))
    }

    /// Whether the motion vectors of two inter blocks differ by two or more.
    fn motion_differs(&self, s: usize, (ax, ay): (usize, usize), (bx, by): (usize, usize)) -> bool {
        let mv = |x: usize, y: usize| self.mvs[((y << s) >> 1) * self.mv_stride + ((x << s) >> 1)];
        let (va, vb) = (mv(ax, ay), mv(bx, by));
        (va[0] - vb[0]).abs() >= 2 || (va[1] - vb[1]).abs() >= 2
    }
}

/// The edge in front of block (`bx`, `by`) of component `comp` (its size shifted by `s`), in a plane of
/// `rows` rows of blocks.
struct Edge {
    s: usize,
    comp: usize,
    vertical: bool,
    bx: usize,
    by: usize,
    rows: usize,
}

/// The filter strength of a block's side of an edge: intra blocks have one.
fn edge_strength(info: u16) -> u16 {
    if info & 0x8000 != 0 { (info >> 13) & 3 } else { 0 }
}

fn smooth_weight(d: i32, i: usize) -> i32 {
    match i {
        0 => (d * 26624) >> 16,
        1 => (d * 18432) >> 16,
        2 => (d * 12288) >> 16,
        3 => (d * 7168) >> 16,
        4 => d >> 4,
        5 => d >> 5,
        6 => d >> 7,
        _ => 0,
    }
}

/// Replaces an intra block without AC coefficients by a smooth surface
/// through the DCs of its neighbours that are similar flat intra blocks.
fn smooth_block(dst: &mut [u8], stride: usize, blocks: &Blocks, bx: usize, by: usize, threshold: i32) {
    let (bw, bh) = (blocks.stride, blocks.info.len() / blocks.stride);
    let center = blocks.info[by * bw + bx];
    let dc = |info: u16| i32::from(info & 0x1FFF);
    let mut g = [[None; 3]; 3];
    for (dy, row) in g.iter_mut().enumerate() {
        for (dx, g) in row.iter_mut().enumerate() {
            let (x, y) = ((bx + dx).wrapping_sub(1), (by + dy).wrapping_sub(1));
            if x < bw && y < bh {
                let n = blocks.info[y * bw + x];
                if i32::from(n.wrapping_sub(center) as i16).abs() < threshold {
                    *g = Some(dc(n));
                }
            }
        }
    }
    let c = dc(center);
    let (left, right) = (g[1][0].unwrap_or(c), g[1][2].unwrap_or(c));
    let g = [0, 1, 2].map(|r| [g[r][0].unwrap_or(left), g[r][1].unwrap_or(c), g[r][2].unwrap_or(right)]);
    let g = [g[0], [left, c, right], g[2]];
    let h = g.map(|g| -> [i32; 8] {
        std::array::from_fn(|i| g[1] + 4 + smooth_weight(g[0] - g[1], i) + smooth_weight(g[2] - g[1], 7 - i))
    });
    for (j, row) in dst.chunks_mut(stride).take(8).enumerate() {
        for (i, d) in row[..8].iter_mut().enumerate() {
            let mid = h[1][i];
            let v = mid + smooth_weight(h[0][i] - mid, j) + smooth_weight(h[2][i] - mid, 7 - j);
            *d = clip(v >> 3);
        }
    }
}
