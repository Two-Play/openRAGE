//! Writing an archive anew without the space its edits left behind.
//!
//! The editors append: the data of replaced and removed entries stays in the file, unreferenced.
//! Here the archive is written once more with only what its table still names. Entries are copied
//! as they are stored, never unpacked or encrypted again, and the written file is compared with the
//! old one entry by entry before it counts ([`Compactor::write`]).
//!
//! The old file is only read. Which archives can be written:
//! - RPF7, also the archives in it that were edited themselves;
//! - GTA IV's IMG3, RPF2 and RPF3;
//! - RPF8 whose table is plain, which are the ones edited before: OpenRAGE cannot encrypt a table
//!   the way the game does, and the game's own archives have no such space.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rage_core::io::read_exact_at;
use rage_crypto::{Gta4Key, GtaVKeys};

use crate::rpf7::toc::Meta;
use crate::rpf7::writer::existing_meta;
use crate::{ArchiveWriter, Encryption, EntryId, Gta4Archive, Rpf7, RpfError};

/// Bytes copied or compared at a time.
const CHUNK: u64 = 4 << 20;

/// What the archive is written from.
enum Plan {
    Rpf7 { writer: Box<ArchiveWriter>, keys: Option<Arc<GtaVKeys>> },
    Flat { layout: Layout, listing: Listing },
}

/// Reads what an archive holds ([`Stored`]), to compare two of them.
type Listing = Box<dyn Fn(&Path) -> Result<Vec<Stored>, RpfError>>;

/// One entry of an archive: everything its table says but the place of its data, and that place.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Stored {
    pub what: String,
    pub offset: u64,
    pub len: u64,
}

/// An archive without folders of data: a start, blocks copied from the old file, and an end.
pub(crate) struct Layout {
    pub head: Vec<u8>,
    /// (old offset, new offset, length)
    pub copies: Vec<(u64, u64, u64)>,
    /// Bytes at the end and where they go (the names of an RPF8).
    pub tail: Option<(u64, Vec<u8>)>,
    pub len: u64,
}

/// Gives data new places, one behind the other. Entries that share their data keep sharing it.
pub(crate) struct Placer {
    align: u64,
    end: u64,
    placed: HashMap<(u64, u64), u64>,
    pub copies: Vec<(u64, u64, u64)>,
}

impl Placer {
    pub(crate) fn new(start: u64, align: u64) -> Self {
        Self { align, end: start.next_multiple_of(align), placed: HashMap::new(), copies: Vec::new() }
    }

    /// The new place of the `len` bytes at `offset` of the old file, which take at least `room`.
    pub(crate) fn place(&mut self, offset: u64, len: u64, room: u64) -> u64 {
        if let Some(at) = self.placed.get(&(offset, len)) {
            return *at;
        }
        let at = self.end;
        self.placed.insert((offset, len), at);
        self.copies.push((offset, at, len));
        self.end = (at + len.max(room)).next_multiple_of(self.align);
        at
    }

    pub(crate) fn end(&self) -> u64 {
        self.end
    }
}

/// An archive read and laid out anew; nothing is written yet.
pub struct Compactor {
    path: PathBuf,
    old_len: u64,
    new_len: u64,
    plan: Plan,
}

