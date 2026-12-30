//! How a texture's mip levels lie in its allocation: the GPU's tiles, the
//! shared tile of the small levels, and the slices of arrays and cube maps.

use super::{Descriptor, element_bytes, is_block_format};

/// Where each address bit inside a tile comes from, lowest bit first: `n`
/// is bit `n - 1` of x, `-n` bit `n - 1` of y, 0 a bit inside the element.
/// By the element size (1, 2, 4, 8, 16 bytes). These are the GPU's public
/// tile patterns (Mesa's addrlib: `GFX10_SW_4K_S_RBPLUS` and
/// `GFX10_SW_64K_D_RBPLUS`).
pub(super) const PATTERNS_4K: [[i8; 12]; 5] = [
    [1, 2, 3, 4, -1, -2, -3, -4, -5, 5, -6, 6],
    [0, 1, 2, 3, -1, -2, -3, 4, -4, 5, -5, 6],
    [0, 0, 1, 2, -1, -2, -3, 3, -4, 4, -5, 5],
    [0, 0, 0, 1, -1, -2, 2, 3, -3, 4, -4, 5],
    [0, 0, 0, 0, -1, -2, 1, 2, -3, 3, -4, 4],
];
const PATTERNS_64K: [[i8; 16]; 5] = [
    [1, 2, 3, -2, -1, -3, 4, -4, -5, 5, -6, 6, -7, 7, -8, 8],
    [0, 1, 2, 3, -1, -2, -3, 4, -4, 5, -5, 6, -6, 7, -7, 8],
    [0, 0, 1, 2, -1, -2, 3, -3, -4, 4, -5, 5, -6, 6, -7, 7],
    [0, 0, 0, 1, -1, 2, 3, -2, -3, 4, -4, 5, -5, 6, -6, 7],
    [0, 0, 0, 0, 1, -1, 2, -2, -3, 3, -4, 4, -5, 5, -6, 6],
];
/// Per element size: the step, in elements, of the grid on which the small
/// levels sit inside their shared tile.
const TAIL_GRID: [(usize, usize); 5] = [(16, 16), (16, 8), (8, 8), (8, 4), (4, 4)];

/// One mip level in a texture's allocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Level {
    /// Size in elements (pixels, or blocks of a compressed format).
    pub(super) across: usize,
    pub(super) down: usize,
    /// Elements per row of the stored region, which is whole tiles.
    stored_across: usize,
    pub(super) pixels: (u32, u32),
    /// Offset in the allocation and size of the stored region.
    pub(super) offset: usize,
    pub(super) region: usize,
    /// Position inside the shared tile, for the small levels.
    pub(super) tile_x: usize,
    pub(super) tile_y: usize,
}

/// How a 2D texture's allocation is laid out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Layout {
    pub(super) size: usize,
    tile: usize,
    /// Elements per tile across and down.
    pub(super) tile_across: usize,
    pub(super) tile_down: usize,
    element: usize,
    /// The first level in the shared tile (the number of levels if none is).
    pub(super) tail: usize,
    pub(super) levels: Vec<Level>,
}

/// Whether a texture of these sizes can be laid out: elements of 1 to 16
/// bytes, and at least one level but no more than the largest side has.
fn can_lay_out(element: usize, log: usize, side: usize, mips: usize) -> bool {
    element.is_power_of_two() && log <= 4 && mips != 0 && mips <= (usize::BITS - side.leading_zeros()) as usize
}

/// The sizes a layout is worked out from.
struct Shape {
    width: usize,
    height: usize,
    /// Elements across and down of the largest level.
    across: usize,
    down: usize,
    mips: usize,
    tile_across: usize,
    tile_down: usize,
    element: usize,
    /// How many levels the shared tile can hold.
    max_tail: usize,
}

impl Shape {
    /// Size of level `i` in elements.
    fn size_of(&self, i: usize) -> (usize, usize) {
        (self.across.div_ceil(1 << i).max(1), self.down.div_ceil(1 << i).max(1))
    }

