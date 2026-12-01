//! Reading a package's table of contents into a tree.

use std::fs::File;
use std::path::Path;

use rage_core::io::read_exact_at;
use rage_crypto::Gta4Key;

use super::{Data, Kind, MAX_TOC, Node, Package, TOC_OFFSET, corrupt};
use crate::{RpfError, word};

pub(super) fn read_package(file: &File, path: &Path, key: Option<&Gta4Key>) -> Result<Package, RpfError> {
    let mut head = [0u8; 24];
    read_exact_at(file, &mut head, 0)?;
    let rpf3 = is_rpf3(&head, path)?;
    let (toc_len, count) = table_size(&head, path)?;
    let (toc_key, data_key) = keys(&head, rpf3, key, path)?;
    let toc = read_toc(file, toc_len, toc_key.as_ref())?;
    let root = Toc { toc: &toc, count, rpf3, path }.build(0, 0)?;
    if !matches!(root.kind, Kind::Dir { .. }) {
        return Err(corrupt(path, "the first entry is not a folder"));
    }
    Ok(Package { rpf3, head, toc_len, toc, root, data_key, toc_key })
}

fn is_rpf3(head: &[u8; 24], path: &Path) -> Result<bool, RpfError> {
    match &head[..4] {
        b"RPF2" => Ok(false),
        b"RPF3" => Ok(true),
        _ => Err(corrupt(path, "not an RPF2 or RPF3 package")),
    }
}

/// The length of the table and its entry count, checked.
fn table_size(head: &[u8; 24], path: &Path) -> Result<(usize, usize), RpfError> {
    let toc_len = word(head, 4) as usize;
    let count = word(head, 8) as usize;
    if count == 0 || toc_len > MAX_TOC || toc_len < count * 16 || !toc_len.is_multiple_of(16) {
        return Err(corrupt(path, format!("{count} entries in a {toc_len}-byte table")));
    }
    Ok((toc_len, count))
}

/// The keys of the table and of the files, where the header says they are
/// encrypted (RPF3 never encrypts its files).
fn keys(
    head: &[u8; 24],
    rpf3: bool,
    key: Option<&Gta4Key>,
    path: &Path,
) -> Result<(Option<Gta4Key>, Option<Gta4Key>), RpfError> {
    let toc_key = if word(head, 16) != 0 { Some(need(key, path)?) } else { None };
    let data_key = if !rpf3 && word(head, 20) != 0 { Some(need(key, path)?) } else { None };
    Ok((toc_key, data_key))
}

fn need(key: Option<&Gta4Key>, path: &Path) -> Result<Gta4Key, RpfError> {
    key.cloned().ok_or_else(|| RpfError::KeysRequired(path.display().to_string()))
}

/// The table, decrypted.
fn read_toc(file: &File, toc_len: usize, toc_key: Option<&Gta4Key>) -> Result<Vec<u8>, RpfError> {
    let mut toc = vec![0u8; toc_len];
    read_exact_at(file, &mut toc, TOC_OFFSET)?;
    if let Some(k) = toc_key {
        k.decrypt(&mut toc);
    }
    Ok(toc)
}

/// The decrypted table of `count` entries, names after them (RPF2).
struct Toc<'a> {
    toc: &'a [u8],
    count: usize,
    rpf3: bool,
    path: &'a Path,
}

impl Toc<'_> {
    fn name_of(&self, i: usize) -> String {
        let w0 = word(self.toc, i * 16);
        if self.rpf3 {
            return format!("{w0:08x}");
        }
        let names = &self.toc[self.count * 16..];
        let rest = names.get(w0 as usize..).unwrap_or_default();
        let end = rest.iter().position(|b| *b == 0).unwrap_or(rest.len());
        String::from_utf8_lossy(&rest[..end]).into_owned()
    }

    /// Entry `i` with everything below it.
    fn build(&self, i: usize, depth: usize) -> Result<Node, RpfError> {
        if depth > 64 {
            return Err(corrupt(self.path, "folders nested too deeply"));
        }
        let e = &self.toc[i * 16..i * 16 + 16];
        let (w1, w2, w3) = (word(e, 4), word(e, 8), word(e, 12));
        let kind = if w2 & 0x8000_0000 != 0 { self.dir(i, depth, w1, w2, w3)? } else { file_kind(w1, w2, w3) };
        Ok(Node { name: if i == 0 { self.name_of(0) } else { self.name_of(i) }, kind })
    }

    fn dir(&self, i: usize, depth: usize, w1: u32, w2: u32, w3: u32) -> Result<Kind, RpfError> {
        let first = (w2 & 0x7FFF_FFFF) as usize;
        let n = (w3 & 0x3FFF_FFFF) as usize;
        if first <= i || first + n > self.count {
            return Err(corrupt(self.path, format!("folder {i} lists entries {first}..{}", first + n)));
        }
        let children = (first..first + n).map(|c| self.build(c, depth + 1)).collect::<Result<_, _>>()?;
        Ok(Kind::Dir { children, w1, flags: w3 & 0xC000_0000 })
    }
}

/// A file entry: a resource (type in the low byte of `w2`) or a plain file.
fn file_kind(w1: u32, w2: u32, w3: u32) -> Kind {
    if w3 & 0xC000_0000 == 0xC000_0000 {
        let offset = (w2 & 0x7FFF_FF00) as u64;
        Kind::File { w1, w3, kind_byte: Some(w2 as u8), data: Data::Archive { offset, stored: w1 as u64 } }
    } else {
        let stored = (w3 & 0xBFFF_FFFF) as u64;
        Kind::File { w1, w3, kind_byte: None, data: Data::Archive { offset: w2 as u64, stored } }
    }
}