impl Compactor {
    /// Lays out the archive at `path` anew, by its kind. `keys` are GTA V's, `gta4_key` is GTA IV's.
    pub fn open(path: &Path, keys: Option<Arc<GtaVKeys>>, gta4_key: Option<&Gta4Key>) -> Result<Self, RpfError> {
        let old_len = std::fs::metadata(path)?.len();
        #[cfg(feature = "rdr2")]
        if crate::Rpf8::file_is_rpf8(path) {
            let layout = crate::rpf8::editor::compact_layout(path)?;
            return Ok(Self::flat(path, old_len, layout, Box::new(crate::rpf8::editor::listing)));
        }
        if Gta4Archive::file_is_gta4(path) {
            let key = gta4_key.cloned();
            let mut magic = [0u8; 4];
            read_exact_at(&File::open(path)?, &mut magic, 0)?;
            if matches!(&magic, b"RPF2" | b"RPF3") {
                let layout = crate::gta4::rpf_editor::compact_layout(path, gta4_key)?;
                let listing = move |p: &Path| crate::gta4::rpf_editor::listing(p, key.as_ref());
                return Ok(Self::flat(path, old_len, layout, Box::new(listing)));
            }
            let layout = crate::gta4::img_editor::compact_layout(path, gta4_key)?;
            let listing = move |p: &Path| crate::gta4::img_editor::listing(p, key.as_ref());
            return Ok(Self::flat(path, old_len, layout, Box::new(listing)));
        }
        let rpf = Arc::new(Rpf7::open(path, keys.clone())?);
        let writer = Box::new(compact_writer(&rpf)?);
        let new_len = writer.measure()?;
        Ok(Self { path: path.to_owned(), old_len, new_len, plan: Plan::Rpf7 { writer, keys } })
    }

    fn flat(path: &Path, old_len: u64, layout: Layout, listing: Listing) -> Self {
        Self { path: path.to_owned(), old_len, new_len: layout.len, plan: Plan::Flat { layout, listing } }
    }

    pub fn old_len(&self) -> u64 {
        self.old_len
    }

    /// The length the archive will have.
    pub fn new_len(&self) -> u64 {
        self.new_len
    }

    /// Writes the archive to `out`, which must not exist, and compares it with the old one: the same
    /// entries with the same stored bytes, or it is an error. The caller removes `out` then.
    pub fn write(self, out: &Path) -> Result<(), RpfError> {
        let file = File::options().write(true).create_new(true).open(out)?;
        match self.plan {
            Plan::Rpf7 { writer, keys } => {
                let mut sink = BufWriter::with_capacity(1 << 20, file);
                writer.write_to(&mut sink)?;
                let file = sink.into_inner().map_err(|e| RpfError::Io(e.into_error()))?;
                file.sync_all()?;
                drop(writer);
                same_rpf7(&Rpf7::open(&self.path, keys.clone())?, &Rpf7::open(out, keys)?)?;
            }
            Plan::Flat { layout, listing } => {
                let old = File::open(&self.path)?;
                write_layout(&old, file, &layout)?;
                same_listing(&old, &listing(&self.path)?, &File::open(out)?, &listing(out)?)?;
            }
        }
        let written = std::fs::metadata(out)?.len();
        if written != self.new_len {
            return Err(differs(&format!("{written} bytes were written instead of {}", self.new_len)));
        }
        Ok(())
    }
}

fn differs(what: &str) -> RpfError {
    RpfError::Edit(format!("the archive written anew is not the same: {what}"))
}

fn write_layout(old: &File, mut out: File, layout: &Layout) -> Result<(), RpfError> {
    out.write_all(&layout.head)?;
    let mut buf = Vec::new();
    for &(from, to, len) in &layout.copies {
        out.seek(SeekFrom::Start(to))?;
        for (at, n) in chunks(len) {
            buf.resize(n, 0);
            read_exact_at(old, &mut buf, from + at)?;
            out.write_all(&buf)?;
        }
    }
    if let Some((at, bytes)) = &layout.tail {
        out.seek(SeekFrom::Start(*at))?;
        out.write_all(bytes)?;
    }
    out.set_len(layout.len)?;
    out.sync_all()?;
    Ok(())
}

/// The pieces (offset, length) `len` bytes are read in.
fn chunks(len: u64) -> impl Iterator<Item = (u64, usize)> {
    (0..len.div_ceil(CHUNK)).map(move |i| (i * CHUNK, CHUNK.min(len - i * CHUNK) as usize))
}

