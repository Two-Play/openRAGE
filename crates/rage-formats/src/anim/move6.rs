//! GTA VI MoVE networks (`.mrf`, `anim/networkdefs.rpf`): the networks of
//! states and blends that play a ped's or an object's animations.
//!
//! Plain files, little-endian, not aligned. Of version 19, the header:
//!
//! * `MoVE`, the version, 12 bytes of zero;
//! * at `0x14` the hash of the network's name (the file's name without
//!   `.mrf`), at `0x18` a length: that of the file less `0x2E` and less 5
//!   bytes for each entry of the third list below; at `0x1C` zero;
//! * two lists of hashes, each a 32-bit count and the hashes;
//! * a 32-bit number (0, 1 or 2);
//! * a third list: a 32-bit count, then a hash and a byte each;
//! * a 16-bit count (0 or 1) and a pair of hashes (zero when the count is);
//! * the first node: its kind (16 bits; 22, or 1 in a sixth of the files),
//!   its number (16 bits, 0) and a hash (one of few: `0x33B1A2BB` in half of
//!   the files).
//!
//! Found by looking at the files (all 443). Not known: what the three lists
//! name (what a network takes and gives: signals, flags, events, by GTA V's
//! networks), the number between them, the pair of hashes, and all of the
//! nodes after the first one's first eight bytes. So a network is described
//! by its header; its nodes and states are not counted. GTA V's networks
//! (version 2) are not read.

use rage_core::bytes::{Cursor, LeRead};

const MAGIC: &[u8; 4] = b"MoVE";
/// The version of GTA VI's networks.
pub const VERSION: u32 = 19;
/// Bytes of a header without the entries of its lists, up to where the length at `0x18` counts from.
const COUNTED_FROM: usize = 0x2E;
const MAX_ENTRIES: usize = 1 << 16;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum MoveError {
    #[error("not a MoVE network")]
    NotMove,
    #[error("MoVE networks of version {0} are not read")]
    Version(u32),
    #[error("invalid MoVE network: {0}")]
    Invalid(String),
}

fn invalid(msg: &str) -> MoveError {
    MoveError::Invalid(msg.into())
}

/// The header of a network.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MoveNetwork {
    pub version: u32,
    /// The hash of the network's name.
    pub name_hash: u32,
    /// The hashes of the first and of the second list.
    pub first: Vec<u32>,
    pub second: Vec<u32>,
    /// The number between the lists (0, 1 or 2).
    pub number: u32,
    /// The third list: a hash and a byte each.
    pub third: Vec<(u32, u8)>,
    /// The pair of hashes after the lists, in the networks that have one.
    pub pair: Option<(u32, u32)>,
    /// The kind of the first node and the hash after it.
    pub root_kind: u16,
    pub root_hash: u32,
}

pub fn is_move_network(data: &[u8]) -> bool {
    data.starts_with(MAGIC)
}

/// The version of a network (2: GTA V, 19: GTA VI).
pub fn version(data: &[u8]) -> Option<u32> {
    data.u32_at(4).filter(|_| is_move_network(data))
}

fn hashes(c: &mut Cursor) -> Option<Vec<u32>> {
    let count = c.u32()? as usize;
    if count > MAX_ENTRIES || c.remaining() < count * 4 {
        return None;
    }
    (0..count).map(|_| c.u32()).collect()
}

fn cut() -> MoveError {
    invalid("header cut off")
}

/// The version of a network, which must be GTA VI's.
fn known_version(data: &[u8]) -> Result<u32, MoveError> {
    let version = version(data).ok_or(MoveError::NotMove)?;
    if version != VERSION {
        return Err(MoveError::Version(version));
    }
    Ok(version)
}

/// The hash of the network's name and the length at `0x18`.
fn name_and_length(data: &[u8]) -> Result<(u32, usize), MoveError> {
    if data.get(8..0x14).ok_or_else(cut)?.iter().any(|b| *b != 0) || data.u32_at(0x1C).ok_or_else(cut)? != 0 {
        return Err(invalid("an unknown header"));
    }
    Ok((data.u32_at(0x14).ok_or_else(cut)?, data.u32_at(0x18).ok_or_else(cut)? as usize))
}

/// The third list: a hash and a byte each.
fn third(c: &mut Cursor) -> Result<Vec<(u32, u8)>, MoveError> {
    let count = c.u32().ok_or_else(cut)? as usize;
    if count > MAX_ENTRIES || c.remaining() < count * 5 {
        return Err(cut());
    }
    (0..count).map(|_| Some((c.u32()?, c.u8()?))).collect::<Option<Vec<_>>>().ok_or_else(cut)
}

/// The three lists of a header and the number between the second and the third.
struct Lists {
    first: Vec<u32>,
    second: Vec<u32>,
    number: u32,
    third: Vec<(u32, u8)>,
}

/// Reads the three lists and the number between them.
fn lists(c: &mut Cursor) -> Result<Lists, MoveError> {
    let (first, second) = (hashes(c).ok_or_else(cut)?, hashes(c).ok_or_else(cut)?);
    let number = c.u32().ok_or_else(cut)?;
    Ok(Lists { first, second, number, third: third(c)? })
}

