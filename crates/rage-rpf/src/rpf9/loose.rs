//! Extracted GTA VI resources that keep what their archive knew about them.
//!
//! A resource is two parts, system and graphics memory, and only the table of
//! its archive says where the first ends. An extracted file therefore is the
//! two parts one after the other, as before, and after them a trailer of
//! [`TRAILER_LEN`] bytes (OpenRAGE's own; the game does not know it). Readers
//! that start at the front are not disturbed by it. Little-endian:
//!
//! | at | |
//! | --- | --- |
//! | `0x00` | the 16 clear bytes in front of the resource in its archive |
//! | `0x10` | system flag word, graphics flag word (`u32` each) |
//! | `0x18` | 64-bit and 32-bit name hash |
//! | `0x24` | type ID; which hashes there are (bit 0: 64-bit, bit 1: 32-bit); zeros |
//! | `0x30` | length of the data in front of the trailer (`u64`) |
//! | `0x38` | magic `ORG6RES1` |
//!
//! [`super::Rpf9::open_loose`] reads such a file like an archive with one
//! entry, so everything that reads resources from archives reads it too.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use super::{Entry, Kind};

pub const TRAILER_LEN: usize = 64;
pub const PREFIX_LEN: usize = 16;
/// The digit changes with the format.
const MAGIC: &[u8; 8] = b"ORG6RES1";

/// What the archive's table says about a resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Trailer {
    /// The clear bytes in front of the resource's data.
    pub prefix: [u8; PREFIX_LEN],
    pub system_flags: u32,
    pub graphics_flags: u32,
    pub type_id: u8,
    pub name_hash64: Option<u64>,
    pub name_hash32: Option<u32>,
}

/// The sizes of the two parts that the flag words stand for.
pub(super) fn parts(system_flags: u32, graphics_flags: u32) -> (u64, u64) {
    (u64::from(system_flags & 0x7fff_fff0), u64::from(graphics_flags & 0xffff_fff0))
}

impl Trailer {
    /// The sizes of the system and the graphics part.
    pub fn parts(&self) -> (u64, u64) {
        parts(self.system_flags, self.graphics_flags)
    }

    /// The record for a system part of `len` bytes; the bits of the flag word
    /// that are not its size stay. `None` for a size it cannot hold.
    pub fn with_system_len(self, len: usize) -> Option<Trailer> {
        const SIZE: u32 = 0x7FFF_FFF0;
        let size = u32::try_from(len).ok().filter(|size| size & !SIZE == 0)?;
        Some(Trailer { system_flags: self.system_flags & !SIZE | size, ..self })
    }

    pub fn data_len(&self) -> u64 {
        let (system, graphics) = self.parts();
        system + graphics
    }

    pub fn encode(&self) -> [u8; TRAILER_LEN] {
        let mut b = [0; TRAILER_LEN];
        b[..0x10].copy_from_slice(&self.prefix);
        b[0x10..0x14].copy_from_slice(&self.system_flags.to_le_bytes());
        b[0x14..0x18].copy_from_slice(&self.graphics_flags.to_le_bytes());
        b[0x18..0x20].copy_from_slice(&self.name_hash64.unwrap_or(0).to_le_bytes());
        b[0x20..0x24].copy_from_slice(&self.name_hash32.unwrap_or(0).to_le_bytes());
        b[0x24] = self.type_id;
        b[0x25] = u8::from(self.name_hash64.is_some()) | u8::from(self.name_hash32.is_some()) << 1;
        b[0x30..0x38].copy_from_slice(&self.data_len().to_le_bytes());
        b[0x38..].copy_from_slice(MAGIC);
        b
    }

