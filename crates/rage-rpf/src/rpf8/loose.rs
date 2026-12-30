//! A loose resource file taken apart into its header words and decompressed pages, and put
//! together again, so that other tools can work on the pages.

use super::{RSC8_MAGIC, oodle_stored_resource_file, stream_header, uncompressed_info, unpacked_pages};

/// The header words and the decompressed pages of an `RSC8` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LooseResource {
    /// The second word of the header: the version, and the compression id in bits 8-12.
    pub info: u32,
    /// Size of the virtual pages (a multiple of 16) and, in the lowest four bits, half the version.
    pub virtual_flags: u32,
    /// The same for the physical pages.
    pub physical_flags: u32,
    /// Virtual pages, then physical pages.
    pub pages: Vec<u8>,
}

impl LooseResource {
    /// The number of bytes the two page flags ask for.
    pub fn pages_len(&self) -> u64 {
        u64::from(self.virtual_flags & !0xF) + u64::from(self.physical_flags & !0xF)
    }

    /// Reads a loose resource file (stored, Oodle or deflated pages); `None` if it is none
    /// or its pages are shorter than its header says.
    pub fn read(file: &[u8]) -> Option<Self> {
        let (info, flags) = stream_header(file)?;
        let mut out = Self { info, virtual_flags: flags as u32, physical_flags: (flags >> 32) as u32, pages: vec![] };
        let len = usize::try_from(out.pages_len()).ok().filter(|&n| n as u64 <= crate::MAX_UNPACKED)?;
        out.pages = unpacked_pages(file.get(16..)?, info, len)?.get(..len)?.to_vec();
        Some(out)
    }

    /// The file with the pages in Oodle "stored" blocks, or uncompressed if `oodle` is false;
    /// `None` if the pages are not as long as the flags say.
    pub fn write(&self, oodle: bool) -> Option<Vec<u8>> {
        if self.pages.len() as u64 != self.pages_len() {
            return None;
        }
        let mut out = RSC8_MAGIC.to_le_bytes().to_vec();
        out.extend(uncompressed_info(self.info).to_le_bytes());
        out.extend(self.virtual_flags.to_le_bytes());
        out.extend(self.physical_flags.to_le_bytes());
        out.extend(&self.pages);
        if oodle { oodle_stored_resource_file(&out) } else { Some(out) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> LooseResource {
        // Longer than one Oodle block, so the second one is exercised too.
        let virtual_len = 0x40000 + 0x20;
        let pages = (0..virtual_len + 0x10).map(|i| (i % 251) as u8).collect();
        LooseResource { info: 0x0151, virtual_flags: virtual_len as u32 | 5, physical_flags: 0x10 | 1, pages }
    }

    #[test]
    fn pages_survive_a_round_trip_with_and_without_oodle() {
        let res = sample();
        for oodle in [false, true] {
            let file = res.write(oodle).unwrap();
            let back = LooseResource::read(&file).unwrap();
            assert_eq!(back.pages, res.pages, "oodle={oodle}");
            assert_eq!((back.virtual_flags, back.physical_flags), (res.virtual_flags, res.physical_flags));
            assert_eq!(back.info & 0xFF, 0x51);
        }
    }

    #[test]
    fn pages_that_do_not_fit_the_flags_are_refused() {
        let mut res = sample();
        res.pages.pop();
        assert_eq!(res.write(true), None);
        assert_eq!(LooseResource::read(b"RSC7 not a resource of this game"), None);
    }
}
