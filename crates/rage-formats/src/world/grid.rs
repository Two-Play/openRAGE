//! Grids of values as text: a line per row of cells, the northernmost first, as on a map.

/// What stands for a cell without a value.
const NONE: &str = "-";

/// Appends the values of `cells` (by rows, the southernmost first).
pub(crate) fn push<T>(out: &mut String, cells: &[Option<T>], width: usize, show: impl Fn(&T) -> String) {
    for row in cells.chunks(width).rev() {
        let words: Vec<String> = row.iter().map(|c| c.as_ref().map_or_else(|| NONE.into(), &show)).collect();
        out.push_str(&words.join(" "));
        out.push('\n');
    }
}

/// A line of a text that says something, with its number.
pub(crate) type Line<'a> = (usize, Vec<&'a str>);

/// The words of a line in front of its comment, which starts with `#` as a word of its own.
fn words(line: &str) -> Vec<&str> {
    let comment = if line.trim_start().starts_with('#') { 0 } else { line.find(" #").unwrap_or(line.len()) };
    line[..comment].split_whitespace().collect()
}

/// The lines of a text without comments and empty ones.
pub(crate) fn lines(text: &str) -> impl Iterator<Item = Line<'_>> {
    text.lines().zip(1..).map(|(line, n)| (n, words(line))).filter(|(_, words)| !words.is_empty())
}

/// The next `height` lines as rows of `width` cells, the southernmost first; `None` for a cell without a value.
pub(crate) fn read<'a>(
    lines: &mut impl Iterator<Item = Line<'a>>,
    width: usize,
    height: usize,
) -> Result<Vec<Option<&'a str>>, String> {
    let mut rows = Vec::with_capacity(height);
    for _ in 0..height {
        let (n, words) = lines.next().ok_or_else(|| format!("there have to be {height} rows of cells"))?;
        if words.len() != width {
            return Err(format!("line {n}: a row has {width} cells, not {}", words.len()));
        }
        rows.push(words);
    }
    Ok(rows.into_iter().rev().flatten().map(|w| (w != NONE).then_some(w)).collect())
}

/// A number of a text; not one that is infinite or none.
pub(crate) fn number(word: &str) -> Result<f32, String> {
    let number = word.parse::<f32>().ok().filter(|v| v.is_finite());
    number.ok_or_else(|| format!("{word:?} is not a number"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grid_has_north_up_and_reads_back() {
        let cells = [Some(1), None, Some(3), Some(4)];
        let mut text = String::from("# a comment\n\n");
        push(&mut text, &cells, 2, i32::to_string);
        assert!(text.ends_with("\n3 4\n1 -\n"));
        assert_eq!(read(&mut lines(&text), 2, 2).unwrap(), [Some("1"), None, Some("3"), Some("4")]);
        assert_eq!(read(&mut lines(&text), 3, 2).unwrap_err(), "line 3: a row has 3 cells, not 2");
        assert_eq!(read(&mut lines(&text), 2, 3).unwrap_err(), "there have to be 3 rows of cells");
    }

    #[test]
    fn only_finite_numbers_are_numbers() {
        assert_eq!(number("-1.5"), Ok(-1.5));
        assert!(number("NaN").is_err() && number("inf").is_err() && number("x").is_err());
    }
}
