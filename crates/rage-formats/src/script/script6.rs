//! GTA VI compiled scripts (`.#script`): the header, the scripts a script
//! builds on and its entry points.
//!
//! Not a `scrProgram` ([`super::ysc`]): no code or string pages, the blocks
//! are whole. Header:
//!
//! * `0x10` the hash of the script's name (Jenkins, lower case), `0x14` 1,
//!   `0x18` `0x6F`, `0x1C` `0xEADBCE67`, `0x20` `0x5936CAB2` in every file;
//! * entries: count `0x28` (again at `0x2C`), table `0x30`, `0x88` bytes each
//!   (its own index at `0x1C`, twelve bytes that differ per entry at `0x10`);
//! * natives: count `0xB8`, a `u64` each at `0xA8` and a `u32` each at `0xB0`;
//! * entry points: count `0xC8`, table `0x100` of (hash, code offset, 1);
//! * code `0xE8`, `0xF8` bytes; data `0xF0`, `0xFC` bytes;
//! * `0x114` a stamp that every script building on this one repeats;
//! * scripts built on: count `0x140` (again at `0x144`), table `0x148`,
//!   `0x18` bytes each: stamp `0x00`, name hash `0x08`, first and end id
//!   `0x10`/`0x14`. The first is empty. Ids `0..entries` are the script's own
//!   entries, each script built on follows with as many ids as it has entries.
//!
//! Found by looking at the files, all 746 of the game. Not known:
//!
//! * the code. It is no known opcode set: instructions seem to start with two
//!   bytes (`37 AB` at nearly every entry point) and small operands are
//!   stored scrambled, so there is no disassembly;
//! * strings. No file holds readable text, neither in code nor in data;
//! * the natives' numbers: no two of the game's 146 093 are equal, so they
//!   are scrambled per script and only counted;
//! * what an entry is (function, type, variable) and the rest of its fields;
//!   the counts of statics and globals; the header words `0x24`, `0xBC` (a
//!   code offset or -1), `0x118`…`0x130`; the blocks at `0x08`, `0x60`,
//!   `0x98`, `0xA0` and `0x170`; the extra tables of the five largest scripts
//!   (`0x38`…`0x90`).

use rage_resource::{Resource, ResourceError};

use crate::clip::bad;

/// `0x18`, `0x1C` and `0x20` of every script.
const SIGNATURE: [u32; 3] = [0x6F, 0xEADB_CE67, 0x5936_CAB2];
const ENTRY: usize = 0x88;
const IMPORT: usize = 0x18;
const ENTRY_POINT: usize = 12;

/// A script this one builds on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Import {
    /// The hash of its name ([`Script::name_hash`] of that script).
    pub name_hash: u32,
    /// [`Script::stamp`] of that script.
    pub stamp: u32,
    /// The ids of its entries here: `first_id..end_id`.
    pub first_id: u32,
    pub end_id: u32,
}

/// A place in the code that the script names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntryPoint {
    /// 0 for most scripts' only one.
    pub hash: u32,
    /// Bytes from the start of the code.
    pub offset: u32,
}

/// What is known of a script.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Script {
    /// The Jenkins hash of the name in lower case.
    pub name_hash: u32,
    /// Changes with the script; scripts building on it hold the same.
    pub stamp: u32,
    /// Bytes.
    pub code_size: u32,
    /// Bytes.
    pub data_size: u32,
    pub entries: u32,
    pub natives: u32,
    pub imports: Vec<Import>,
    pub entry_points: Vec<EntryPoint>,
}

impl Script {
    /// Whether this is the script of that name (without `.#script`).
    pub fn is_named(&self, name: &str) -> bool {
        rage_core::hash::joaat(name) == self.name_hash
    }
}

fn word(block: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(block[at..at + 4].try_into().unwrap())
}

/// A table of `count` records, `size` bytes each; none for no records.
fn table(res: &Resource, ptr: u64, count: u32, size: usize) -> Result<&[u8], ResourceError> {
    if count == 0 {
        return Ok(&[]);
    }
    let len = (count as usize).checked_mul(size).ok_or_else(|| bad("a script table is too long"))?;
    res.bytes(res.u64(ptr)?, len)
}

/// The count that the header holds twice.
fn count(res: &Resource, at: u64) -> Result<u32, ResourceError> {
    let count = res.u32(at)?;
    if res.u32(at + 4)? != count {
        return Err(bad(format!("the counts at {at:#x} differ", at = at - Resource::ROOT)));
    }
    Ok(count)
}