    /// Size of level `i` in pixels.
    fn pixels(&self, i: usize) -> (u32, u32) {
        ((self.width >> i).max(1) as u32, (self.height >> i).max(1) as u32)
    }

    /// The levels that get tiles of their own, largest first, and the first
    /// level in the shared tile (the number of levels if none is).
    fn own_levels(&self) -> Option<(Vec<Level>, usize)> {
        let mut levels = Vec::with_capacity(self.mips);
        for i in 0..self.mips {
            let (w, h) = self.size_of(i);
            if self.mips > 1 && w <= self.tile_across / 2 && h <= self.tile_down && self.mips - i <= self.max_tail {
                return Some((levels, i));
            }
            levels.push(self.own_level(i, w, h)?);
        }
        Some((levels, self.mips))
    }

    /// Level `i`, `w` × `h` elements, in whole tiles of its own.
    fn own_level(&self, i: usize, w: usize, h: usize) -> Option<Level> {
        let (stored_across, stored_down) =
            (w.checked_next_multiple_of(self.tile_across)?, h.checked_next_multiple_of(self.tile_down)?);
        Some(Level {
            across: w,
            down: h,
            stored_across,
            pixels: self.pixels(i),
            offset: 0,
            region: stored_across.checked_mul(stored_down)?.checked_mul(self.element)?,
            tile_x: 0,
            tile_y: 0,
        })
    }

    /// Small level `i`, at its fixed place of the shared tile that starts
    /// with level `tail`.
    fn tail_level(&self, i: usize, tail: usize, tile: usize, (grid_x, grid_y): (usize, usize)) -> Level {
        let entry = self.max_tail - 1 - (i - tail);
        let place = if entry > 6 { 16usize << entry } else { entry << 8 };
        let (mut x, mut y) = (0, 0);
        for bit in 0..6 {
            x |= (place >> (9 + 2 * bit) & 1) << bit;
            y |= (place >> (8 + 2 * bit) & 1) << bit;
        }
        let (w, h) = self.size_of(i);
        Level {
            across: w,
            down: h,
            stored_across: self.tile_across,
            pixels: self.pixels(i),
            offset: 0,
            region: tile,
            tile_x: x * grid_x,
            tile_y: y * grid_y,
        }
    }
}

/// Gives the levels their offsets: they are stored smallest first, from
/// `offset` on. The end of the last one.
fn place_smallest_first(levels: &mut [Level], mut offset: usize) -> Option<usize> {
    for level in levels.iter_mut().rev() {
        level.offset = offset;
        offset = offset.checked_add(level.region)?;
    }
    Some(offset)
}

impl Layout {
    pub(super) fn new(width: u32, height: u32, mips: u32, element: usize, block: usize, tile: usize) -> Option<Layout> {
        let log = element.trailing_zeros() as usize;
        let (width, height, mips) = (width as usize, height as usize, mips as usize);
        if !can_lay_out(element, log, width.max(height), mips) {
            return None;
        }
        let (half_bits, max_tail) = if tile == 4096 { (6, 8) } else { (8, 12) };
        let shape = Shape {
            width,
            height,
            across: width.div_ceil(block),
            down: height.div_ceil(block),
            mips,
            tile_across: 1 << (half_bits - log / 2),
            tile_down: 1 << (half_bits - log.div_ceil(2)),
            element,
            max_tail,
        };
        // The levels that get tiles of their own, largest first.
        let (mut levels, tail) = shape.own_levels()?;
        // They are stored smallest first, after the shared tile if there is one.
        let size = place_smallest_first(&mut levels, if tail < mips { tile } else { 0 })?;
        // The small levels, each at a fixed place of the shared tile.
        levels.extend((tail..mips).map(|i| shape.tail_level(i, tail, tile, TAIL_GRID[log])));
        let (tile_across, tile_down) = (shape.tile_across, shape.tile_down);
        Some(Layout { size, tile, tile_across, tile_down, element, tail, levels })
    }

