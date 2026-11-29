//! The entries of sound files (`*.dat54.rel`).
//!
//! A sound starts with its type byte and a u32 of flags. Unless the flags are
//! `0xAAAAAAAA` ("nothing set"), each set bit stands for one optional field
//! that follows, in bit order; [`HEADER`] lists them with their sizes. The
//! sizes were solved from the game's files (sound types of a fixed size give
//! one equation per sound) and hold for every sound in them. The names follow
//! the community's naming; volume, pitch, pan, the delays and the filters
//! agree with the values found, the others could not be checked. Bit 1 is
//! not known by name; bits 30 and 31 never occur.
//!
//! After the header comes what the type needs. The types decoded here are
//! those whose layout the files settle: their length always matches, and
//! their references sit where the file's own reference tables say.

use rage_core::bytes::Cursor;

use super::describe::{Field, field};
use super::{Entry, Rel};

/// "No optional field is set."
const NO_FLAGS: u32 = 0xAAAA_AAAA;

#[derive(Clone, Copy)]
enum Fmt {
    Hex32,
    U8,
    U16,
    I16,
    I32,
    Hash,
}

/// The optional header fields by flag bit.
const HEADER: [(&str, Fmt); 30] = [
    ("Flags", Fmt::Hex32),
    ("Unnamed (bit 1)", Fmt::U16),
    ("Volume", Fmt::I16),
    ("Volume variance", Fmt::U16),
    ("Pitch", Fmt::I16),
    ("Pitch variance", Fmt::U16),
    ("Pan", Fmt::U16),
    ("Pan variance", Fmt::U16),
    ("Pre-delay", Fmt::U16),
    ("Pre-delay variance", Fmt::U16),
    ("Start offset", Fmt::I32),
    ("Start offset variance", Fmt::I32),
    ("Attack time", Fmt::U16),
    ("Release time", Fmt::U16),
    ("Doppler factor", Fmt::U16),
    ("Category", Fmt::Hash),
    ("Low-pass cutoff", Fmt::U16),
    ("Low-pass cutoff variance", Fmt::U16),
    ("High-pass cutoff", Fmt::U16),
    ("High-pass cutoff variance", Fmt::U16),
    ("Volume curve", Fmt::Hash),
    ("Volume curve scale", Fmt::I16),
    ("Volume curve plateau", Fmt::U8),
    ("Speaker mask", Fmt::U8),
    ("Effect route", Fmt::U8),
    ("Pre-delay variable", Fmt::Hash),
    ("Start offset variable", Fmt::Hash),
    ("Small reverb send", Fmt::U16),
    ("Medium reverb send", Fmt::U16),
    ("Large reverb send", Fmt::U16),
];

fn i16_of(c: &mut Cursor) -> Option<i16> {
    c.u16().map(|v| v as i16)
}

fn read(rel: &Rel, c: &mut Cursor, fmt: Fmt) -> Option<String> {
    match fmt {
        Fmt::Hex32 => c.u32().map(|v| format!("0x{v:08X}")),
        Fmt::U8 => c.u8().map(|v| v.to_string()),
        Fmt::U16 => c.u16().map(|v| v.to_string()),
        Fmt::I16 => i16_of(c).map(|v| v.to_string()),
        Fmt::I32 => c.i32().map(|v| v.to_string()),
        Fmt::Hash => c.u32().map(|v| hash_text(rel, v)),
    }
}

/// A hash as its name; 0 is "nothing".
fn hash_text(rel: &Rel, hash: u32) -> String {
    if hash == 0 { "(none)".to_owned() } else { rel.name_of(hash) }
}

/// The fields of a sound's header; leaves the cursor at the type's own data.
fn header(rel: &Rel, c: &mut Cursor) -> Option<Vec<Field>> {
    c.skip(1)?;
    let flags = c.u32()?;
    let mut fields = vec![field("Header flags", format!("0x{flags:08X}"))];
    if flags == NO_FLAGS {
        return Some(fields);
    }
    if flags >> HEADER.len() != 0 {
        return None;
    }
    for (bit, (name, fmt)) in HEADER.iter().enumerate() {
        if flags >> bit & 1 != 0 {
            fields.push(field(name, read(rel, c, *fmt)?));
        }
    }
    Some(fields)
}

type Body = fn(&Rel, &mut Cursor) -> Option<Vec<Field>>;

/// The types whose own data is decoded.
const BODIES: &[(u8, Body)] = &[
    (1, looping),
    (5, on_stop),
    (6, wrapper),
    (7, counted_sounds),
    (8, streaming),
    (12, simple),
    (13, counted_sounds),
    (14, randomized),
    (22, switch),
    (32, sound_set),
    (34, sound_set_list),
    (35, hash_list),
];

/// The header fields of a sound, and its own fields when its type is decoded
/// (then every byte of the entry is accounted for).
pub(super) fn describe(rel: &Rel, entry: &Entry) -> (Vec<Field>, bool) {
    let bytes = rel.bytes(entry);
    let mut c = Cursor::new(bytes);
    let Some(mut fields) = header(rel, &mut c) else { return (Vec::new(), false) };
    let body = BODIES.iter().find(|(t, _)| Some(*t) == bytes.first().copied());
    let Some((_, decode)) = body else { return (fields, false) };
    match decode(rel, &mut c) {
        Some(own) if c.remaining() == 0 => {
            fields.extend(own);
            (fields, true)
        }
        _ => (fields, false),
    }
}