    /// The trailer at the end of a file of `len` bytes; `None` when there is
    /// none or it does not fit the file.
    pub fn decode(b: &[u8; TRAILER_LEN], len: u64) -> Option<Trailer> {
        let u32_at = |at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
        let u64_at = |at: usize| u64::from(u32_at(at)) | u64::from(u32_at(at + 4)) << 32;
        let trailer = Trailer {
            prefix: b[..PREFIX_LEN].try_into().ok()?,
            system_flags: u32_at(0x10),
            graphics_flags: u32_at(0x14),
            type_id: b[0x24],
            name_hash64: (b[0x25] & 1 != 0).then(|| u64_at(0x18)),
            name_hash32: (b[0x25] & 2 != 0).then(|| u32_at(0x20)),
        };
        let data = trailer.data_len();
        (&b[0x38..] == MAGIC && u64_at(0x30) == data && len == data + TRAILER_LEN as u64).then_some(trailer)
    }
}

/// An extracted resource's data and its trailer; `None` for other files.
pub fn split(file: &[u8]) -> Option<(&[u8], Trailer)> {
    let (data, trailer) = file.split_last_chunk::<TRAILER_LEN>()?;
    Some((data, Trailer::decode(trailer, file.len() as u64)?))
}

/// The trailer of a file on disk.
pub(super) fn read_trailer(path: &Path) -> Option<Trailer> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok().filter(std::fs::Metadata::is_file)?.len();
    file.seek(SeekFrom::Start(len.checked_sub(TRAILER_LEN as u64)?)).ok()?;
    let mut bytes = [0; TRAILER_LEN];
    file.read_exact(&mut bytes).ok()?;
    Trailer::decode(&bytes, len)
}

/// The entry that stands for the whole file.
pub(super) fn entry(trailer: &Trailer) -> Entry {
    let size = trailer.data_len();
    Entry { offset: 0, stored: size, size, streams: 1, kind: Kind::Loose, head: [0; 16], head_len: 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rpf9::Rpf9;
    use crate::vfs::{self, Node};

    fn trailer() -> Trailer {
        Trailer {
            prefix: *b"0123456789abcdef",
            system_flags: 0x8000_0023,
            graphics_flags: 0x11,
            type_id: 66,
            name_hash64: Some(0x1122_3344_5566_7788),
            name_hash32: None,
        }
    }

    #[test]
    fn a_trailer_reads_back_and_must_fit_the_file() {
        let t = trailer();
        assert_eq!(t.parts(), (0x20, 0x10));
        let b = t.encode();
        assert_eq!(Trailer::decode(&b, 0x30 + 64), Some(t));
        assert_eq!(Trailer::decode(&b, 0x31 + 64), None);
        assert_eq!(Trailer::decode(&[0; TRAILER_LEN], 64), None);
    }

    #[test]
    fn another_size_keeps_the_other_bits() {
        assert_eq!(trailer().with_system_len(0x1_0000).unwrap().system_flags, 0x8001_0003);
        assert_eq!(trailer().with_system_len(0x18), None);
        assert_eq!(trailer().with_system_len(0x8000_0000), None);
    }

    #[test]
    fn an_extracted_resource_reads_like_an_archive_entry() {
        let dir = std::env::temp_dir().join(format!("openrage-rpf9-loose-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let data: Vec<u8> = (0..0x30).collect();
        let mut file = data.clone();
        file.extend(trailer().encode());
        std::fs::write(dir.join("thing.#mt"), file).unwrap();
        std::fs::write(dir.join("plain.#mt"), &data).unwrap();

        let Node::Rpf9File(rpf, 0) = vfs::resolve(&dir, "thing.#mt", None).unwrap() else { panic!("not a resource") };
        assert!(rpf.is_loose() && rpf.is_native());
        let entries = rpf.entries().unwrap();
        assert_eq!(rpf.entry_name(&entries[0]), "thing.#mt");
        assert_eq!(rpf.find(&entries, "THING.#mt"), Some(0));
        assert_eq!(rpf.find(&entries, "other.#mt"), None);
        assert_eq!(rpf.resource_parts(&entries[0]), Some((0x20, 0x10)));
        assert_eq!(rpf.read(&entries[0]).unwrap(), data);
        assert_eq!(rpf.trailer(&entries[0]).unwrap(), Some(trailer()));
        assert!(matches!(vfs::resolve(&dir, "plain.#mt", None).unwrap(), Node::PlainFile(_)));
        assert!(Rpf9::open_loose(&dir).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
