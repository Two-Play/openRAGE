//! Mask tiles as text, and written anew.

use std::fmt::Write;

use super::{FULL, HEADER, Header, LINE, Mask, MskError, header, invalid, parse};
use crate::world::grid;

/// The highest value the game's tiles have.
const HIGHEST: f32 = 512.0;

const TEXT_HEADER: &str = "\
# A mask tile of GTA VI: a number per cell, 0 to 512. What the numbers mean is not known.
# The first row is the northernmost, a row goes from west to east. A - is a cell the file leaves out; it counts as 0.
";

impl Mask {
    /// The value of a stored cell as the text has it. The game's are whole numbers, but for the last digits.
    fn show(&self, stored: u16) -> String {
        format!("{}", (f64::from(self.value_of(stored)) * 100.0).round() / 100.0)
    }

    /// The tile as text, see [`from_text`].
    pub fn to_text(&self) -> String {
        let mut out = String::from(TEXT_HEADER);
        // Writing to a string does not fail.
        let _ = writeln!(out, "\ncells {} {}", self.width, self.height);
        grid::push(&mut out, &self.cells, self.width, |s| self.show(*s));
        out
    }

    /// What is stored for a value; `None` if it is above the highest one the weights allow.
    fn stored_for(&self, value: f32) -> Option<u16> {
        let [low, high] = self.weights.map(|w| w * FULL);
        let part = if low == high { return (value == low).then_some(0) } else { (value - low) / (high - low) };
        // (A hair above 1 is the last digit of the weight.)
        (-1e-4..=1.0001).contains(&part).then(|| (part * FULL).round() as u16)
    }
}

/// The weights for values up to `highest`, the one that is 0 staying so.
fn weights_for(old: [f32; 2], highest: f32) -> [f32; 2] {
    if old[0] != 0.0 { [highest / FULL, 0.0] } else { [0.0, highest / FULL] }
}

/// The tile a text stands for.
fn read_text(text: &str, old: &Mask) -> Result<Mask, String> {
    let mut lines = grid::lines(text);
    let title = lines.next().map(|(_, words)| words.join(" "));
    if title != Some(format!("cells {} {}", old.width, old.height)) {
        return Err(format!("this is not the text of a tile of {} by {} cells", old.width, old.height));
    }
    let words = grid::read(&mut lines, old.width, old.height)?;
    if let Some((n, words)) = lines.next() {
        return Err(format!("line {n}: {} does not belong here", words[0]));
    }
    // A value that is written as before is stored as before.
    let same = |i: usize, word: &str| old.cells[i].filter(|s| old.show(*s) == word);
    let mut values = Vec::with_capacity(words.len());
    let mut highest = 0.0f32;
    let mut fits = true;
    for (i, word) in words.iter().enumerate() {
        let value = word.map(grid::number).transpose()?;
        if let Some(v) = value.filter(|v| !(0.0..=HIGHEST).contains(v)) {
            return Err(format!("{v} is not between 0 and {HIGHEST}"));
        }
        highest = highest.max(value.unwrap_or(0.0));
        fits &= word.is_none_or(|w| same(i, w).is_some()) || value.is_none_or(|v| old.stored_for(v).is_some());
        values.push(value);
    }
    let mut new = old.clone();
    if !fits {
        new.weights = weights_for(old.weights, highest);
    }
    let stored = |(i, value): (usize, &Option<f32>)| {
        let value = (*value)?;
        let kept = words[i].and_then(|w| same(i, w)).filter(|_| fits);
        // (Every value is at most `highest`, so it has a place.)
        kept.or_else(|| new.stored_for(value))
    };
    let cells = values.iter().enumerate().map(stored).collect();
    new.cells = cells;
    Ok(new)
}

/// The stored cells of a line, at most two runs of them: the smallest gaps are filled up with cells of the value 0.
fn runs(cells: &[bool]) -> [(usize, usize); 2] {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for (i, _) in cells.iter().enumerate().filter(|(_, stored)| **stored) {
        match runs.last_mut() {
            Some(last) if last.1 == i => last.1 = i + 1,
            _ => runs.push((i, i + 1)),
        }
    }
    let gaps = runs.windows(2).enumerate().map(|(i, pair)| (pair[1].0 - pair[0].1, i));
    let Some(end) = runs.last().map(|r| r.1) else { return [(0, 0), (cells.len(), cells.len())] };
    let start = runs[0].0;
    // The widest gap is what two runs leave out.
    match gaps.max() {
        Some((_, i)) => [(start, runs[i].1), (runs[i + 1].0, end)],
        None => [(start, end), (cells.len(), cells.len())],
    }
}

