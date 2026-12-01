//! What the editors of image archives and packages share: opening the file,
//! the backup of its start and writing data in whole blocks.

use std::fs::{File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::Path;

use rage_core::io::read_exact_at;

use crate::{Backup, CommitStats, RpfError};

/// The block size of both formats.
const BLOCK: u64 = 2048;

pub(super) fn corrupt(path: &Path, reason: impl Into<String>) -> RpfError {
    RpfError::CorruptToc { archive: path.display().to_string(), reason: reason.into() }
}

/// The archive opened for reading and writing, and its length.
pub(super) fn open_for_edit(path: &Path) -> Result<(File, u64), RpfError> {
    let file = OpenOptions::new().read(true).write(true).open(path)?;
    let old_len = file.metadata()?.len();
    Ok((file, old_len))
}

/// The backup of the first `region_len` bytes, which the commit overwrites.
pub(super) fn read_backup(file: &File, old_len: u64, new_len: u64, region_len: u64) -> Result<Backup, RpfError> {
    let mut region = vec![0u8; region_len as usize];
    read_exact_at(file, &mut region, 0)?;
    Ok(Backup { old_len, new_len, region })
}

/// The bytes data takes up in the archive: whole blocks, at least one.
pub(super) fn padded_len(len: usize) -> u64 {
    (len as u64).div_ceil(BLOCK).max(1) * BLOCK
}

/// Writes `data` at `offset`, zero-padded to whole blocks; returns the bytes written.
pub(super) fn write_padded(file: &mut File, offset: u64, data: &[u8]) -> Result<u64, RpfError> {
    file.seek(SeekFrom::Start(offset))?;
    file.write_all(data)?;
    let padded = padded_len(data.len());
    file.write_all(&vec![0u8; (padded - data.len() as u64) as usize])?;
    Ok(padded)
}

/// Runs a commit that hands its backup to a callback, returning the backup.
pub(super) fn keeping_backup(
    commit: impl FnOnce(&mut dyn FnMut(&Backup) -> Result<(), RpfError>) -> Result<CommitStats, RpfError>,
) -> Result<(Backup, CommitStats), RpfError> {
    let mut taken = None;
    let stats = commit(&mut |b| {
        taken = Some(b.clone());
        Ok(())
    })?;
    Ok((taken.expect("backup taken"), stats))
}