fn same_listing(old: &File, a: &[Stored], new: &File, b: &[Stored]) -> Result<(), RpfError> {
    if a.len() != b.len() {
        return Err(differs(&format!("{} entries instead of {}", b.len(), a.len())));
    }
    for (a, b) in a.iter().zip(b) {
        if a.what != b.what || a.len != b.len || !same_bytes((old, a.offset), (new, b.offset), a.len)? {
            return Err(differs(&a.what));
        }
    }
    Ok(())
}

fn same_bytes(a: (&File, u64), b: (&File, u64), len: u64) -> Result<bool, RpfError> {
    let (mut x, mut y) = (Vec::new(), Vec::new());
    for (at, n) in chunks(len) {
        x.resize(n, 0);
        y.resize(n, 0);
        read_exact_at(a.0, &mut x, a.1 + at)?;
        read_exact_at(b.0, &mut y, b.1 + at)?;
        if x != y {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Everything in `rpf`, copied as stored. An archive in it is written anew as well if it was edited (only
/// then its table is open) and gets smaller by it.
fn compact_writer(rpf: &Arc<Rpf7>) -> Result<ArchiveWriter, RpfError> {
    let mut w = ArchiveWriter::new();
    for id in 1..rpf.entries().len() {
        // Entries no folder lists cannot be reached by the game either.
        if rpf.entry(id).parent.is_none() {
            continue;
        }
        let path = rpf.path_of(id);
        if rpf.entry(id).is_dir() {
            w.add_dir(&path);
            continue;
        }
        match edited_child(rpf, id) {
            Some(child) => {
                let old = child.size();
                let inner = compact_writer(&Arc::new(child))?;
                if inner.measure()? < old {
                    w.add_archive(&path, inner)?;
                } else {
                    w.add_copy(&path, Arc::clone(rpf), id);
                }
            }
            None => w.add_copy(&path, Arc::clone(rpf), id),
        }
    }
    Ok(w)
}

/// The archive at entry `id`, if it is one whose table was written by a modding tool.
fn edited_child(rpf: &Rpf7, id: EntryId) -> Option<Rpf7> {
    if !rpf.entry(id).is_archive() {
        return None;
    }
    rpf.open_child(id).ok().filter(|c| c.encryption() == Encryption::Open)
}

/// The entries of an archive by path: folders (`None`) and files.
fn by_path(rpf: &Rpf7) -> Result<Vec<(String, EntryId, Option<Meta>)>, RpfError> {
    let mut out = Vec::new();
    for id in (1..rpf.entries().len()).filter(|&id| rpf.entry(id).parent.is_some()) {
        let path = rpf.path_of(id);
        let meta = if rpf.entry(id).is_dir() { None } else { Some(existing_meta(rpf, id, &path)?) };
        out.push((path, id, meta));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

fn same_rpf7(old: &Rpf7, new: &Rpf7) -> Result<(), RpfError> {
    let (a, b) = (by_path(old)?, by_path(new)?);
    if a.len() != b.len() {
        return Err(differs(&format!("{} entries instead of {}", b.len(), a.len())));
    }
    for ((path, x, was), (written, y, is)) in a.iter().zip(&b) {
        if path != written {
            return Err(differs(path));
        }
        let (Some(was), Some(is)) = (was, is) else {
            if was.is_some() || is.is_some() {
                return Err(differs(path));
            }
            continue;
        };
        if was.len() != is.len() {
            // Only an archive written anew itself has another length.
            let (Some(x), Some(y)) = (edited_child(old, *x), edited_child(new, *y)) else {
                return Err(differs(path));
            };
            same_rpf7(&x, &y)?;
        } else if was != is || !old.same_stored(*x, new, *y)? {
            return Err(differs(path));
        }
    }
    Ok(())
}

impl Rpf7 {
    /// Whether two entries of the same length are stored with the same bytes.
    fn same_stored(&self, id: EntryId, other: &Rpf7, other_id: EntryId) -> Result<bool, RpfError> {
        match (self.file_span(id), other.file_span(other_id)) {
            (Some((a, len)), Some((b, _))) => same_bytes((self.disk_file(), a), (other.disk_file(), b), len),
            _ => Ok(false),
        }
    }
}
