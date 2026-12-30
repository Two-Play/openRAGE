//! Streaming lists (`.srl`) of GTA IV and GTA V: which models a cutscene has loaded at each step, so that the camera never shows
//! one that is missing. Read and written, also as text.
//!
//! Two lists after each other, first what is loaded and then what is let go again. A list: u32 number of files, their
//! hashes (of the name without its extension), u32 number of places, and for every step where its files start in the
//! list; the last place is the end of the list. Checked on all five files of GTA IV and its episodes, and on two of the
//! three GTA V has, whose numbers are big endian (the third is XML text). How long a step is does not say the file.

use std::fmt::Write;

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct SrlError(String);

fn bad(msg: impl Into<String>) -> SrlError {
    SrlError(msg.into())
}

/// More than any file has.
const MAX_STEPS: usize = 100_000;

/// The hashes of the files of one step.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Step {
    pub load: Vec<u32>,
    pub release: Vec<u32>,
}

/// How the numbers of a file are stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    /// GTA IV.
    Little,
    /// GTA V.
    Big,
}

impl Order {
    fn read(self, bytes: [u8; 4]) -> u32 {
        match self {
            Self::Little => u32::from_le_bytes(bytes),
            Self::Big => u32::from_be_bytes(bytes),
        }
    }

    fn bytes(self, number: u32) -> [u8; 4] {
        match self {
            Self::Little => number.to_le_bytes(),
            Self::Big => number.to_be_bytes(),
        }
    }
}

/// A list of `u32` numbers with their count before them.
fn numbers(data: &mut &[u8], order: Order) -> Result<Vec<u32>, SrlError> {
    let short = || bad("the file ends too early");
    let (count, rest) = data.split_first_chunk::<4>().ok_or_else(short)?;
    let size = (order.read(*count) as usize).checked_mul(4).ok_or_else(short)?;
    let (list, rest) = rest.split_at_checked(size).ok_or_else(short)?;
    *data = rest;
    Ok(list.as_chunks::<4>().0.iter().map(|b| order.read(*b)).collect())
}

/// The files of every step of one list.
fn list(data: &mut &[u8], order: Order) -> Result<Vec<Vec<u32>>, SrlError> {
    let (files, places) = (numbers(data, order)?, numbers(data, order)?);
    let whole = places.first() == Some(&0) && places.last().is_some_and(|p| *p as usize == files.len());
    if !whole || !places.is_sorted() {
        return Err(bad("the places of the steps do not fit the list"));
    }
    Ok(places.windows(2).map(|w| files[w[0] as usize..w[1] as usize].to_vec()).collect())
}

/// The steps of a file, and how its numbers are stored: a file read the wrong way round does not fit.
pub fn parse(data: &[u8]) -> Result<(Vec<Step>, Order), SrlError> {
    let little = steps(data, Order::Little).map(|steps| (steps, Order::Little));
    little.or_else(|e| steps(data, Order::Big).map(|steps| (steps, Order::Big)).map_err(|_| e))
}

fn steps(mut data: &[u8], order: Order) -> Result<Vec<Step>, SrlError> {
    let (load, release) = (list(&mut data, order)?, list(&mut data, order)?);
    if load.len() != release.len() || !data.is_empty() {
        return Err(bad("the two lists do not fit each other"));
    }
    Ok(load.into_iter().zip(release).map(|(load, release)| Step { load, release }).collect())
}

pub fn write(steps: &[Step], order: Order) -> Vec<u8> {
    let mut out = Vec::new();
    for files in [|s: &Step| &s.load, |s: &Step| &s.release] as [fn(&Step) -> &Vec<u32>; 2] {
        let mut places = vec![0u32];
        let mut hashes = Vec::new();
        for step in steps {
            hashes.extend_from_slice(files(step));
            places.push(hashes.len() as u32);
        }
        for numbers in [hashes, places] {
            out.extend(order.bytes(numbers.len() as u32));
            out.extend(numbers.iter().flat_map(|n| order.bytes(*n)));
        }
    }
    out
}

const TEXT_HEADER: &str = "\
# A streaming list (.srl). Put it back with `openrage text FILE --import`.
# What a cutscene loads and lets go of again at its steps: `step NUMBER`, then `load NAME` and `release NAME`.
# Names are those of files without the extension; a name that is not known is a number (0x...).
# Steps where nothing happens are left out; `steps` is how many there are.
";

