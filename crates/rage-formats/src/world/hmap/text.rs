//! Height map tiles as text, and written anew.

use std::fmt::Write;

use super::{HEADER, HeightMap, HmapError, invalid, parse};
use crate::world::grid;

const TEXT_HEADER: &str = "\
# A height map tile of GTA VI: the lowest and the highest ground of each cell, in metres.
# The first row is the northernmost, a row goes from west to east. A - is a cell without data; both lists have it.
# The game keeps 256 steps between the two heights of `from` and `to`: a height is moved to the nearest step.
";

impl HeightMap {
    /// The tile as text, see [`from_text`].
    pub fn to_text(&self) -> String {
        let mut out = String::from(TEXT_HEADER);
        let corner = |[x, y, z]: [f32; 3]| format!("{x} {y} {z}");
        // Writing to a string does not fail.
        let _ = writeln!(out, "\ntile {}", self.name);
        let _ = writeln!(out, "from {}\nto {}", corner(self.min), corner(self.max));
        let show = |stored: u8| format!("{}", (f64::from(self.height_of(stored)) * 1000.0).round() / 1000.0);
        out.push_str("\nhighest\n");
        grid::push(&mut out, &self.cells, self.width, |c| show(c.1));
        out.push_str("\nlowest\n");
        grid::push(&mut out, &self.cells, self.width, |c| show(c.0));
        out
    }

    /// The stored byte for a height.
    fn stored(&self, height: f32) -> Result<u8, String> {
        let (low, high) = (self.min[2], self.max[2]);
        let step = (height - low) / (high - low) * 255.0;
        // Half a step of tolerance: the ends are rounded like all other heights.
        if !(-0.5..=255.5).contains(&step) {
            return Err(format!("the height {height} is not between {low} and {high}"));
        }
        Ok(step.round() as u8)
    }

    /// The file: its header like that of `original`, a tile of the same name and size.
    fn write(&self, original: &[u8]) -> Result<Vec<u8>, HmapError> {
        let mut out = original.get(..HEADER).ok_or_else(|| invalid("header cut off"))?.to_vec();
        for (i, v) in self.min.iter().chain(&self.max).enumerate() {
            out[16 + i * 4..20 + i * 4].copy_from_slice(&v.to_le_bytes());
        }
        let (mut highest, mut lowest) = (Vec::new(), Vec::new());
        for (y, row) in self.cells.chunks(self.width).enumerate() {
            let first = row.iter().position(Option::is_some).unwrap_or(0);
            let count = row.iter().rposition(Option::is_some).map_or(0, |last| last + 1 - first);
            // (A tile's side is at most `MAX_SIDE`.)
            out.extend((first as u16).to_le_bytes());
            out.extend((count as u16).to_le_bytes());
            out.extend((highest.len() as u32).to_le_bytes());
            for cell in &row[first..first + count] {
                let row = self.height - y;
                let (low, high) =
                    cell.ok_or_else(|| invalid(format!("row {row} has cells without data between others")))?;
                highest.push(high);
                lowest.push(low);
            }
        }
        out.extend(highest);
        out.extend(lowest);
        let length = (out.len() - HEADER) as u32;
        out[HEADER - 4..HEADER].copy_from_slice(&length.to_le_bytes());
        Ok(out)
    }
}

/// The value line called `name`: three coordinates.
fn corner<'a>(lines: &mut impl Iterator<Item = grid::Line<'a>>, name: &str) -> Result<[f32; 3], String> {
    match lines.next() {
        Some((n, words)) if words.len() == 4 && words[0] == name => {
            let number = |i: usize| grid::number(words[i]).map_err(|e| format!("line {n}: {e}"));
            Ok([number(1)?, number(2)?, number(3)?])
        }
        _ => Err(format!("there has to be a line \"{name}\" with three numbers")),
    }
}