    /// Puts a level's elements, as stored in tiles, into rows.
    pub(super) fn untile(&self, level: &Level, stored: &[u8]) -> Option<Vec<u8>> {
        self.untile_part(level, (level.across, level.down), stored)
    }

    /// The first `size` elements across and down of a level, in rows.
    fn untile_part(&self, level: &Level, size: (usize, usize), stored: &[u8]) -> Option<Vec<u8>> {
        let mut out = Vec::with_capacity(size.0 * size.1 * self.element);
        self.visit(level, size, |at| {
            out.extend_from_slice(stored.get(at..at + self.element)?);
            Some(())
        })?;
        Some(out)
    }

    /// The reverse of [`Layout::untile_part`]: puts `rows` into the tiles.
    /// Bytes of the tiles that hold no element of the level stay as they are.
    fn tile_part(&self, level: &Level, size: (usize, usize), rows: &[u8], stored: &mut [u8]) -> Option<()> {
        if rows.len() != size.0 * size.1 * self.element {
            return None;
        }
        let mut elements = rows.chunks_exact(self.element);
        self.visit(level, size, |at| {
            stored.get_mut(at..at + self.element)?.copy_from_slice(elements.next()?);
            Some(())
        })
    }

    /// Calls `each` with the place in the tiles of every element, row by row.
    fn visit(
        &self,
        level: &Level,
        (across, down): (usize, usize),
        mut each: impl FnMut(usize) -> Option<()>,
    ) -> Option<()> {
        let log = self.element.trailing_zeros() as usize;
        let pattern: &[i8] = if self.tile == 4096 { &PATTERNS_4K[log] } else { &PATTERNS_64K[log] };
        // The offset inside a tile is the sum of a part from x and one from y.
        let part = |v: usize, from_x: bool| -> usize {
            pattern.iter().enumerate().fold(0, |acc, (bit, &s)| match (s, from_x) {
                (s, true) if s > 0 => acc | (v >> (s - 1) & 1) << bit,
                (s, false) if s < 0 => acc | (v >> (-s - 1) & 1) << bit,
                _ => acc,
            })
        };
        let x_parts: Vec<usize> = (0..across).map(|x| part(x + level.tile_x, true)).collect();
        let tiles_across = level.stored_across / self.tile_across;
        for y in 0..down {
            let row = (y / self.tile_down) * tiles_across;
            let y_part = part(y + level.tile_y, false);
            for (x, x_part) in x_parts.iter().enumerate() {
                each(((row + x / self.tile_across) * self.tile) | x_part | y_part)?;
            }
        }
        Some(())
    }
}

/// How the data of a texture outside the pools is tiled.
/// With the pixels per element, across and down.
pub(crate) struct Tiling(Layout, usize);

impl Tiling {
    /// The layout that makes `slices` slices take `size` bytes.
    pub(crate) fn by_size(width: u32, height: u32, mips: u32, format: u32, slices: u32, size: usize) -> Option<Tiling> {
        let element = element_bytes(format)?;
        let block = if is_block_format(format) { 4 } else { 1 };
        [4096, 65536].into_iter().find_map(|tile| {
            let layout = Layout::new(width, height, mips, element, block, tile)?;
            (layout.size.checked_mul(slices as usize)? == size).then_some(Tiling(layout, block))
        })
    }

    /// All levels of a slice, largest first, each in rows of whole pixels or
    /// blocks: the usual order of a DDS file.
    pub(crate) fn levels(&self, data: &[u8], slice: usize) -> Option<Vec<u8>> {
        let mut rows = Vec::new();
        for level in &self.0.levels {
            let start = slice * self.0.size + level.offset;
            rows.extend(self.0.untile_part(level, self.used(level), data.get(start..start + level.region)?)?);
        }
        Some(rows)
    }

