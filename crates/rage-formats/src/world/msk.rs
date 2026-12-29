//! GTA VI terrain mask tiles (`.#msk`): a value per cell of a piece of the
//! world, kept beside the height map tiles (`moverdeepsurfacetype/tile_X_Y`).
//!
//! Little-endian, without a magic number:
//!
//! * a header of 32 bytes: `01 00 01 02` (the same in every file), width and
//!   height in cells (16 bits each), flags (32 bits), width and height again,
//!   the first line with data and the line after the last one (16 bits each),
//!   two floats (see below) and the number of stored cells (32 bits);
//! * a line per row of cells between those two, 16 bytes: two runs of cells,
//!   each the first cell, the cell after its last, and what to add to a cell's
//!   number to find it in the list (signed, 32 bits). The first run lies
//!   before the second; a run without cells has both numbers alike;
//! * the stored cells, 16 bits each.
//!
//! Flag 1: the lines are columns (west to east) instead of rows, so that the
//!   two runs cover fewer cells. Without it, the lines are rows, the
//!   southernmost first, and a line's cells run from west to east.
//! Flag 2: the first of the two floats is set instead of the second.
//!
//! A stored cell `s` stands for `first × (65535 − s) + second × s`. One of
//! the two floats is 0 in every file and the other is a whole even number
//! (2 to 512) divided by 65535, and all cells of all files come out as whole
//! even numbers: 0 to 512. Orientation, flag 1 and this formula were found
//! by matching the edges of neighbouring tiles, cells outside the runs
//! counted as 0: of the cells on an edge that are not 0 on both sides, 61 %
//! have the value of the cell across it (5 % for any other way to lay the
//! tiles side by side).
//!
//! Not known: what the values mean (the folder's name suggests a kind of
//! deep surface such as sand or mud), what the four bytes at the start say,
//! and which of the two width and height pairs is which: every tile seen is
//! 128 by 128 cells.

use rage_core::bytes::LeRead;

mod text;
pub use text::from_text;

const MAGIC: &[u8; 4] = &[1, 0, 1, 2];
const HEADER: usize = 32;
const LINE: usize = 16;
/// Largest side of a tile, in cells.
const MAX_SIDE: usize = 4096;
/// The highest stored value.
const FULL: f32 = 65535.0;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum MskError {
    #[error("invalid mask: {0}")]
    Invalid(String),
}

fn invalid(msg: impl Into<String>) -> MskError {
    MskError::Invalid(msg.into())
}

/// A mask tile.
#[derive(Debug, Clone, PartialEq)]
pub struct Mask {
    pub width: usize,
    pub height: usize,
    /// The file keeps columns instead of rows (`cells` is by rows either way).
    pub by_columns: bool,
    /// What a stored 0 and a stored 65535 stand for, each divided by 65535.
    pub weights: [f32; 2],
    /// Per cell, row by row from the south, each from west to east: the
    /// stored value, or `None` for a cell outside the file's runs.
    pub cells: Vec<Option<u16>>,
}

/// Whether the data starts like a mask tile (the format has no magic number).
pub fn is_mask(data: &[u8]) -> bool {
    data.len() >= HEADER && data.starts_with(MAGIC)
}

/// A run of a line: the stored cells of `start..end`, or nothing.
fn run<'a>(data: &[u8], at: usize, length: usize, stored: &'a [u8]) -> Option<(usize, &'a [u8])> {
    let start = usize::from(data.u16_at(at)?);
    let end = usize::from(data.u16_at(at + 2)?);
    if start > end || end > length {
        return None;
    }
    if start == end {
        return Some((start, &[]));
    }
    let first = usize::try_from(i64::from(data.i32_at(at + 4)?) + start as i64).ok()?;
    Some((start, stored.get(first * 2..(first + end - start) * 2)?))
}

/// The header of a tile, as far as the cells need it.
struct Header {
    width: usize,
    height: usize,
    by_columns: bool,
    /// The lines the file has runs for: `first..end`.
    first: usize,
    end: usize,
    weights: [f32; 2],
}