fn check_header(res: &Resource) -> Result<(), ResourceError> {
    let root = Resource::ROOT;
    let signature = [res.u32(root + 0x18)?, res.u32(root + 0x1C)?, res.u32(root + 0x20)?];
    if res.u64(root)? != 0 || signature != SIGNATURE {
        return Err(bad("not a GTA VI script"));
    }
    Ok(())
}

/// The scripts built on; `entries` is where their ids start.
fn read_imports(res: &Resource, entries: u32) -> Result<Vec<Import>, ResourceError> {
    let root = Resource::ROOT;
    let records = table(res, root + 0x148, count(res, root + 0x140)?, IMPORT)?;
    let mut next = entries;
    let mut imports = Vec::new();
    for r in records.as_chunks::<IMPORT>().0.iter().skip(1) {
        let import =
            Import { name_hash: word(r, 8), stamp: word(r, 0), first_id: word(r, 0x10), end_id: word(r, 0x14) };
        if import.first_id != next || import.end_id < next {
            return Err(bad("the ids of the scripts built on do not follow each other"));
        }
        next = import.end_id;
        imports.push(import);
    }
    Ok(imports)
}

fn read_entry_points(res: &Resource, code_size: u32) -> Result<Vec<EntryPoint>, ResourceError> {
    let root = Resource::ROOT;
    let records = table(res, root + 0x100, res.u32(root + 0xC8)?, ENTRY_POINT)?;
    let points =
        records.as_chunks::<ENTRY_POINT>().0.iter().map(|r| EntryPoint { hash: word(r, 0), offset: word(r, 4) });
    let points: Vec<_> = points.collect();
    if points.iter().any(|p| p.offset >= code_size) {
        return Err(bad("an entry point past the code"));
    }
    Ok(points)
}

/// The code, as stored.
pub fn code(res: &Resource) -> Result<&[u8], ResourceError> {
    check_header(res)?;
    table(res, Resource::ROOT + 0xE8, res.u32(Resource::ROOT + 0xF8)?, 1)
}

/// The data block, as stored.
pub fn data(res: &Resource) -> Result<&[u8], ResourceError> {
    check_header(res)?;
    table(res, Resource::ROOT + 0xF0, res.u32(Resource::ROOT + 0xFC)?, 1)
}

/// How many entries the script has; they must be in order.
fn read_entries(res: &Resource) -> Result<u32, ResourceError> {
    let root = Resource::ROOT;
    let entries = count(res, root + 0x28)?;
    let records = table(res, root + 0x30, entries, ENTRY)?;
    if records.as_chunks::<ENTRY>().0.iter().enumerate().any(|(i, r)| word(r, 0x1C) as usize != i) {
        return Err(bad("a script entry out of order"));
    }
    Ok(entries)
}

/// How many natives the script names; both of their tables must be there.
fn read_natives(res: &Resource) -> Result<u32, ResourceError> {
    let root = Resource::ROOT;
    let natives = res.u32(root + 0xB8)?;
    table(res, root + 0xA8, natives, 8)?;
    table(res, root + 0xB0, natives, 4)?;
    Ok(natives)
}

/// The bytes of the code and of the data block.
fn sizes(res: &Resource) -> Result<(u32, u32), ResourceError> {
    Ok((code(res)?.len() as u32, data(res)?.len() as u32))
}

/// The hash of the name and the stamp.
fn identity(res: &Resource) -> Result<(u32, u32), ResourceError> {
    Ok((res.u32(Resource::ROOT + 0x10)?, res.u32(Resource::ROOT + 0x114)?))
}