/// The table of the lines and the stored cells of a tile whose stored cells are not those of the original.
fn body(mask: &Mask, place: &Header) -> (std::ops::Range<usize>, Vec<u8>, Vec<u8>) {
    let zero = mask.stored_for(0.0).unwrap_or(0);
    let lines = if mask.by_columns { mask.width } else { mask.height };
    let cell = |line: usize, i: usize| mask.cells[place.cell(line, i)];
    let has_cells = |line: &usize| (0..place.length()).any(|i| cell(*line, i).is_some());
    let first = (0..lines).find(has_cells).unwrap_or(0);
    let end = (0..lines).rfind(has_cells).map_or(first, |last| last + 1);
    let (mut table, mut stored) = (Vec::new(), Vec::new());
    for line in first..end {
        let present: Vec<bool> = (0..place.length()).map(|i| cell(line, i).is_some()).collect();
        for (start, end) in runs(&present) {
            // (A tile's side is at most `MAX_SIDE`.)
            table.extend((start as u16).to_le_bytes());
            table.extend((end as u16).to_le_bytes());
            table.extend((stored.len() as i32 / 2 - start as i32).to_le_bytes());
            stored.extend((start..end).flat_map(|i| cell(line, i).unwrap_or(zero).to_le_bytes()));
        }
    }
    (first..end, table, stored)
}

/// The original with other values in the cells it stores.
fn with_values(mask: &Mask, place: &Header, original: &[u8]) -> Result<Vec<u8>, MskError> {
    let mut out = original.to_vec();
    let cells = HEADER + (place.end - place.first) * LINE;
    for line in place.first..place.end {
        for run in [0, 8] {
            let at = HEADER + (line - place.first) * LINE + run;
            let number = |i: usize| usize::from(u16::from_le_bytes([original[at + i], original[at + i + 1]]));
            let offset = i32::from_le_bytes([original[at + 4], original[at + 5], original[at + 6], original[at + 7]]);
            for i in number(0)..number(2) {
                let value = mask.cells[place.cell(line, i)].ok_or_else(|| invalid("a cell is missing"))?;
                let at = usize::try_from(i as i64 + i64::from(offset)).map_err(|_| invalid("a run before the list"))?;
                let at = cells + at * 2;
                out.get_mut(at..at + 2)
                    .ok_or_else(|| invalid("a run behind the list"))?
                    .copy_from_slice(&value.to_le_bytes());
            }
        }
    }
    Ok(out)
}

/// The file of `new`, which has the size and the direction of the tile `original` (`old`).
fn write(new: &Mask, old: &Mask, original: &[u8]) -> Result<Vec<u8>, MskError> {
    let place = header(original)?;
    let same_cells = new.cells.iter().zip(&old.cells).all(|(a, b)| a.is_some() == b.is_some());
    let mut out = if same_cells {
        with_values(new, &place, original)?
    } else {
        let (lines, table, stored) = body(new, &place);
        let mut out = original[..HEADER].to_vec();
        out[16..18].copy_from_slice(&(lines.start as u16).to_le_bytes());
        out[18..20].copy_from_slice(&(lines.end as u16).to_le_bytes());
        out[28..32].copy_from_slice(&(stored.len() as u32 / 2).to_le_bytes());
        out.extend(table);
        out.extend(stored);
        out
    };
    out[20..24].copy_from_slice(&new.weights[0].to_le_bytes());
    out[24..28].copy_from_slice(&new.weights[1].to_le_bytes());
    Ok(out)
}

/// Whether two tiles have the same values, a cell that is left out being 0.
fn same_values(a: &Mask, b: &Mask) -> bool {
    let value = |m: &Mask, i: usize| m.cells[i].map_or_else(|| "0".to_owned(), |s| m.show(s));
    (0..a.cells.len()).all(|i| value(a, i) == value(b, i))
}

