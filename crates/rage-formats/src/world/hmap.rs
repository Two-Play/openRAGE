//! GTA VI height map tiles (`.#hdat`): the lowest and highest ground of each
//! cell of a piece of the world.
//!
//! The layout of GTA V's `heightmap.dat`, in little-endian and with a name:
//!
//! * `HMAP` (stored `PAMH`), a version byte (1), the tile's name in 7 bytes
//!   (zero-ended, what follows the zero is left over), width and height in
//!   cells (16 bits each), the corner with the lowest and the one with the
//!   highest coordinates (three floats each), the size of what follows;
//! * a row per line of cells, 8 bytes: the first cell with data, how many
//!   cells have data, and where they start in the lists;
//! * the highest ground of all those cells, a byte each, then the lowest.
//!   A byte is a height between the corners' `z`: 0 the lowest, 255 the highest.
//!
//! Found by looking at the files; the tiles seen are all 64 by 64 cells.

use rage_core::bytes::LeRead;

mod text;
pub use text::from_text;

const MAGIC: &[u8; 4] = b"PAMH";
const HEADER: usize = 44;
const ROW: usize = 8;
/// Largest side of a tile, in cells.
const MAX_SIDE: usize = 4096;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum HmapError {
    #[error("invalid height map: {0}")]
    Invalid(String),
}

fn invalid(msg: impl Into<String>) -> HmapError {
    HmapError::Invalid(msg.into())
}

/// A height map tile.
#[derive(Debug, Clone, PartialEq)]
pub struct HeightMap {
    pub name: String,
    pub width: usize,
    pub height: usize,
    /// The corner with the lowest coordinates, and the one with the highest.
    pub min: [f32; 3],
    pub max: [f32; 3],
    /// Per cell, row by row: the lowest and the highest ground as stored
    /// (0 to 255), or `None` for a cell without data.
    pub cells: Vec<Option<(u8, u8)>>,
}

pub fn is_height_map(data: &[u8]) -> bool {
    data.starts_with(MAGIC)
}

fn corner(data: &[u8], at: usize) -> Option<[f32; 3]> {
    let v = [0, 4, 8].map(|i| data.u32_at(at + i).map(f32::from_bits));
    Some([v[0]?, v[1]?, v[2]?]).filter(|c| c.iter().all(|x| x.is_finite()))
}

/// What the header says: the name, the size in cells, the corners, and the length of what follows.
struct Header {
    name: String,
    width: usize,
    height: usize,
    min: [f32; 3],
    max: [f32; 3],
    length: usize,
}

fn read_header(data: &[u8]) -> Option<Header> {
    let name_bytes = data.get(5..12)?;
    let name_len = name_bytes.iter().position(|b| *b == 0).unwrap_or(name_bytes.len());
    Some(Header {
        name: String::from_utf8_lossy(&name_bytes[..name_len]).into_owned(),
        width: usize::from(data.u16_at(12)?),
        height: usize::from(data.u16_at(14)?),
        min: corner(data, 16)?,
        max: corner(data, 28)?,
        length: data.u32_at(40)? as usize,
    })
}

/// The header, if it is whole and the tile has a size that can be.
fn checked_header(data: &[u8]) -> Result<Header, HmapError> {
    let header = read_header(data).ok_or(invalid("header cut off"))?;
    let sides = 1..=MAX_SIDE;
    if sides.contains(&header.width) && sides.contains(&header.height) {
        Ok(header)
    } else {
        Err(invalid(format!("{} by {} cells", header.width, header.height)))
    }
}

/// The cells of a tile `width` wide from its rows and its lists of highest and lowest ground.
fn read_cells(rows: &[u8], lists: &[u8], width: usize) -> Result<Vec<Option<(u8, u8)>>, HmapError> {
    let total = lists.len() / 2;
    let (highest, lowest) = lists.split_at(total);
    let rows = rows.as_chunks::<ROW>().0;
    let mut cells = vec![None; width * rows.len()];
    for (y, row) in rows.iter().enumerate() {
        let first = usize::from(u16::from_le_bytes([row[0], row[1]]));
        let count = usize::from(u16::from_le_bytes([row[2], row[3]]));
        let at = u32::from_le_bytes([row[4], row[5], row[6], row[7]]) as usize;
        if first + count > width || at + count > total {
            return Err(invalid(format!("row {y} outside the tile or its data")));
        }
        for i in 0..count {
            cells[y * width + first + i] = Some((lowest[at + i], highest[at + i]));
        }
    }
    Ok(cells)
}