/// The list as text ([`from_text`] reads it); `name` finds the name for a hash.
pub fn to_text(steps: &[Step], name: impl Fn(u32) -> Option<String>) -> String {
    let show = |hash: &u32| name(*hash).unwrap_or_else(|| format!("0x{hash:08x}"));
    let mut out = String::from(TEXT_HEADER);
    // Writing to a string does not fail.
    let _ = writeln!(out, "\nsteps {}", steps.len());
    for (i, step) in steps.iter().enumerate().filter(|(_, s)| **s != Step::default()) {
        let _ = writeln!(out, "\nstep {i}");
        step.load.iter().for_each(|h| _ = writeln!(out, "  load {}", show(h)));
        step.release.iter().for_each(|h| _ = writeln!(out, "  release {}", show(h)));
    }
    out
}

/// Reads the text form; `hash` is the game's hash of a name.
pub fn from_text(text: &str, hash: impl Fn(&str) -> u32) -> Result<Vec<Step>, SrlError> {
    let mut steps: Vec<Step> = Vec::new();
    let mut current = None;
    for (i, line) in text.lines().enumerate() {
        let words: Vec<&str> = line.split_whitespace().collect();
        if words.first().is_some_and(|w| !w.starts_with('#')) {
            text_line(&words, &mut steps, &mut current, &hash)
                .map_err(|what| bad(format!("line {}: {what}", i + 1)))?;
        }
    }
    if steps.is_empty() { Err(bad("the number of steps is missing")) } else { Ok(steps) }
}

fn text_line(
    words: &[&str],
    steps: &mut Vec<Step>,
    current: &mut Option<usize>,
    hash: &impl Fn(&str) -> u32,
) -> Result<(), String> {
    let [what, value] = words else { return Err("expected a word and a name or number".into()) };
    let number = || value.parse::<usize>().map_err(|_| format!("{value:?} is not a number"));
    match *what {
        "steps" if steps.is_empty() => {
            let count = Some(number()?).filter(|n| (1..=MAX_STEPS).contains(n));
            steps.resize(count.ok_or_else(|| format!("{value} steps are not possible"))?, Step::default());
        }
        "step" => {
            let step = number()?;
            if step >= steps.len() {
                return Err(format!("step {step} of {}: they count from 0", steps.len()));
            }
            *current = Some(step);
        }
        "load" | "release" => {
            let step = &mut steps[current.ok_or("this is not in a step")?];
            let file = match value.strip_prefix("0x") {
                Some(digits) => u32::from_str_radix(digits, 16).map_err(|_| format!("{value:?} is not a hash"))?,
                None => hash(value),
            };
            if *what == "load" { step.load.push(file) } else { step.release.push(file) }
        }
        _ => return Err(format!("{what:?} is not known here")),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use rage_core::hash::joaat;

    use super::*;

    fn sample() -> Vec<Step> {
        let (car, tree) = (joaat("turismo"), 0x1234_5678);
        vec![
            Step { load: vec![car, tree], release: vec![] },
            Step::default(),
            Step { load: vec![car], release: vec![tree, car] },
        ]
    }

    #[test]
    fn files_and_texts_read_back_as_written() {
        let file = write(&sample(), Order::Little);
        assert_eq!(file.len(), 4 * (1 + 3 + 1 + 4 + 1 + 2 + 1 + 4));
        assert_eq!(parse(&file).unwrap(), (sample(), Order::Little));
        // GTA V's: the same numbers the other way round.
        let big = write(&sample(), Order::Big);
        assert!(big.chunks(4).eq(file.chunks(4).map(|n| [n[3], n[2], n[1], n[0]])));
        assert_eq!(parse(&big).unwrap(), (sample(), Order::Big));
        let text = to_text(&sample(), |h| (h == joaat("turismo")).then(|| "turismo".to_owned()));
        let steps = "steps 3\n\nstep 0\n  load turismo\n  load 0x12345678\n\nstep 2\n  load turismo\n  \
                     release 0x12345678\n  release turismo\n";
        assert_eq!(text.strip_prefix(TEXT_HEADER).unwrap().trim_start(), steps);
        assert_eq!(from_text(&text, joaat).unwrap(), sample());
    }

    #[test]
    fn what_does_not_fit_is_refused() {
        let file = write(&sample(), Order::Little);
        assert!(parse(&file[..file.len() - 1]).is_err());
        assert!(parse(&[&file[..], &[0]].concat()).is_err());
        let mut broken = file.clone();
        broken[20] = 9; // Where the second step starts.
        assert!(parse(&broken).unwrap_err().to_string().contains("places"));
        let refused = |text: &str| from_text(text, joaat).unwrap_err().to_string();
        assert!(refused("").contains("number of steps"));
        assert!(refused("steps 0").contains("line 1: 0 steps"));
        assert!(refused("steps 2\nstep 2").contains("line 2: step 2 of 2"));
        assert!(refused("steps 2\nload a").contains("not in a step"));
        assert!(refused("steps 2\nstep 0\nload 0xg").contains("not a hash"));
        assert!(refused("steps 2\nstep 0\nkeep a").contains("\"keep\""));
    }
}