    /// The reverse of [`Tiling::levels`]. Padding keeps its bytes.
    pub(crate) fn put_levels(&self, data: &mut [u8], slice: usize, mut rows: &[u8]) -> Option<()> {
        for level in &self.0.levels {
            let start = slice * self.0.size + level.offset;
            let size = self.used(level);
            let (own, rest) = rows.split_at_checked(size.0 * size.1 * self.0.element)?;
            self.0.tile_part(level, size, own, data.get_mut(start..start + level.region)?)?;
            rows = rest;
        }
        rows.is_empty().then_some(())
    }

    /// The elements of a level that hold pixels. Sizes are rounded up in the
    /// layout and down for the pixels, so it can have one more.
    fn used(&self, level: &Level) -> (usize, usize) {
        let elements = |pixels: u32, most: usize| (pixels as usize).div_ceil(self.1).min(most);
        (elements(level.pixels.0, level.across), elements(level.pixels.1, level.down))
    }
}

/// The 2D layout of a texture in tiles of `tile` bytes.
fn layout_of(d: &Descriptor, tile: usize) -> Option<Layout> {
    let element = element_bytes(d.format)?;
    let block = if is_block_format(d.format) { 4 } else { 1 };
    Layout::new(d.width, d.height, d.mips, element, block, tile)
}

/// Where the slices of each mip level are: per level the offset of the
/// first slice in the allocation and the distance to the next one.
/// `None` when the texture's kind or its allocation is not understood.
pub(super) fn placement(d: &Descriptor, span: u64) -> Option<(Layout, Vec<(u64, u64)>)> {
    let tile = if d.mode >> 1 & 0xF == 0 { 65536 } else { 4096 };
    match (d.dimension, d.depth) {
        (1, 1) => place_2d(d, span, tile),
        // An array: level by level, each with all its slices. The small
        // levels of slice `s` are in tile `s`.
        (1, depth) if d.mode == 1 => place_array(d, span, tile, depth),
        // A cube map: face by face, each laid out like a 2D texture in
        // 4 KiB tiles; smaller copies of the whole cube map may come first.
        (2, 6) if d.cube_mode_is_known() => place_cube(d, span),
        _ => None,
    }
}

fn place_2d(d: &Descriptor, span: u64, tile: usize) -> Option<(Layout, Vec<(u64, u64)>)> {
    let layout = layout_of(d, tile)?;
    let places = layout.levels.iter().map(|l| (l.offset as u64, 0)).collect();
    (span == layout.size as u64).then_some((layout, places))
}

fn place_array(d: &Descriptor, span: u64, tile: usize, depth: u32) -> Option<(Layout, Vec<(u64, u64)>)> {
    let layout = layout_of(d, tile)?;
    let depth = u64::from(depth);
    let mut places = vec![(0, tile as u64); layout.levels.len()];
    let mut offset = if layout.tail < layout.levels.len() { depth * tile as u64 } else { 0 };
    for i in (0..layout.tail).rev() {
        let region = layout.levels[i].region as u64;
        places[i] = (offset, region);
        offset += depth * region;
    }
    (span == offset).then_some((layout, places))
}

/// Where the full cube map starts in an allocation of `span` bytes, after
/// the smaller copies; `all` is its size.
fn cube_start(d: &Descriptor, span: u64, all: u64) -> Option<u64> {
    if d.earlier_copies == 0 {
        return (span == all).then_some(0);
    }
    let padded = if all >= 36 * 4096 { all.checked_next_multiple_of(65536)? } else { all };
    span.checked_sub(padded)
}

fn place_cube(d: &Descriptor, span: u64) -> Option<(Layout, Vec<(u64, u64)>)> {
    let layout = layout_of(d, 4096)?;
    let all = (layout.size as u64).checked_mul(6)?;
    let start = cube_start(d, span, all)?;
    let places = layout.levels.iter().map(|l| (start + l.offset as u64, layout.size as u64)).collect();
    Some((layout, places))
}
