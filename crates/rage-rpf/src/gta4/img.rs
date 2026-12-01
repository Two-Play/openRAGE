//! Reading the table of an image archive (`.img`, IMG3).

use rage_core::io::read_exact_at;

use super::{Gta4Archive, Gta4Entry, Gta4EntryKind, IMG_BLOCK, IMG3_MAGIC, MAX_ENTRIES, MAX_TOC};
use crate::{RpfError, word};

impl Gta4Archive {
    pub(super) fn read_img(&mut self, head: &[u8; 24]) -> Result<(), RpfError> {
        let header = self.img_header(head)?;
        let (count, toc_len) = self.img_table_size(&header)?;
        let toc = self.read_img_toc(toc_len)?;
        let mut names = toc[count * 16..].split(|b| *b == 0);
        let file_len = self.file.metadata()?.len();
        let mut entries = Vec::with_capacity(count + 1);
        entries.push(Gta4Entry { name: String::new(), kind: Gta4EntryKind::Dir { children: 1..count + 1 } });
        for i in 0..count {
            entries.push(self.img_entry(&toc[i * 16..i * 16 + 16], &mut names, file_len)?);
        }
        self.entries = entries;
        Ok(())
    }

    /// The 20-byte header, decrypted (and the table marked encrypted) if it
    /// does not start with the magic as it is.
    fn img_header(&mut self, head: &[u8; 24]) -> Result<[u8; 20], RpfError> {
        let mut header = [0u8; 20];
        header.copy_from_slice(&head[..20]);
        if word(&header, 0) != IMG3_MAGIC {
            let key = self.need_key()?;
            key.decrypt(&mut header[..16]);
            if word(&header, 0) != IMG3_MAGIC {
                return Err(RpfError::BadMagic(self.display.clone(), word(&head[..], 0)));
            }
            self.toc_encrypted = true;
        }
        Ok(header)
    }

    /// The entry count and the length of the table, checked.
    fn img_table_size(&self, header: &[u8; 20]) -> Result<(usize, usize), RpfError> {
        if word(header, 4) != 3 {
            return Err(self.corrupt(format!("unsupported IMG version {}", word(header, 4))));
        }
        let count = word(header, 8) as usize;
        let toc_len = word(header, 12) as usize;
        if count > MAX_ENTRIES || toc_len > MAX_TOC || toc_len < count * 16 {
            return Err(self.corrupt(format!("{count} entries in a {toc_len}-byte table")));
        }
        Ok((count, toc_len))
    }

    /// The table after the header, decrypted.
    fn read_img_toc(&self, toc_len: usize) -> Result<Vec<u8>, RpfError> {
        let mut toc = vec![0u8; toc_len];
        read_exact_at(&self.file, &mut toc, 20)?;
        if self.toc_encrypted {
            self.need_key()?.decrypt(&mut toc);
        }
        Ok(toc)
    }

    /// One 16-byte entry `e`, named by the next of `names`.
    fn img_entry<'n>(
        &self,
        e: &[u8],
        names: &mut impl Iterator<Item = &'n [u8]>,
        file_len: u64,
    ) -> Result<Gta4Entry, RpfError> {
        let size = word(e, 0);
        let resource_type = word(e, 4);
        let offset = word(e, 8) as u64 * IMG_BLOCK;
        let blocks = u16::from_le_bytes([e[12], e[13]]) as u64;
        let name = names.next().ok_or_else(|| self.corrupt("names are missing"))?;
        let name = String::from_utf8_lossy(name).into_owned();
        let stored = blocks * IMG_BLOCK;
        if offset + stored > file_len {
            return Err(RpfError::OutOfBounds { archive: self.display.clone(), entry: name });
        }
        let kind = if size & 0xC000_0000 == 0xC000_0000 {
            Gta4EntryKind::Resource { offset, stored, resource_type, flags: size }
        } else {
            let size = (size as u64).min(stored);
            Gta4EntryKind::File { offset, stored: size, size, compressed: false }
        };
        Ok(Gta4Entry { name, kind })
    }
}