fn sound(rel: &Rel, c: &mut Cursor, name: &str) -> Option<Field> {
    Some(field(name, hash_text(rel, c.u32()?)))
}

/// `count` sounds, numbered from 1.
fn sounds(rel: &Rel, c: &mut Cursor, count: usize) -> Option<Vec<Field>> {
    if count > c.remaining() / 4 {
        return None;
    }
    let mut out = vec![field("Sounds", count.to_string())];
    for i in 0..count {
        out.push(sound(rel, c, &format!("Sound {}", i + 1))?);
    }
    Some(out)
}

/// A byte with the count, then that many sounds (sequential and multitrack sounds).
fn counted_sounds(rel: &Rel, c: &mut Cursor) -> Option<Vec<Field>> {
    let count = c.u8()? as usize;
    sounds(rel, c, count)
}

fn looping(rel: &Rel, c: &mut Cursor) -> Option<Vec<Field>> {
    Some(vec![
        field("Loop count", i16_of(c)?.to_string()),
        field("Unnamed (+2)", i16_of(c)?.to_string()),
        field("Unnamed (+4)", i16_of(c)?.to_string()),
        sound(rel, c, "Sound")?,
        field("Unnamed (+10)", format!("0x{:08X}", c.u32()?)),
    ])
}

fn on_stop(rel: &Rel, c: &mut Cursor) -> Option<Vec<Field>> {
    Some(vec![sound(rel, c, "Sound")?, sound(rel, c, "Stop sound")?, sound(rel, c, "Finished sound")?])
}

fn wrapper(rel: &Rel, c: &mut Cursor) -> Option<Vec<Field>> {
    let mut out = vec![
        sound(rel, c, "Sound")?,
        field("Unnamed (+4)", c.i32()?.to_string()),
        sound(rel, c, "Fallback sound")?,
        field("Unnamed (+12)", i16_of(c)?.to_string()),
    ];
    let count = c.u8()? as usize;
    out.push(field("Variables", count.to_string()));
    for i in 0..count {
        let (variable, value) = (c.u32()?, c.u8()?);
        out.push(field(&format!("Variable {}", i + 1), format!("{} = {value}", hash_text(rel, variable))));
    }
    Some(out)
}

fn streaming(rel: &Rel, c: &mut Cursor) -> Option<Vec<Field>> {
    let mut out = vec![field("Duration", format!("{} ms", c.u32()?))];
    out.extend(counted_sounds(rel, c)?);
    Some(out)
}

fn simple(rel: &Rel, c: &mut Cursor) -> Option<Vec<Field>> {
    Some(vec![
        field("Wave pack", hash_text(rel, c.u32()?)),
        field("Wave", hash_text(rel, c.u32()?)),
        field("Wave slot", c.u8()?.to_string()),
    ])
}

fn randomized(rel: &Rel, c: &mut Cursor) -> Option<Vec<Field>> {
    let mut out = vec![field("Unnamed (+0)", c.u8()?.to_string())];
    let history = c.u8()? as usize;
    out.push(field("History", super::describe::hex_line(c.bytes(history)?)));
    let count = c.u8()? as usize;
    if count > c.remaining() / 8 {
        return None;
    }
    out.push(field("Sounds", count.to_string()));
    for i in 0..count {
        let (hash, weight) = (c.u32()?, c.f32()?);
        out.push(field(&format!("Sound {}", i + 1), format!("{} (weight {weight})", hash_text(rel, hash))));
    }
    Some(out)
}

fn switch(rel: &Rel, c: &mut Cursor) -> Option<Vec<Field>> {
    let mut out = vec![field("Variable", hash_text(rel, c.u32()?))];
    out.extend(counted_sounds(rel, c)?);
    Some(out)
}

/// A set of sounds a script asks for by name.
fn sound_set(rel: &Rel, c: &mut Cursor) -> Option<Vec<Field>> {
    let count = c.u32()? as usize;
    if count > c.remaining() / 8 {
        return None;
    }
    let mut out = vec![field("Sounds", count.to_string())];
    for _ in 0..count {
        let (name, sound) = (c.u32()?, c.u32()?);
        out.push(field(&hash_text(rel, name), hash_text(rel, sound)));
    }
    Some(out)
}

fn sound_set_list(rel: &Rel, c: &mut Cursor) -> Option<Vec<Field>> {
    let count = c.u32()? as usize;
    hashes(rel, c, count, "Sound sets", "Sound set")
}

fn hash_list(rel: &Rel, c: &mut Cursor) -> Option<Vec<Field>> {
    let mut out = vec![field("Unnamed (+0)", c.u16()?.to_string())];
    let count = c.u32()? as usize;
    out.extend(hashes(rel, c, count, "Hashes", "Hash")?);
    Some(out)
}

/// `count` hashes under a heading, numbered from 1.
pub(super) fn hashes(rel: &Rel, c: &mut Cursor, count: usize, heading: &str, item: &str) -> Option<Vec<Field>> {
    if count > c.remaining() / 4 {
        return None;
    }
    let mut out = vec![field(heading, count.to_string())];
    for i in 0..count {
        out.push(field(&format!("{item} {}", i + 1), hash_text(rel, c.u32()?)));
    }
    Some(out)
}
