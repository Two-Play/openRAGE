//! GTA VI facial identities (`.#fid`): what makes one head differ from the
//! head it is built on, as a block of packed data.
//!
//! The root points at an object (`0x10`); the block map at `0x08` as ever.
//! The object:
//!
//! * `0x08` the length of the data in words of 32 bits, `0x0C` the size of a
//!   word (16 bits; 4), `0x18` a pointer to the data in the graphics part;
//! * the data starts with a 1 (32 bits) and six floats.
//!
//! The root has a hash at `0x58` that many files share. In the files with a
//! name it goes with the kind of head the name has (`mr1`, `fr1`, `mo1`, …)
//! and the level of detail, and files that share it are of one length, give
//! or take ten words: a head comes in four lengths (1,206, 3,368, 5,924 and
//! some 17,980 words). So the hash tells which head the data fits; it is no
//! hash of the file's name. The game's `mock.#fid` has none.
//!
//! Found by looking at the files. Not known: the data itself (after the
//! floats it looks like points packed into 16 bits a coordinate), what the
//! six floats are, and the bytes at `0x5C` of the root, which are left over
//! from whatever was in memory. So a file is described, not shown.

use rage_resource::{Resource, ResourceError};

use crate::clip::bad;

/// Size of a word of the data.
const WORD: u16 = 4;
/// Most words a file may have (the game's largest have 17,984).
const MAX_WORDS: usize = 1 << 24;

#[derive(Debug, Clone, PartialEq)]
pub struct FacialIdentity {
    /// The hash of the head the data fits; 0 for none.
    pub base: u32,
    /// The length of the data in words of 32 bits.
    pub words: usize,
    /// The six floats the data starts with.
    pub header: [f32; 6],
}

/// The object the root points at.
fn object(res: &Resource) -> Result<u64, ResourceError> {
    let root = Resource::ROOT;
    let object = res.u64(root + 0x10)?;
    if res.u64(root)? != 0 || object == 0 {
        return Err(bad("not a GTA VI facial identity"));
    }
    Ok(object)
}

/// The length of the object's data in words.
fn word_count(res: &Resource, object: u64) -> Result<usize, ResourceError> {
    let words = res.u32(object + 8)? as usize;
    if res.u16(object + 0xC)? != WORD || !(7..=MAX_WORDS).contains(&words) {
        return Err(bad("not a GTA VI facial identity"));
    }
    Ok(words)
}

/// Parses a facial identity.
pub fn parse(res: &Resource) -> Result<FacialIdentity, ResourceError> {
    let root = Resource::ROOT;
    let object = object(res)?;
    let words = word_count(res, object)?;
    let data = res.bytes(res.u64(object + 0x18)?, words * usize::from(WORD))?.as_chunks::<4>().0;
    if u32::from_le_bytes(data[0]) != 1 {
        return Err(bad(format!("facial identity data of kind {}", u32::from_le_bytes(data[0]))));
    }
    let header = std::array::from_fn(|i| f32::from_le_bytes(data[1 + i]));
    Ok(FacialIdentity { base: res.u32(root + 0x58)?, words, header })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SYSTEM: u64 = 0x5000_0000;
    const GRAPHICS: u64 = 0x6000_0000;

    /// A file of ten words of data.
    fn identity() -> Resource {
        let mut d = vec![0u8; 0xF0];
        d[0x10..0x18].copy_from_slice(&(SYSTEM + 0x70).to_le_bytes());
        d[0x58..0x5C].copy_from_slice(&0x8968_A63Bu32.to_le_bytes());
        // Left over from memory, as in the game's files.
        d[0x5C..0x60].copy_from_slice(b"WILD");
        d[0x78..0x7C].copy_from_slice(&10u32.to_le_bytes());
        d[0x7C..0x80].copy_from_slice(&[4, 0, 9, 0]);
        d[0x88..0x90].copy_from_slice(&GRAPHICS.to_le_bytes());
        let mut g = 1u32.to_le_bytes().to_vec();
        for v in [-0.5f32, -0.25, -0.125, 1e-9, 2e-9, 3e-6] {
            g.extend_from_slice(&v.to_le_bytes());
        }
        g.resize(48, 0xAB);
        Resource { version: 0, system: d, graphics: g }
    }

    #[test]
    fn an_identity_gives_its_head_and_length() {
        let id = parse(&identity()).unwrap();
        assert_eq!((id.base, id.words), (0x8968_A63B, 10));
        assert_eq!(id.header, [-0.5, -0.25, -0.125, 1e-9, 2e-9, 3e-6]);
    }

    #[test]
    fn damaged_identities_are_refused() {
        let message = |change: &dyn Fn(&mut Resource)| {
            let mut res = identity();
            change(&mut res);
            parse(&res).unwrap_err().to_string()
        };
        let format = |text: &str| bad(text).to_string();
        assert_eq!(message(&|r| r.system[0x10..0x18].fill(0)), format("not a GTA VI facial identity"));
        assert_eq!(message(&|r| r.system[0x7C] = 2), format("not a GTA VI facial identity"));
        assert_eq!(message(&|r| r.system[0x78] = 3), format("not a GTA VI facial identity"));
        assert_eq!(message(&|r| r.graphics[0] = 2), format("facial identity data of kind 2"));
        assert!(message(&|r| r.system[0x78] = 13).contains("outside the resource"));
        assert!(message(&|r| r.graphics.truncate(8)).contains("outside the resource"));
    }
}