impl Header {
    /// How many cells a line has: a line is a row, or a column of a tile kept by columns.
    fn length(&self) -> usize {
        if self.by_columns { self.height } else { self.width }
    }

    /// Where cell `i` of a line is in the cells by rows.
    fn cell(&self, line: usize, i: usize) -> usize {
        let (x, y) = if self.by_columns { (line, i) } else { (i, line) };
        y * self.width + x
    }
}

fn cut_off() -> MskError {
    invalid("header cut off")
}

/// A 16-bit number of the header.
fn side(data: &[u8], at: usize) -> Result<usize, MskError> {
    data.u16_at(at).map(usize::from).ok_or_else(cut_off)
}

/// The width and the height, which the header has twice.
fn size(data: &[u8]) -> Result<(usize, usize), MskError> {
    let (width, height) = (side(data, 4)?, side(data, 6)?);
    let sides = 1..=MAX_SIDE;
    if !(sides.contains(&width) && sides.contains(&height)) {
        return Err(invalid(format!("{width} by {height} cells")));
    }
    if (side(data, 12)?, side(data, 14)?) != (width, height) {
        return Err(invalid("two different sizes"));
    }
    Ok((width, height))
}

/// Whether the flags say that the file keeps columns.
fn by_columns(flags: u32) -> Result<bool, MskError> {
    if flags > 3 {
        return Err(invalid(format!("unknown flags {flags:#x}")));
    }
    Ok(flags & 1 != 0)
}

/// The lines the file has runs for, of the `lines` a tile has.
fn line_range(data: &[u8], lines: usize) -> Result<(usize, usize), MskError> {
    let (first, end) = (side(data, 16)?, side(data, 18)?);
    if first > end || end > lines {
        return Err(invalid(format!("lines {first} to {end} of {lines}")));
    }
    Ok((first, end))
}

/// What a stored 0 and a stored 65535 stand for.
fn weights(data: &[u8]) -> Result<[f32; 2], MskError> {
    let weights = [data.f32_at(20).ok_or_else(cut_off)?, data.f32_at(24).ok_or_else(cut_off)?];
    if weights.iter().any(|w| !w.is_finite()) {
        return Err(invalid("values that are not numbers"));
    }
    Ok(weights)
}

fn header(data: &[u8]) -> Result<Header, MskError> {
    let flags = data.u32_at(8).ok_or_else(cut_off)?;
    let (width, height) = size(data)?;
    let by_columns = by_columns(flags)?;
    let (first, end) = line_range(data, if by_columns { width } else { height })?;
    Ok(Header { width, height, by_columns, first, end, weights: weights(data)? })
}

/// The stored cells: what follows the table of the lines.
fn stored_cells<'a>(data: &'a [u8], header: &Header) -> Result<&'a [u8], MskError> {
    let count = data.u32_at(28).ok_or_else(cut_off)? as usize;
    let table = (header.end - header.first) * LINE;
    data.get(HEADER + table..)
        .filter(|s| count.checked_mul(2) == Some(s.len()))
        .ok_or_else(|| invalid("another length than named"))
}

/// The cells by rows, from the two runs of every line.
fn cells(data: &[u8], header: &Header, stored: &[u8]) -> Result<Vec<Option<u16>>, MskError> {
    let mut cells = vec![None; header.width * header.height];
    for line in header.first..header.end {
        let at = HEADER + (line - header.first) * LINE;
        for at in [at, at + 8] {
            let (start, values) = run(data, at, header.length(), stored)
                .ok_or_else(|| invalid(format!("line {line} outside the tile or its data")))?;
            for (i, v) in values.as_chunks::<2>().0.iter().enumerate() {
                cells[header.cell(line, start + i)] = Some(u16::from_le_bytes(*v));
            }
        }
    }
    Ok(cells)
}