pub fn parse(data: &[u8]) -> Result<HeightMap, HmapError> {
    if !is_height_map(data) {
        return Err(invalid("missing HMAP header"));
    }
    let Header { name, width, height, min, max, length } = checked_header(data)?;
    let body = data.get(HEADER..).filter(|b| b.len() == length).ok_or(invalid("another length than named"))?;
    let (rows, lists) = body.split_at_checked(height * ROW).ok_or(invalid("rows cut off"))?;
    let cells = read_cells(rows, lists, width)?;
    Ok(HeightMap { name, width, height, min, max, cells })
}

impl HeightMap {
    /// The height a stored byte stands for.
    pub fn height_of(&self, stored: u8) -> f32 {
        self.min[2] + (self.max[2] - self.min[2]) * f32::from(stored) / 255.0
    }

    /// The lowest and the highest ground of the tile, if any cell has data.
    pub fn range(&self) -> Option<(f32, f32)> {
        let low = self.cells.iter().flatten().map(|c| c.0).min()?;
        let high = self.cells.iter().flatten().map(|c| c.1).max()?;
        Some((self.height_of(low), self.height_of(high)))
    }

    /// The highest ground as a grey picture, north up (the first row is the
    /// southernmost): the tile's own lowest height black, its highest white;
    /// cells without data are transparent. (width, height, RGBA.)
    pub fn to_rgba(&self) -> (u32, u32, Vec<u8>) {
        let low = self.cells.iter().flatten().map(|c| c.1).min().unwrap_or(0);
        let high = self.cells.iter().flatten().map(|c| c.1).max().unwrap_or(0);
        let span = u32::from(high - low).max(1);
        let mut out = Vec::with_capacity(self.cells.len() * 4);
        for row in self.cells.chunks(self.width).rev() {
            for cell in row {
                match cell {
                    Some((_, v)) => {
                        let grey = (u32::from(v - low) * 255 / span) as u8;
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

    /// A tile of 3 by 2 cells: the first row has all cells, the second only the last.
    pub(super) fn tile() -> Vec<u8> {
        let mut d = b"PAMH\x013_4\0ght".to_vec();
        d.extend_from_slice(&3u16.to_le_bytes());
        d.extend_from_slice(&2u16.to_le_bytes());
        for v in [0.0f32, 64.0, -100.0, 192.0, 192.0, 155.0] {
            d.extend_from_slice(&v.to_le_bytes());
        }
        let mut body = Vec::new();
        for (first, count, at) in [(0u16, 3u16, 0u32), (2, 1, 3)] {
            body.extend_from_slice(&first.to_le_bytes());
            body.extend_from_slice(&count.to_le_bytes());
            body.extend_from_slice(&at.to_le_bytes());
        }
        body.extend_from_slice(&[10, 20, 30, 255]);
        body.extend_from_slice(&[0, 5, 6, 7]);
        d.extend_from_slice(&(body.len() as u32).to_le_bytes());
        d.extend_from_slice(&body);
        d
    }

    #[test]
    fn a_tile_gives_its_cells_and_heights() {
        let map = parse(&tile()).unwrap();
        assert_eq!((map.name.as_str(), map.width, map.height), ("3_4", 3, 2));
        assert_eq!((map.min, map.max), ([0.0, 64.0, -100.0], [192.0, 192.0, 155.0]));
        assert_eq!(map.cells, [Some((0, 10)), Some((5, 20)), Some((6, 30)), None, None, Some((7, 255))]);
        assert_eq!(map.range(), Some((-100.0, 155.0)));
        assert_eq!(map.height_of(0), -100.0);
    }

    #[test]
    fn the_picture_has_north_up_and_leaves_cells_without_data_clear() {
        let (w, h, rgba) = parse(&tile()).unwrap().to_rgba();
        assert_eq!((w, h, rgba.len()), (3, 2, 24));
        // The second row comes first: two clear cells, then the highest one.
        assert_eq!(&rgba[..12], [0, 0, 0, 0, 0, 0, 0, 0, 255, 255, 255, 255]);
        // The lowest of the highest grounds is black.
        assert_eq!(&rgba[12..16], [0, 0, 0, 255]);
    }

    #[test]
    fn damaged_tiles_are_refused() {
        let message = |d: &[u8]| parse(d).unwrap_err().to_string();
        assert_eq!(message(b"RBF0"), "invalid height map: missing HMAP header");
        assert_eq!(message(&tile()[..20]), "invalid height map: header cut off");
        let mut short = tile();
        short.pop();
        assert_eq!(message(&short), "invalid height map: another length than named");
        let mut wide = tile();
        wide[44 + 2] = 4;
        assert_eq!(message(&wide), "invalid height map: row 0 outside the tile or its data");
        let mut empty = tile();
        empty[12] = 0;
        assert_eq!(message(&empty), "invalid height map: 0 by 2 cells");
    }
}