fn read_text(text: &str, old: &HeightMap) -> Result<HeightMap, String> {
    let mut lines = grid::lines(text);
    let title = lines.next().map(|(_, words)| words.join(" "));
    if title != Some(format!("tile {}", old.name).trim_end().to_owned()) {
        return Err(format!("this is not the text of the tile {}", old.name));
    }
    let mut new = HeightMap { min: corner(&mut lines, "from")?, max: corner(&mut lines, "to")?, ..old.clone() };
    if new.min[2] >= new.max[2] {
        return Err("the height of `to` has to be above that of `from`".into());
    }
    let mut list = |name: &str| {
        if lines.next().is_none_or(|(_, words)| words != [name]) {
            return Err(format!("there has to be a line \"{name}\""));
        }
        let cells = grid::read(&mut lines, old.width, old.height)?;
        cells.into_iter().map(|c| c.map(|w| new.stored(grid::number(w)?)).transpose()).collect::<Result<Vec<_>, _>>()
    };
    let (highest, lowest) = (list("highest")?, list("lowest")?);
    if let Some((n, words)) = lines.next() {
        return Err(format!("line {n}: {} does not belong here", words[0]));
    }
    let cells = lowest.into_iter().zip(highest).map(|pair| match pair {
        (Some(low), Some(high)) => Ok(Some((low, high))),
        (None, None) => Ok(None),
        _ => Err("a cell has data in only one of the two lists".to_owned()),
    });
    new.cells = cells.collect::<Result<_, _>>()?;
    Ok(new)
}

/// The tile with what `text` (from [`HeightMap::to_text`], changed) says; `None` if that is what it says already.
pub fn from_text(text: &str, original: &[u8]) -> Result<Option<Vec<u8>>, HmapError> {
    let old = parse(original)?;
    let new = read_text(text, &old).map_err(invalid)?;
    if new == old {
        return Ok(None);
    }
    let file = new.write(original)?;
    // (A second look at what the game will get.)
    if parse(&file)? != new {
        return Err(invalid("the written tile does not read back the same"));
    }
    Ok(Some(file))
}

#[cfg(test)]
mod tests {
    use super::super::tests::tile;
    use super::*;

    fn text() -> String {
        parse(&tile()).unwrap().to_text()
    }

    #[test]
    fn a_tile_reads_as_text_and_is_written_as_it_was() {
        let text = text();
        let body = "\ntile 3_4\nfrom 0 64 -100\nto 192 192 155\n\nhighest\n- - 155\n-90 -80 -70\n\nlowest\n- - -93\n-100 -95 -94\n";
        assert_eq!(text.strip_prefix(TEXT_HEADER).unwrap(), body);
        assert_eq!(from_text(&text, &tile()).unwrap(), None);
        assert_eq!(parse(&tile()).unwrap().write(&tile()).unwrap(), tile());
    }

    #[test]
    fn heights_and_cells_can_be_changed() {
        let changed = text().replace("- - 155", "- 20.4 155").replace("- - -93", "- 20 -93").replace("-90", "0");
        let file = from_text(&changed, &tile()).unwrap().unwrap();
        let map = parse(&file).unwrap();
        assert_eq!(map.cells[0], Some((0, 100)));
        assert_eq!(map.cells[3..], [None, Some((120, 120)), Some((7, 255))]);
        // The name keeps what is behind its zero.
        assert_eq!(file[..16], tile()[..16]);
        assert_eq!(from_text(&text(), &file).unwrap().unwrap(), tile());
    }

    #[test]
    fn what_a_tile_cannot_hold_is_refused() {
        let refused = |from: &str, to: &str| from_text(&text().replace(from, to), &tile()).unwrap_err().to_string();
        assert!(refused("-90", "200").contains("200 is not between -100 and 155"));
        assert!(refused("-90", "high").contains("\"high\" is not a number"));
        assert!(refused("-90", "-").contains("only one of the two lists"));
        assert!(refused("-90 ", "").contains("a row has 3 cells, not 2"));
        assert!(refused("tile 3_4", "tile 3_5").contains("not the text of the tile 3_4"));
        assert!(refused("192 155", "192 -100").contains("has to be above"));
        assert!(refused("lowest", "").contains("\"lowest\""));
        let holes = text().replace("-90 -80 -70", "-90 - -70").replace("-100 -95 -94", "-100 - -94");
        assert!(from_text(&holes, &tile()).unwrap_err().to_string().contains("row 2 has cells without data"));
        assert!(from_text(&format!("{}\nmore", text()), &tile()).is_err());
    }
}
