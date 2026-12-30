//! GTA IV control maps (`common/data/Controls/default0.cfg` to `default2.cfg`): the keys, buttons and axes the game's
//! actions are bound to before a player changes them. Read and written as text.
//!
//! Maps after each other, each `CMAP`, u32 version (1), u32 number of actions, and per action three u32: what kind of
//! input it is, which one of that kind, and which device (0 in all of the game's files). Which action a place in a map
//! stands for is only known to the program.
//!
//! The kinds follow from the last map, where the four directions of a menu are bound to the arrow keys (200, 208, 203,
//! 205 as DirectInput counts them) and to the directional pad (`0x1000`, `0x4000`, `0x8000`, `0x2000`).

use std::fmt::Write;

const MAGIC: &[u8; 4] = b"CMAP";
const VERSION: u32 = 1;

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct ControlsError(String);

fn bad(msg: impl Into<String>) -> ControlsError {
    ControlsError(msg.into())
}

/// The kinds of input the game's files have, by their number.
const KINDS: [(u32, &str); 4] = [(0, "key"), (3, "mouse-button"), (6, "pad-button"), (9, "pad-axis")];

/// What an action is bound to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Input {
    pub kind: u32,
    pub value: u32,
    pub device: u32,
}

/// The actions of one map.
pub type Map = Vec<Input>;

fn take_u32(data: &mut &[u8]) -> Result<u32, ControlsError> {
    let (word, rest) = data.split_first_chunk::<4>().ok_or_else(|| bad("the file ends too early"))?;
    *data = rest;
    Ok(u32::from_le_bytes(*word))
}

pub fn parse(mut data: &[u8]) -> Result<Vec<Map>, ControlsError> {
    let mut maps = Vec::new();
    while !data.is_empty() {
        data = data.strip_prefix(MAGIC).ok_or_else(|| bad("not a control map"))?;
        let version = take_u32(&mut data)?;
        if version != VERSION {
            return Err(bad(format!("a control map of unknown version {version}")));
        }
        let count = take_u32(&mut data)? as usize;
        if count > data.len() / 12 {
            return Err(bad("the file ends too early"));
        }
        let input =
            |data: &mut &[u8]| Ok(Input { kind: take_u32(data)?, value: take_u32(data)?, device: take_u32(data)? });
        maps.push((0..count).map(|_| input(&mut data)).collect::<Result<Map, ControlsError>>()?);
    }
    if maps.is_empty() { Err(bad("not a control map")) } else { Ok(maps) }
}

pub fn write(maps: &[Map]) -> Vec<u8> {
    let mut out = Vec::new();
    for map in maps {
        out.extend(MAGIC);
        out.extend([VERSION, map.len() as u32].iter().flat_map(|n| n.to_le_bytes()));
        out.extend(map.iter().flat_map(|i| [i.kind, i.value, i.device]).flat_map(u32::to_le_bytes));
    }
    out
}

const TEXT_HEADER: &str = "\
# GTA IV control maps (.cfg): what the game's actions are bound to before a player changes them.
# A line per action. Which action it is depends on its place, so lines cannot be added, removed or moved.
# key: a key as DirectInput counts them (28 Enter, 200 up, 208 down, 203 left, 205 right).
# pad-button: 0x1000 up, 0x4000 down, 0x8000 left, 0x2000 right; pad-axis: a stick's axis; mouse-button.
";

/// The maps as text ([`from_text`] reads it).
pub fn to_text(maps: &[Map]) -> String {
    let mut out = String::from(TEXT_HEADER);
    // Writing to a string does not fail.
    for map in maps {
        out.push_str("\nmap\n");
        for input in map {
            let _ = match KINDS.iter().find(|(kind, _)| *kind == input.kind) {
                Some((_, name)) => write!(out, "  {name}"),
                None => write!(out, "  kind-{}", input.kind),
            };
            let _ = if input.kind == 6 { write!(out, " {:#x}", input.value) } else { write!(out, " {}", input.value) };
            if input.device != 0 {
                let _ = write!(out, " device {}", input.device);
            }
            out.push('\n');
        }
    }
    out
}