pub fn parse(data: &[u8]) -> Result<Mask, MskError> {
    if !is_mask(data) {
        return Err(invalid("missing header"));
    }
    let header = header(data)?;
    let stored = stored_cells(data, &header)?;
    let cells = cells(data, &header, stored)?;
    Ok(Mask {
        width: header.width,
        height: header.height,
        by_columns: header.by_columns,
        weights: header.weights,
        cells,
    })
}

impl Mask {
    /// What a stored cell stands for.
    pub fn value_of(&self, stored: u16) -> f32 {
        let s = f32::from(stored);
        self.weights[0] * (FULL - s) + self.weights[1] * s
    }

    /// How many cells the file stores.
    pub fn stored(&self) -> usize {
        self.cells.iter().flatten().count()
    }

    /// The lowest and the highest value of the stored cells, if there are any.
    pub fn range(&self) -> Option<(f32, f32)> {
        let mut values = self.cells.iter().flatten().map(|s| self.value_of(*s));
        let first = values.next()?;
        Some(values.fold((first, first), |(low, high), v| (low.min(v), high.max(v))))
    }

    /// The tile as a grey picture, north up (the first row is the
    /// southernmost): 0 black, the tile's highest value white; cells that are
    /// not stored are transparent. (width, height, RGBA.)
    pub fn to_rgba(&self) -> (u32, u32, Vec<u8>) {
        let high = self.range().map_or(0.0, |r| r.1);
        let mut out = Vec::with_capacity(self.cells.len() * 4);
        for row in self.cells.chunks(self.width).rev() {
            for cell in row {
                match cell {
                    Some(s) => {
                        let grey =
                            if high > 0.0 { (self.value_of(*s) / high * 255.0).clamp(0.0, 255.0) as u8 } else { 0 };
                        out.extend_from_slice(&[grey, grey, grey, 255]);
                    }
                    None => out.extend_from_slice(&[0; 4]),
                }
            }
        }
        (self.width as u32, self.height as u32, out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line of two runs; `at` is where the line's first stored cell lies in the list.
    fn line(out: &mut Vec<u8>, runs: [(u16, u16); 2], mut at: i32) {
        for (start, end) in runs {
            out.extend_from_slice(&start.to_le_bytes());
            out.extend_from_slice(&end.to_le_bytes());
            out.extend_from_slice(&(at - i32::from(start)).to_le_bytes());
            at += i32::from(end - start);
        }
    }

    /// A tile of 4 by 3 cells with lines 1 and 2: the first has cells 0 and 3,
    /// the second cells 1 and 2 (one run).
    pub(super) fn tile(flags: u32, weights: [f32; 2]) -> Vec<u8> {
        let mut d = MAGIC.to_vec();
        let (width, height) = if flags & 1 != 0 { (3u16, 4u16) } else { (4, 3) };
        for v in [width, height] {
            d.extend_from_slice(&v.to_le_bytes());
        }
        d.extend_from_slice(&flags.to_le_bytes());
        for v in [width, height, 1, 3] {
            d.extend_from_slice(&v.to_le_bytes());
        }
        for w in weights {
            d.extend_from_slice(&w.to_le_bytes());
        }
        d.extend_from_slice(&4u32.to_le_bytes());
        line(&mut d, [(0, 1), (3, 4)], 0);
        line(&mut d, [(1, 3), (4, 4)], 2);
        for v in [0u16, 65535, 13107, 26214] {
            d.extend_from_slice(&v.to_le_bytes());
        }
        d
    }

    pub(super) const TENTH: f32 = 10.0 / 65535.0;

    #[test]
    fn a_tile_gives_its_cells_and_values() {
        let mask = parse(&tile(0, [0.0, TENTH])).unwrap();
        assert_eq!((mask.width, mask.height, mask.by_columns), (4, 3, false));
        let mut cells = vec![None; 12];
        (cells[4], cells[7], cells[9], cells[10]) = (Some(0), Some(65535), Some(13107), Some(26214));
        assert_eq!(mask.cells, cells);
        assert_eq!(mask.stored(), 4);
        assert_eq!(mask.value_of(13107).round(), 2.0);
        assert_eq!(mask.range().map(|(l, h)| (l.round(), h.round())), Some((0.0, 10.0)));
    }

    #[test]
    fn the_first_float_counts_down_from_the_highest_stored_value() {
        let mask = parse(&tile(2, [TENTH, 0.0])).unwrap();
        assert_eq!(mask.value_of(65535), 0.0);
        assert_eq!(mask.value_of(0).round(), 10.0);
        assert_eq!(mask.value_of(13107).round(), 8.0);
    }

    #[test]
    fn a_tile_kept_by_columns_is_turned() {
        let mask = parse(&tile(1, [0.0, TENTH])).unwrap();
        assert_eq!((mask.width, mask.height, mask.by_columns), (3, 4, true));
        // Line 1 is the column x = 1 with y = 0 and 3, line 2 the column x = 2 with y = 1 and 2.
        let mut cells = vec![None; 12];
        (cells[1], cells[3 * 3 + 1], cells[3 + 2], cells[2 * 3 + 2]) = (Some(0), Some(65535), Some(13107), Some(26214));
        assert_eq!(mask.cells, cells);
    }

    #[test]
    fn the_picture_has_north_up_and_leaves_cells_that_are_not_stored_clear() {
        let (w, h, rgba) = parse(&tile(0, [0.0, TENTH])).unwrap().to_rgba();
        assert_eq!((w, h, rgba.len()), (4, 3, 48));
        // Line 2 comes first: a clear cell, 2 of 10, 4 of 10, a clear cell.
        assert_eq!(&rgba[..16], [0, 0, 0, 0, 51, 51, 51, 255, 102, 102, 102, 255, 0, 0, 0, 0]);
        // Line 1: the lowest and the highest value at the ends.
        assert_eq!(&rgba[16..32], [0, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0, 255, 255, 255, 255]);
        assert_eq!(&rgba[32..], [0; 16]);
    }

    #[test]
    fn an_empty_tile_has_no_cells() {
        let mut d = MAGIC.to_vec();
        d.extend_from_slice(&[0x80, 0, 0x80, 0, 0, 0, 0, 0, 0x80, 0, 0x80, 0]);
        d.extend_from_slice(&[0; 16]);
        let mask = parse(&d).unwrap();
        assert_eq!((mask.width, mask.height, mask.stored(), mask.range()), (128, 128, 0, None));
        assert!(mask.to_rgba().2.iter().all(|b| *b == 0));
    }

    #[test]
    fn damaged_tiles_are_refused() {
        let good = tile(0, [0.0, TENTH]);
        let message = |d: &[u8]| parse(d).unwrap_err().to_string();
        let with = |at: usize, byte: u8| {
            let mut d = good.clone();
            d[at] = byte;
            message(&d)
        };
        assert_eq!(message(b"PAMH"), "invalid mask: missing header");
        assert_eq!(message(&good[..20]), "invalid mask: missing header");
        assert_eq!(message(&good[..good.len() - 1]), "invalid mask: another length than named");
        assert_eq!(with(4, 0), "invalid mask: 0 by 3 cells");
        assert_eq!(with(12, 5), "invalid mask: two different sizes");
        assert_eq!(with(8, 4), "invalid mask: unknown flags 0x4");
        assert_eq!(with(18, 4), "invalid mask: lines 1 to 4 of 3");
        assert_eq!(message(&tile(0, [f32::NAN, TENTH])), "invalid mask: values that are not numbers");
        // A run past the end of the line, and one before the start of the list.
        assert_eq!(with(HEADER + 10, 5), "invalid mask: line 1 outside the tile or its data");
        assert_eq!(with(HEADER + 7, 0x80), "invalid mask: line 1 outside the tile or its data");
    }
}