/// The tile with what `text` (from [`Mask::to_text`], changed) says; `None` if that is what it says already.
pub fn from_text(text: &str, original: &[u8]) -> Result<Option<Vec<u8>>, MskError> {
    let old = parse(original)?;
    let new = read_text(text, &old).map_err(invalid)?;
    if new == old {
        return Ok(None);
    }
    let file = write(&new, &old, original)?;
    // (A second look at what the game will get.)
    if !same_values(&parse(&file)?, &new) {
        return Err(invalid("the written tile does not read back the same"));
    }
    Ok(Some(file))
}

#[cfg(test)]
mod tests {
    use super::super::tests::{TENTH, tile};
    use super::*;

    fn text(file: &[u8]) -> String {
        parse(file).unwrap().to_text()
    }

    #[test]
    fn a_tile_reads_as_text_and_the_text_changes_nothing() {
        for (flags, weights) in [(0, [0.0, TENTH]), (1, [0.0, TENTH]), (2, [TENTH, 0.0]), (3, [TENTH, 0.0])] {
            let file = tile(flags, weights);
            assert_eq!(from_text(&text(&file), &file).unwrap(), None);
        }
        let shown = text(&tile(0, [0.0, TENTH]));
        assert_eq!(shown.strip_prefix(TEXT_HEADER).unwrap(), "\ncells 4 3\n- 2 4 -\n0 - - 10\n- - - -\n");
    }

    #[test]
    fn a_changed_value_changes_nothing_else() {
        let file = tile(0, [0.0, TENTH]);
        let changed = from_text(&text(&file).replace("- 2 4 -", "- 6 4 -"), &file).unwrap().unwrap();
        let mut expected = file.clone();
        let at = file.len() - 4;
        expected[at..at + 2].copy_from_slice(&39321u16.to_le_bytes());
        assert_eq!(changed, expected);
        assert_eq!(from_text(&text(&file), &changed).unwrap().unwrap(), file);
    }

    #[test]
    fn a_higher_value_gets_another_weight() {
        for (flags, weights) in [(0, [0.0, TENTH]), (3, [TENTH, 0.0])] {
            let file = tile(flags, weights);
            let wanted = text(&file).replace("10", "512");
            let changed = from_text(&wanted, &file).unwrap().unwrap();
            assert_eq!(text(&changed), wanted);
            assert_eq!(parse(&changed).unwrap().weights.map(|w| w == 0.0), weights.map(|w| w == 0.0));
        }
    }

    #[test]
    fn other_cells_can_be_stored() {
        for flags in [0, 1] {
            let file = tile(flags, [0.0, TENTH]);
            let (from, to) = if flags == 0 { ("- - - -", "8 - 8 -") } else { ("- 0 -", "- 0 8") };
            let wanted = text(&file).replacen(from, to, 1);
            assert_ne!(wanted, text(&file));
            assert_eq!(text(&from_text(&wanted, &file).unwrap().unwrap()), wanted);
        }
        // Three runs in a line: the smallest gap gets zeros.
        let (file, wide) = (tile(0, [0.0, TENTH]), [true, false, true, false, false, true]);
        assert_eq!(runs(&wide), [(0, 3), (5, 6)]);
        assert_eq!(runs(&[false; 4]), [(0, 0), (4, 4)]);
        let empty = text(&file).replace("- 2 4 -", "- - - -").replace("0 - - 10", "- - - -");
        let gone = from_text(&empty, &file).unwrap().unwrap();
        assert_eq!((gone.len(), parse(&gone).unwrap().stored()), (HEADER, 0));
        assert_eq!(text(&from_text(&text(&file), &gone).unwrap().unwrap()), text(&file));
    }

    #[test]
    fn what_a_tile_cannot_hold_is_refused() {
        let file = tile(0, [0.0, TENTH]);
        let refused = |from: &str, to: &str| from_text(&text(&file).replace(from, to), &file).unwrap_err().to_string();
        assert!(refused("10", "513").contains("513 is not between 0 and 512"));
        assert!(refused("10", "-1").contains("-1 is not between 0 and 512"));
        assert!(refused("10", "mud").contains("\"mud\" is not a number"));
        assert!(refused("cells 4 3", "cells 3 4").contains("a tile of 4 by 3 cells"));
        assert!(refused("- 2 4 -", "- 2 4").contains("a row has 4 cells, not 3"));
        assert!(from_text(&format!("{}\n1", text(&file)), &file).is_err());
    }
}
