//! GTA VI's height map of the whole world for its interface (`.mhiu`).
//!
//! Little-endian, close to the tiles of [`crate::hmap`]:
//!
//! * `UIHM` (stored `MHIU`), 1, width and height in cells and 0 (16 bits
//!   each), the corner with the lowest and the one with the highest
//!   coordinates (three floats each), the size of what follows the header,
//!   and a word that is not known;
//! * a row per line of cells, the southernmost first, 8 bytes: the first
//!   cell with a value, how many cells have one (16 bits each), and what to
//!   add to a cell's number to find it in the list (signed, 32 bits);
//! * the values, a byte each: a height between the corners' `z`, 0 the
//!   lowest, 255 the highest.
//!
//! Found by looking at the two files of the game, both 2048 by 2048 cells.
//! The unknown word looks like a checksum (it is another one in each file),
//! but is none of the usual ones over any part of the file. So these files
//! are read, not written: the game may refuse one with a wrong word.

use rage_core::bytes::LeRead;

use crate::hmap::HmapError;

const MAGIC: &[u8; 4] = b"MHIU";
const HEADER: usize = 44;
const ROW: usize = 8;
/// Largest side, in cells.
const MAX_SIDE: usize = 1 << 13;

fn invalid(msg: impl Into<String>) -> HmapError {
    HmapError::Invalid(msg.into())
}

/// The height map.
#[derive(Debug, Clone, PartialEq)]
pub struct UiMap {
    pub width: usize,
    pub height: usize,
    /// The corner with the lowest coordinates, and the one with the highest.
    pub min: [f32; 3],
    pub max: [f32; 3],
    /// Per cell, row by row from the south: the stored height, or `None`.
    pub cells: Vec<Option<u8>>,
}

fn corner(data: &[u8], at: usize) -> Option<[f32; 3]> {
    let v = [0, 4, 8].map(|i| data.f32_at(at + i).filter(|v| v.is_finite()));
    Some([v[0]?, v[1]?, v[2]?])
}

/// The cells of a row with values: where they start, and the values.
fn row<'a>(rows: &[u8], y: usize, width: usize, values: &'a [u8]) -> Option<(usize, &'a [u8])> {
    let at = y * ROW;
    let (first, count) = (usize::from(rows.u16_at(at)?), usize::from(rows.u16_at(at + 2)?));
    if count == 0 {
        return Some((0, &[]));
    }
    let start = usize::try_from(first as i64 + i64::from(rows.i32_at(at + 4)?)).ok()?;
    (first + count <= width).then_some((first, values.get(start..start + count)?))
}

pub fn parse(data: &[u8]) -> Result<UiMap, HmapError> {
    if !data.starts_with(MAGIC) {
        return Err(invalid("missing UIHM header"));
    }
    let side = |at| data.u16_at(at).map(usize::from);
    let sizes = (side(6), side(8), corner(data, 12), corner(data, 24), data.u32_at(36));
    let (Some(width), Some(height), Some(min), Some(max), Some(length)) = sizes else {
        return Err(invalid("header cut off"));
    };
    let sides = 1..=MAX_SIDE;
    if !(sides.contains(&width) && sides.contains(&height)) {
        return Err(invalid(format!("{width} by {height} cells")));
    }
    let body = data.get(HEADER..).filter(|b| b.len() == length as usize);
    let body = body.ok_or_else(|| invalid("another length than named"))?;
    let (rows, values) = body.split_at_checked(height * ROW).ok_or_else(|| invalid("rows cut off"))?;
    let mut cells = vec![None; width * height];
    for (y, line) in cells.chunks_exact_mut(width).enumerate() {
        let (first, values) =
            row(rows, y, width, values).ok_or_else(|| invalid(format!("row {y} outside the map or its data")))?;
        line[first..first + values.len()].iter_mut().zip(values).for_each(|(cell, v)| *cell = Some(*v));
    }
    Ok(UiMap { width, height, min, max, cells })
}

impl UiMap {
    /// The height a stored byte stands for.
    pub fn height_of(&self, stored: u8) -> f32 {
        self.min[2] + (self.max[2] - self.min[2]) * f32::from(stored) / 255.0
    }

    /// The lowest and the highest height, if any cell has one.
    pub fn range(&self) -> Option<(f32, f32)> {
        let values = || self.cells.iter().flatten().copied();
        Some((self.height_of(values().min()?), self.height_of(values().max()?)))
    }

    /// The heights as a grey picture, north up: the lowest black, the highest white, cells without a height clear.
    /// (width, height, RGBA.)
    pub fn to_rgba(&self) -> (u32, u32, Vec<u8>) {
        let low = self.cells.iter().flatten().min().copied().unwrap_or(0);
        let high = self.cells.iter().flatten().max().copied().unwrap_or(0);
        let span = u32::from(high - low).max(1);
        let mut out = Vec::with_capacity(self.cells.len() * 4);
        for cell in self.cells.chunks(self.width).rev().flatten() {
            let grey = |v: u8| (u32::from(v - low) * 255 / span) as u8;
            out.extend_from_slice(&cell.map_or([0; 4], |v| [grey(v), grey(v), grey(v), 255]));
        }
        (self.width as u32, self.height as u32, out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A map of 3 by 3 cells: the first row empty, the second with its last two cells, the third with its first.
    fn map() -> Vec<u8> {
        let mut d = b"MHIU".to_vec();
        [1u16, 3, 3, 0].iter().for_each(|v| d.extend(v.to_le_bytes()));
        [-10.0f32, 0.0, -50.0, 10.0, 20.0, 205.0].iter().for_each(|v| d.extend(v.to_le_bytes()));
        d.extend((3 * ROW as u32 + 3).to_le_bytes());
        d.extend(0x1234_5678u32.to_le_bytes());
        for (first, count, add) in [(0u16, 0u16, 0i32), (1, 2, -1), (0, 1, 2)] {
            d.extend(first.to_le_bytes());
            d.extend(count.to_le_bytes());
            d.extend(add.to_le_bytes());
        }
        d.extend([0, 100, 200]);
        d
    }

    #[test]
    fn a_map_gives_its_cells_and_heights() {
        let read = parse(&map()).unwrap();
        assert_eq!((read.width, read.height, read.min, read.max), (3, 3, [-10.0, 0.0, -50.0], [10.0, 20.0, 205.0]));
        assert_eq!(read.cells[3..], [None, Some(0), Some(100), Some(200), None, None]);
        assert_eq!(read.range(), Some((-50.0, 150.0)));
        let (w, h, rgba) = read.to_rgba();
        assert_eq!((w, h, rgba.len()), (3, 3, 36));
        // The last row comes first.
        assert_eq!(rgba[..8], [255, 255, 255, 255, 0, 0, 0, 0]);
    }

    #[test]
    fn damaged_maps_are_refused() {
        let with = |at: usize, byte: u8| {
            let mut d = map();
            d[at] = byte;
            parse(&d).unwrap_err().to_string()
        };
        assert!(with(0, b'x').contains("missing UIHM header"));
        assert!(with(6, 0).contains("0 by 3 cells"));
        assert!(with(36, 0).contains("another length than named"));
        assert!(with(HEADER + ROW + 2, 3).contains("row 1 outside"));
        assert!(with(HEADER + ROW + 4, 9).contains("row 1 outside"));
        assert!(parse(&map()[..30]).unwrap_err().to_string().contains("header cut off"));
    }
}