fn number(word: &str) -> Result<u32, String> {
    let read = match word.strip_prefix("0x") {
        Some(digits) => u32::from_str_radix(digits, 16),
        None => word.parse(),
    };
    read.map_err(|_| format!("{word:?} is not a number"))
}

fn input(words: &[&str]) -> Result<Input, String> {
    let (kind, value, device) = match words {
        [kind, value] => (kind, value, 0),
        [kind, value, "device", device] => (kind, value, number(device)?),
        _ => return Err("expected a kind of input and a number".into()),
    };
    let known = KINDS.iter().find(|(_, name)| name == kind).map(|(number, _)| *number);
    let other = || kind.strip_prefix("kind-").and_then(|n| n.parse().ok());
    let kind = known.or_else(other).ok_or_else(|| format!("{kind:?} is not a kind of input"))?;
    Ok(Input { kind, value: number(value)?, device })
}

/// Reads the text form of the maps in `original`, which have to keep their numbers of actions.
pub fn from_text(text: &str, original: &[Map]) -> Result<Vec<Map>, ControlsError> {
    let mut maps: Vec<Map> = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let words: Vec<&str> = line.split_whitespace().take_while(|w| !w.starts_with('#')).collect();
        let at = |what: String| bad(format!("line {}: {what}", i + 1));
        match (&words[..], maps.last_mut()) {
            ([], _) => {}
            (["map"], _) => maps.push(Map::new()),
            (words, Some(map)) => map.push(input(words).map_err(at)?),
            (_, None) => return Err(at("this is not in a map".into())),
        }
    }
    if maps.len() != original.len() {
        return Err(bad(format!("{} maps instead of {}", maps.len(), original.len())));
    }
    for (i, (new, old)) in maps.iter().zip(original).enumerate() {
        if new.len() != old.len() {
            return Err(bad(format!("map {} has {} actions instead of {}", i + 1, new.len(), old.len())));
        }
    }
    Ok(maps)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<Map> {
        let input = |kind, value, device| Input { kind, value, device };
        vec![vec![input(0, 200, 0), input(6, 0x1000, 0)], vec![input(9, 2, 1), input(3, 1, 0), input(5, 7, 0)]]
    }

    #[test]
    fn files_and_texts_read_back_as_written() {
        let file = write(&sample());
        assert_eq!((&file[..12], file.len()), (&b"CMAP\x01\0\0\0\x02\0\0\0"[..], 24 + 5 * 12));
        assert_eq!(parse(&file).unwrap(), sample());
        let text = to_text(&sample());
        let maps = "map\n  key 200\n  pad-button 0x1000\n\nmap\n  pad-axis 2 device 1\n  mouse-button 1\n  kind-5 7\n";
        assert_eq!(text.strip_prefix(TEXT_HEADER).unwrap().trim_start(), maps);
        assert_eq!(from_text(&text, &sample()).unwrap(), sample());
        let changed = from_text(&text.replace("key 200", "key 17 # W"), &sample()).unwrap();
        assert_eq!(changed[0][0], Input { kind: 0, value: 17, device: 0 });
    }

    #[test]
    fn what_does_not_fit_is_refused() {
        let file = write(&sample());
        assert!(parse(&file[..file.len() - 1]).is_err());
        assert!(parse(&[&file[..], &[0]].concat()).is_err());
        assert!(parse(b"").is_err() && parse(b"key = 3").is_err());
        let mut newer = file;
        newer[4] = 2;
        assert!(parse(&newer).unwrap_err().to_string().contains("version 2"));
        let text = to_text(&sample());
        let refused = |text: &str| from_text(text, &sample()).unwrap_err().to_string();
        assert!(refused("key 1").contains("line 1: this is not in a map"));
        assert!(refused("map\nlever 1").contains("line 2: \"lever\""));
        assert!(refused("map\nkey W").contains("not a number"));
        assert!(refused("map\nkey").contains("expected"));
        assert!(refused("map\nkey 1").contains("1 maps instead of 2"));
        assert!(refused(&text.replace("  key 200\n", "")).contains("map 1 has 1 actions instead of 2"));
    }
}
