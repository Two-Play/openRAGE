//! A few stored bytes of an archive entry, to see cheaply that two copies of it differ.

use std::fs::File;

use rage_core::io::read_exact_at;

const PART: u64 = 4096;

/// The first, middle and last bytes of the `len` bytes at `offset`; `None` if they cannot be read.
pub(crate) fn of_file(file: &File, offset: u64, len: u64) -> Option<Vec<u8>> {
    let part = PART.min(len);
    let mut out = vec![0u8; 3 * part as usize];
    let starts = [0, (len - part) / 2, len - part];
    for (bytes, start) in out.chunks_mut(part.max(1) as usize).zip(starts) {
        read_exact_at(file, bytes, offset.checked_add(start)?).ok()?;
    }
    Some(out)
}