/// Parses a script.
pub fn parse(res: &Resource) -> Result<Script, ResourceError> {
    check_header(res)?;
    let entries = read_entries(res)?;
    let natives = read_natives(res)?;
    let (code_size, data_size) = sizes(res)?;
    let (name_hash, stamp) = identity(res)?;
    let imports = read_imports(res, entries)?;
    let entry_points = read_entry_points(res, code_size)?;
    Ok(Script { name_hash, stamp, code_size, data_size, entries, natives, imports, entry_points })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: u64 = 0x5000_0000;

    fn put(d: &mut [u8], at: usize, value: u32) {
        d[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn ptr(d: &mut [u8], at: usize, to: usize) {
        d[at..at + 8].copy_from_slice(&(BASE + to as u64).to_le_bytes());
    }

    /// A script named `gym`: two entries, three natives, 0x30 bytes of code,
    /// 0x20 of data, built on two scripts of 5 and 7 entries, one entry point.
    fn script() -> Resource {
        let mut d = vec![0u8; 0x800];
        put(&mut d, 0x10, 0x0474_30EA);
        for (i, word) in SIGNATURE.into_iter().enumerate() {
            put(&mut d, 0x18 + i * 4, word);
        }
        for at in [0x28, 0x2C] {
            put(&mut d, at, 2);
        }
        ptr(&mut d, 0x30, 0x200);
        put(&mut d, 0x200 + ENTRY + 0x1C, 1);
        ptr(&mut d, 0xA8, 0x400);
        ptr(&mut d, 0xB0, 0x420);
        put(&mut d, 0xB8, 3);
        put(&mut d, 0xC8, 1);
        ptr(&mut d, 0xE8, 0x180);
        ptr(&mut d, 0xF0, 0x1C0);
        put(&mut d, 0xF8, 0x30);
        put(&mut d, 0xFC, 0x20);
        d[0x180..0x183].copy_from_slice(&[0x37, 0xAB, 0x25]);
        d[0x1C0] = 9;
        ptr(&mut d, 0x100, 0x440);
        put(&mut d, 0x444, 0x2F);
        put(&mut d, 0x448, 1);
        put(&mut d, 0x114, 0xBE95_D875);
        for at in [0x140, 0x144] {
            put(&mut d, at, 3);
        }
        ptr(&mut d, 0x148, 0x500);
        for (i, (stamp, name, first, end)) in [(0x11, 0x22, 2, 7), (0x33, 0x44, 7, 14)].into_iter().enumerate() {
            let at = 0x500 + (i + 1) * IMPORT;
            put(&mut d, at, stamp);
            put(&mut d, at + 8, name);
            put(&mut d, at + 0x10, first);
            put(&mut d, at + 0x14, end);
        }
        Resource { version: 0, system: d, graphics: Vec::new() }
    }

    fn message(res: &Resource) -> String {
        parse(res).unwrap_err().to_string()
    }

    #[test]
    fn the_header_is_read() {
        let res = script();
        let script = parse(&res).unwrap();
        assert_eq!(
            script,
            Script {
                name_hash: 0x0474_30EA,
                stamp: 0xBE95_D875,
                code_size: 0x30,
                data_size: 0x20,
                entries: 2,
                natives: 3,
                imports: vec![
                    Import { name_hash: 0x22, stamp: 0x11, first_id: 2, end_id: 7 },
                    Import { name_hash: 0x44, stamp: 0x33, first_id: 7, end_id: 14 },
                ],
                entry_points: vec![EntryPoint { hash: 0, offset: 0x2F }],
            }
        );
        assert!(script.is_named("Gym") && !script.is_named("pool"));
        assert_eq!(code(&res).unwrap()[..3], [0x37, 0xAB, 0x25]);
        assert_eq!((data(&res).unwrap().len(), data(&res).unwrap()[0]), (0x20, 9));
    }

    #[test]
    fn a_script_of_nothing_is_read() {
        let mut d = vec![0u8; 0x180];
        for (i, word) in SIGNATURE.into_iter().enumerate() {
            put(&mut d, 0x18 + i * 4, word);
        }
        let res = Resource { version: 0, system: d, graphics: Vec::new() };
        assert_eq!(parse(&res).unwrap(), Script::default());
        assert!(code(&res).unwrap().is_empty());
    }

    #[test]
    fn what_is_no_script_is_refused() {
        let format = |text: &str| bad(text).to_string();
        let mut other = script();
        put(&mut other.system, 0x18, 10);
        assert_eq!(message(&other), format("not a GTA VI script"));
        assert_eq!(code(&other).unwrap_err().to_string(), format("not a GTA VI script"));
        let short = Resource { version: 0, system: vec![0; 0x10], graphics: Vec::new() };
        assert!(matches!(parse(&short), Err(ResourceError::OutOfBounds { .. })));
    }

    #[test]
    fn damaged_tables_are_refused() {
        let format = |text: &str| bad(text).to_string();
        let damaged = |at: usize, value: u32| {
            let mut res = script();
            put(&mut res.system, at, value);
            res
        };
        assert_eq!(message(&damaged(0x2C, 3)), format("the counts at 0x28 differ"));
        assert_eq!(message(&damaged(0x200 + ENTRY + 0x1C, 4)), format("a script entry out of order"));
        assert_eq!(
            message(&damaged(0x500 + 2 * IMPORT + 0x10, 8)),
            format("the ids of the scripts built on do not follow each other")
        );
        assert_eq!(message(&damaged(0x444, 0x30)), format("an entry point past the code"));
        assert!(matches!(parse(&damaged(0xB8, 0x1000)), Err(ResourceError::OutOfBounds { .. })));
        assert!(matches!(parse(&damaged(0xF8, u32::MAX)), Err(ResourceError::OutOfBounds { .. })));
        assert!(matches!(parse(&damaged(0x30, 7)), Err(ResourceError::BadPointer(_))));
    }
}