/// The pair of hashes after the lists, in the networks that have one.
fn pair(c: &mut Cursor) -> Result<Option<(u32, u32)>, MoveError> {
    let (pairs, pair) = (c.u16().ok_or_else(cut)?, (c.u32().ok_or_else(cut)?, c.u32().ok_or_else(cut)?));
    match (pairs, pair) {
        (0, (0, 0)) => Ok(None),
        (1, pair) => Ok(Some(pair)),
        _ => Err(invalid("an unknown header")),
    }
}

/// The kind of the first node and the hash after it.
fn first_node(c: &mut Cursor) -> Result<(u16, u32), MoveError> {
    let (root_kind, root_number, root_hash) =
        (c.u16().ok_or_else(cut)?, c.u16().ok_or_else(cut)?, c.u32().ok_or_else(cut)?);
    if root_kind == 0 || root_number != 0 {
        return Err(invalid("no first node"));
    }
    Ok((root_kind, root_hash))
}

/// Reads the header of a network.
pub fn parse(data: &[u8]) -> Result<MoveNetwork, MoveError> {
    let version = known_version(data)?;
    let (name_hash, length) = name_and_length(data)?;
    let mut c = Cursor::at(data, 0x20);
    let Lists { first, second, number, third } = lists(&mut c)?;
    if data.len().checked_sub(COUNTED_FROM + 5 * third.len()) != Some(length) {
        return Err(invalid("another length than named"));
    }
    let pair = pair(&mut c)?;
    let (root_kind, root_hash) = first_node(&mut c)?;
    Ok(MoveNetwork { version, name_hash, first, second, number, third, pair, root_kind, root_hash })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A network with two hashes in its first list, one in its second, two entries in its third.
    fn network(pair: Option<(u32, u32)>) -> Vec<u8> {
        let mut d = b"MoVE".to_vec();
        let words = |d: &mut Vec<u8>, words: &[u32]| words.iter().for_each(|w| d.extend_from_slice(&w.to_le_bytes()));
        words(&mut d, &[19, 0, 0, 0, 0xAABB_CCDD, 0, 0]);
        words(&mut d, &[2, 0x11, 0x22, 1, 0x33, if pair.is_some() { 2 } else { 0 }, 2]);
        for (hash, byte) in [(0x6F07_83F5u32, 2u8), (0x44, 7)] {
            d.extend_from_slice(&hash.to_le_bytes());
            d.push(byte);
        }
        d.extend_from_slice(&u16::from(pair.is_some()).to_le_bytes());
        let (a, b) = pair.unwrap_or_default();
        words(&mut d, &[a, b]);
        d.extend_from_slice(&[22, 0, 0, 0]);
        words(&mut d, &[0x33B1_A2BB, 0x28, 1]);
        let length = (d.len() - COUNTED_FROM - 10) as u32;
        d[0x18..0x1C].copy_from_slice(&length.to_le_bytes());
        d
    }

    #[test]
    fn the_header_gives_the_name_and_the_lists() {
        let net = parse(&network(None)).unwrap();
        assert_eq!((net.version, net.name_hash, net.number), (19, 0xAABB_CCDD, 0));
        assert_eq!((net.first, net.second), (vec![0x11, 0x22], vec![0x33]));
        assert_eq!(net.third, [(0x6F07_83F5, 2), (0x44, 7)]);
        assert_eq!((net.pair, net.root_kind, net.root_hash), (None, 22, 0x33B1_A2BB));
        let net = parse(&network(Some((5, 6)))).unwrap();
        assert_eq!((net.number, net.pair), (2, Some((5, 6))));
    }

    #[test]
    fn other_files_and_versions_are_told_apart() {
        assert!(matches!(parse(b"RSC7"), Err(MoveError::NotMove)));
        assert!(matches!(parse(b"MoVE"), Err(MoveError::NotMove)));
        let mut old = network(None);
        old[4] = 2;
        assert_eq!((version(&old), is_move_network(&old)), (Some(2), true));
        assert_eq!(parse(&old).unwrap_err().to_string(), "MoVE networks of version 2 are not read");
        assert_eq!(version(b"RSC7\x13\0\0\0"), None);
    }

    #[test]
    fn damaged_networks_are_refused() {
        let message = |d: &[u8]| parse(d).unwrap_err().to_string();
        let whole = network(None);
        assert_eq!(message(&whole[..0x30]), "invalid MoVE network: header cut off");
        assert_eq!(message(&whole[..whole.len() - 1]), "invalid MoVE network: another length than named");
        let change = |at: usize, to: u8| {
            let mut d = network(None);
            d[at] = to;
            d
        };
        assert_eq!(message(&change(0x0C, 1)), "invalid MoVE network: an unknown header");
        assert_eq!(message(&change(0x1C, 1)), "invalid MoVE network: an unknown header");
        assert_eq!(message(&change(0x23, 0x7F)), "invalid MoVE network: header cut off");
        // Two entries of 5 bytes follow the count at 0x38; then the pair's count.
        assert_eq!(message(&change(0x38 + 4 + 10, 2)), "invalid MoVE network: an unknown header");
        assert_eq!(message(&change(0x38 + 4 + 10 + 2, 9)), "invalid MoVE network: an unknown header");
        assert_eq!(message(&change(0x38 + 4 + 10 + 10, 0)), "invalid MoVE network: no first node");
        assert_eq!(message(&change(0x38 + 4 + 10 + 12, 1)), "invalid MoVE network: no first node");
    }
}
