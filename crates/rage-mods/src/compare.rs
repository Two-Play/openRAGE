//! Finding what a mod actually changed.
//!
//! Entries are matched by name (case-insensitive). Two entries are considered
//! equal when their metadata matches and — for small entries, or always in
//! [`CompareMode::Deep`] — their decoded contents are identical. Raw bytes are
//! compared first; when they differ (e.g. NG-encrypted original vs. an
//! unencrypted OpenIV copy) the decoded data decides.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use rage_crypto::GtaVKeys;
use rage_rpf::vfs;
use rage_rpf::{Entry, EntryId, EntryKind, RawEntry, Rpf7, Rpf8, rpf8};

use crate::overlay::{ModFile, ModFileKind, mods_dir, scan};

/// Entries up to this stored size are always compared by content.
const SMALL_ENTRY: u64 = 256 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompareMode {
    /// Metadata, plus content where that does not settle it. Fast, but a large
    /// entry of the same size at the same place in the file is assumed
    /// unchanged when a few of its bytes are the same as well: changed entries
    /// are written to the end of an archive, but defragmenting can put the
    /// last one back in its old place.
    Quick,
    /// Decode and compare every entry.
    Deep,
}

/// Status of an entry in a modded folder relative to the original.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Unchanged,
    Added,
    Changed,
    /// Only used for [`RemovedEntry`]: present in the original, missing in the mod.
    Removed,
}

#[derive(Debug, Clone)]
pub struct RemovedEntry {
    pub name: String,
    /// Folder or nested archive.
    pub is_dir: bool,
    pub is_archive: bool,
    pub size: u64,
}

/// Comparison of one folder of a modded archive with the original folder.
#[derive(Debug, Clone, Default)]
pub struct FolderDiff {
    /// Mark per child of the modded folder, keyed by lowercase name.
    pub marks: HashMap<String, Mark>,
    /// Children of the original folder that the mod no longer has.
    pub removed: Vec<RemovedEntry>,
}

fn same_raw(a: &RawEntry, b: &RawEntry) -> bool {
    match (a, b) {
        (RawEntry::Binary { data: x, .. }, RawEntry::Binary { data: y, .. }) => x == y,
        // The first 16 bytes are archive bookkeeping, not content.
        (RawEntry::Resource { data: x, .. }, RawEntry::Resource { data: y, .. }) => x.get(16..) == y.get(16..),
        _ => false,
    }
}

/// Decoded contents used for comparison (resources: inflated pages).
fn decoded(rpf: &Rpf7, id: EntryId) -> Option<Vec<u8>> {
    match rpf.entry(id).kind {
        EntryKind::Resource { .. } => rpf.read_resource_pages(id).ok(),
        _ => rpf.read(id).ok(),
    }
}

/// Whether the samples of two entries could be read and are the same.
fn same_sample(a: Option<Vec<u8>>, b: Option<Vec<u8>>) -> bool {
    a.is_some() && a == b
}

/// Whether two non-directory entries hold the same data.
fn files_equal(m: &Rpf7, mid: EntryId, b: &Rpf7, bid: EntryId, mode: CompareMode) -> bool {
    let (me, be) = (m.entry(mid), b.entry(bid));
    if !same_kind_and_size(me, be) {
        return false;
    }
    let stored = me.size().max(be.size());
    if mode == CompareMode::Quick && stored > SMALL_ENTRY {
        let (place, original) = (m.file_span(mid), b.file_span(bid));
        if place == original && same_sample(m.stored_sample(mid), b.stored_sample(bid)) {
            return true;
        }
        if place.map(|p| p.1) != original.map(|p| p.1) {
            return false;
        }
    }
    if let (Ok(x), Ok(y)) = (m.read_raw_entry(mid), b.read_raw_entry(bid))
        && same_raw(&x, &y)
    {
        return true;
    }
    matches!((decoded(m, mid), decoded(b, bid)), (Some(x), Some(y)) if x == y)
}

/// Both binary files of the same size, or both resources with the same flags.
fn same_kind_and_size(me: &Entry, be: &Entry) -> bool {
    match (&me.kind, &be.kind) {
        (EntryKind::Binary { size: s1, .. }, EntryKind::Binary { size: s2, .. }) => s1 == s2,
        (
            EntryKind::Resource { system_flags: f1, graphics_flags: g1, .. },
            EntryKind::Resource { system_flags: f2, graphics_flags: g2, .. },
        ) => (f1, g1) == (f2, g2),
        _ => false,
    }
}

/// Whether two subtrees (directories or nested archives) are identical.
fn subtree_equal(m: &Rpf7, mdir: EntryId, b: &Rpf7, bdir: EntryId, mode: CompareMode) -> bool {
    let mut changes = Vec::new();
    Diff { mode, out: &mut changes, stop_at_first: true }.dirs(m, mdir, b, bdir, "");
    changes.is_empty()
}

fn entry_equal(m: &Rpf7, mid: EntryId, b: &Rpf7, bid: EntryId, mode: CompareMode) -> bool {
    let (me, be) = (m.entry(mid), b.entry(bid));
    match (me.is_dir(), be.is_dir(), me.is_archive(), be.is_archive()) {
        (true, true, _, _) => subtree_equal(m, mid, b, bid, mode),
        (false, false, true, true) => match (m.open_child(mid), b.open_child(bid)) {
            (Ok(mc), Ok(bc)) => subtree_equal(&mc, Rpf7::ROOT, &bc, Rpf7::ROOT, mode),
            _ => files_equal(m, mid, b, bid, mode),
        },
        (false, false, false, false) => files_equal(m, mid, b, bid, mode),
        _ => false,
    }
}

/// Compares the children of one folder (for marking a listing).
pub fn compare_folders(m: &Rpf7, mdir: EntryId, b: &Rpf7, bdir: EntryId, mode: CompareMode) -> FolderDiff {
    let base_children: HashMap<String, EntryId> =
        b.children(bdir).map(|id| (b.entry(id).name.to_ascii_lowercase(), id)).collect();
    let mut diff = FolderDiff::default();
    for mid in m.children(mdir) {
        let key = m.entry(mid).name.to_ascii_lowercase();
        let mark = match base_children.get(&key) {
            None => Mark::Added,
            Some(&bid) if entry_equal(m, mid, b, bid, mode) => Mark::Unchanged,
            Some(_) => Mark::Changed,
        };
        diff.marks.insert(key, mark);
    }
    for (key, &bid) in &base_children {
        if !diff.marks.contains_key(key) {
            let e = b.entry(bid);
            diff.removed.push(RemovedEntry {
                name: e.name.clone(),
                is_dir: e.is_dir() || e.is_archive(),
                is_archive: e.is_archive(),
                size: e.size(),
            });
        }
    }
    diff.removed.sort_by_key(|x| x.name.to_lowercase());
    diff
}

/// Like [`compare_folders`] for GTA IV archives (`.img`, RPF2/RPF3). In
/// [`CompareMode::Quick`], entries of any size at the same place are taken as
/// unchanged after a look at a few of their bytes (an edited copy keeps
/// untouched entries where they were); others are compared by their bytes.
pub fn compare_gta4_folders(
    m: &rage_rpf::Gta4Archive,
    mdir: rage_rpf::Gta4EntryId,
    b: &rage_rpf::Gta4Archive,
    bdir: rage_rpf::Gta4EntryId,
    mode: CompareMode,
) -> FolderDiff {
    let base_children: HashMap<String, rage_rpf::Gta4EntryId> =
        b.children(bdir).map(|id| (b.entry(id).name.to_ascii_lowercase(), id)).collect();
    let mut diff = FolderDiff::default();
    for mid in m.children(mdir) {
        let key = m.entry(mid).name.to_ascii_lowercase();
        let mark = match base_children.get(&key) {
            None => Mark::Added,
            Some(&bid) if gta4_same(m, mid, b, bid, mode) => Mark::Unchanged,
            Some(_) => Mark::Changed,
        };
        diff.marks.insert(key, mark);
    }
    for (key, &bid) in &base_children {
        if !diff.marks.contains_key(key) {
            let e = b.entry(bid);
            diff.removed.push(RemovedEntry {
                name: e.name.clone(),
                is_dir: e.is_dir(),
                is_archive: false,
                size: e.size(),
            });
        }
    }
    diff.removed.sort_by_key(|x| x.name.to_lowercase());
    diff
}

/// Where a GTA IV entry's stored bytes lie; `None` for a folder.
fn gta4_place(k: &rage_rpf::Gta4EntryKind) -> Option<(u64, u64)> {
    use rage_rpf::Gta4EntryKind as K;
    match k {
        K::Dir { .. } => None,
        K::File { offset, stored, .. } | K::Resource { offset, stored, .. } => Some((*offset, *stored)),
    }
}

/// Two folders, or two entries of the same size with the same bytes; see [`CompareMode`].
fn gta4_same(
    m: &rage_rpf::Gta4Archive,
    mid: rage_rpf::Gta4EntryId,
    b: &rage_rpf::Gta4Archive,
    bid: rage_rpf::Gta4EntryId,
    mode: CompareMode,
) -> bool {
    let sampled = || mode == CompareMode::Quick && same_sample(m.stored_sample(mid), b.stored_sample(bid));
    match (gta4_place(&m.entry(mid).kind), gta4_place(&b.entry(bid).kind)) {
        (None, None) => true,
        (Some(x), Some(y)) if x == y && sampled() => true,
        (Some((_, xs)), Some((_, ys))) if xs == ys => {
            matches!((m.read(mid), b.read(bid)), (Ok(x), Ok(y)) if x == y)
        }
        _ => false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    /// A whole file that only exists in mods.
    NewFile,
    /// A replaced top-level file that is not an archive (or could not be opened).
    ReplacedFile,
    /// A replaced file whose content is identical to the original (a redundant copy).
    IdenticalCopy,
    Added,
    Removed,
    Modified,
}

impl ChangeKind {
    /// Every kind, in the order the legend lists them.
    pub const ALL: [ChangeKind; 6] =
        [Self::NewFile, Self::ReplacedFile, Self::IdenticalCopy, Self::Added, Self::Removed, Self::Modified];

    pub fn label(self) -> &'static str {
        match self {
            Self::NewFile => "new file",
            Self::ReplacedFile => "replaced",
            Self::IdenticalCopy => "identical copy",
            Self::Added => "added",
            Self::Removed => "removed",
            Self::Modified => "modified",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Change {
    /// Virtual path relative to the game (as the game sees it).
    pub vpath: String,
    pub kind: ChangeKind,
    pub is_dir: bool,
    pub size: u64,
}

/// Recursive diff of two archive folders. Added/removed folders are reported
/// once, not per entry. With `stop_at_first`, stops after the first change.
struct Diff<'o> {
    mode: CompareMode,
    out: &'o mut Vec<Change>,
    stop_at_first: bool,
}

impl Diff<'_> {
    fn done(&self) -> bool {
        self.stop_at_first && !self.out.is_empty()
    }

    fn dirs(&mut self, m: &Rpf7, mdir: EntryId, b: &Rpf7, bdir: EntryId, prefix: &str) {
        let base_children: HashMap<String, EntryId> =
            b.children(bdir).map(|id| (b.entry(id).name.to_ascii_lowercase(), id)).collect();
        let mut matched = std::collections::HashSet::new();
        for mid in m.children(mdir) {
            if self.done() {
                return;
            }
            if let Some(key) = self.entry(m, mid, b, &base_children, prefix) {
                matched.insert(key);
            }
        }
        self.removed(b, &base_children, &matched, prefix);
    }

    /// Compares one entry of the mod folder with the base entry of the same
    /// name; returns that (lowercase) name if the base has one.
    fn entry(
        &mut self,
        m: &Rpf7,
        mid: EntryId,
        b: &Rpf7,
        base_children: &HashMap<String, EntryId>,
        prefix: &str,
    ) -> Option<String> {
        let me = m.entry(mid);
        let key = me.name.to_ascii_lowercase();
        let path = join(prefix, &me.name);
        let container = me.is_dir() || me.is_archive();
        let Some(&bid) = base_children.get(&key) else {
            self.out.push(Change { vpath: path, kind: ChangeKind::Added, is_dir: container, size: me.size() });
            return None;
        };
        self.pair(m, mid, b, bid, path);
        Some(key)
    }

    fn pair(&mut self, m: &Rpf7, mid: EntryId, b: &Rpf7, bid: EntryId, path: String) {
        let (me, be) = (m.entry(mid), b.entry(bid));
        match (me.is_dir(), be.is_dir(), me.is_archive(), be.is_archive()) {
            (true, true, _, _) => self.dirs(m, mid, b, bid, &path),
            (false, false, true, true) => self.archives(m, mid, b, bid, path),
            (false, false, false, false) => self.files(m, mid, b, bid, path),
            _ => self.out.push(Change {
                vpath: path,
                kind: ChangeKind::Modified,
                is_dir: me.is_dir() || me.is_archive(),
                size: me.size(),
            }),
        }
    }

    /// Nested archives are compared entry by entry; if one cannot be opened,
    /// as whole files.
    fn archives(&mut self, m: &Rpf7, mid: EntryId, b: &Rpf7, bid: EntryId, path: String) {
        match (m.open_child(mid), b.open_child(bid)) {
            (Ok(mc), Ok(bc)) => self.dirs(&mc, Rpf7::ROOT, &bc, Rpf7::ROOT, &path),
            _ => self.files(m, mid, b, bid, path),
        }
    }

    fn files(&mut self, m: &Rpf7, mid: EntryId, b: &Rpf7, bid: EntryId, path: String) {
        if !files_equal(m, mid, b, bid, self.mode) {
            self.out.push(Change { vpath: path, kind: ChangeKind::Modified, is_dir: false, size: m.entry(mid).size() });
        }
    }

    /// The base entries no mod entry `matched`.
    fn removed(
        &mut self,
        b: &Rpf7,
        base_children: &HashMap<String, EntryId>,
        matched: &std::collections::HashSet<String>,
        prefix: &str,
    ) {
        for (key, &bid) in base_children {
            if self.done() {
                return;
            }
            if !matched.contains(key) {
                let be = b.entry(bid);
                self.out.push(Change {
                    vpath: join(prefix, &be.name),
                    kind: ChangeKind::Removed,
                    is_dir: be.is_dir() || be.is_archive(),
                    size: be.size(),
                });
            }
        }
    }
}

/// `name` inside the folder `prefix` (empty for the root).
fn join(prefix: &str, name: &str) -> String {
    if prefix.is_empty() { name.to_owned() } else { format!("{prefix}/{name}") }
}

fn files_identical(a: &Path, b: &Path) -> bool {
    use std::io::Read;
    let (Ok(fa), Ok(fb)) = (std::fs::File::open(a), std::fs::File::open(b)) else { return false };
    if fa.metadata().map(|m| m.len()).ok() != fb.metadata().map(|m| m.len()).ok() {
        return false;
    }
    let (mut ra, mut rb) = (std::io::BufReader::new(fa), std::io::BufReader::new(fb));
    let (mut x, mut y) = (vec![0u8; 1 << 16], vec![0u8; 1 << 16]);
    loop {
        let n = match ra.read(&mut x) {
            Ok(n) => n,
            Err(_) => return false,
        };
        if n == 0 {
            return true;
        }
        if rb.read_exact(&mut y[..n]).is_err() || x[..n] != y[..n] {
            return false;
        }
    }
}

/// Entry changes between two GTA IV image archives (`None` if one cannot be opened).
fn gta4_archive_changes(changed: &Path, original: &Path, rel: &str, mode: CompareMode) -> Option<Vec<Change>> {
    const ROOT: rage_rpf::Gta4EntryId = rage_rpf::Gta4Archive::ROOT;
    let m = rage_rpf::Gta4Archive::open_default(changed).ok()?;
    let b = rage_rpf::Gta4Archive::open_default(original).ok()?;
    proven(mode, |mode| {
        let mut out = Vec::new();
        gta4_folder_changes((&m, ROOT), (&b, ROOT), rel, mode, &mut out);
        Some(out)
    })
}

/// Changes in one folder of a GTA IV archive, descending into folders both have.
fn gta4_folder_changes(
    (m, mdir): (&rage_rpf::Gta4Archive, rage_rpf::Gta4EntryId),
    (b, bdir): (&rage_rpf::Gta4Archive, rage_rpf::Gta4EntryId),
    prefix: &str,
    mode: CompareMode,
    out: &mut Vec<Change>,
) {
    let d = compare_gta4_folders(m, mdir, b, bdir, mode);
    let mut names: Vec<(&String, &Mark)> = d.marks.iter().collect();
    names.sort_by(|x, y| x.0.cmp(y.0));
    for (key, mark) in names {
        let Some(id) = m.find_child(mdir, key) else { continue };
        let e = m.entry(id);
        let vpath = format!("{prefix}/{}", e.name);
        match (e.is_dir(), mark, b.find_child(bdir, key)) {
            (true, Mark::Unchanged, Some(bid)) if b.entry(bid).is_dir() => {
                gta4_folder_changes((m, id), (b, bid), &vpath, mode, out);
            }
            (_, Mark::Unchanged, _) => {}
            (is_dir, Mark::Added, _) => out.push(Change { vpath, kind: ChangeKind::Added, is_dir, size: e.size() }),
            (is_dir, _, _) => out.push(Change { vpath, kind: ChangeKind::Modified, is_dir, size: e.size() }),
        }
    }
    for r in &d.removed {
        out.push(Change {
            vpath: format!("{prefix}/{}", r.name),
            kind: ChangeKind::Removed,
            is_dir: r.is_dir,
            size: r.size,
        });
    }
}

/// Changes between two RDR2 archives and those inside them, entry by entry; `None` if the entries of one cannot be
/// read. An entry is known by its hash: it may have no name.
fn rpf8_changes(m: &Rpf8, b: &Rpf8, mode: CompareMode, prefix: &str) -> Option<Vec<Change>> {
    let (changed, original) = (m.entries()?, b.entries()?);
    let mut left: HashMap<(u32, u8), usize> =
        original.iter().enumerate().map(|(i, e)| ((e.hash, e.ext_id), i)).collect();
    let mut out = Vec::new();
    let mut push = |rpf: &Rpf8, i: usize, e: &rpf8::Entry, kind| {
        out.push(Change { vpath: join(prefix, &rpf.entry_name(i)), kind, is_dir: e.ext_id == 0, size: e.size() });
    };
    let mut nested = Vec::new();
    for (i, e) in changed.iter().enumerate() {
        let Some(base) = left.remove(&(e.hash, e.ext_id)).map(|i| &original[i]) else {
            push(m, i, e, ChangeKind::Added);
            continue;
        };
        let at = join(prefix, &m.entry_name(i));
        // An archive that moved was changed, and places in it are counted from its own start.
        let mode = if e.offset == base.offset { mode } else { CompareMode::Deep };
        let inside = || rpf8_changes(&m.open_child(e).ok()?, &b.open_child(base).ok()?, mode, &at);
        match (e.ext_id == 0).then(inside).flatten() {
            Some(found) => nested.extend(found),
            None if rpf8_same(m, e, b, base, mode) => {}
            None => push(m, i, e, ChangeKind::Modified),
        }
    }
    let mut removed: Vec<usize> = left.into_values().collect();
    removed.sort_unstable();
    for i in removed {
        push(b, i, &original[i], ChangeKind::Removed);
    }
    out.extend(nested);
    Some(out)
}

/// Whether two entries of RDR2 archives hold the same data; see [`CompareMode`].
fn rpf8_same(m: &Rpf8, me: &rpf8::Entry, b: &Rpf8, be: &rpf8::Entry, mode: CompareMode) -> bool {
    if (me.is_resource, me.size_or_flags) != (be.is_resource, be.size_or_flags) {
        return false;
    }
    // Stored in another way, the same data has another size there.
    let alike = (me.compression, me.key_id) == (be.compression, be.key_id);
    if mode == CompareMode::Quick && alike && me.size_on_disk.max(be.size_on_disk) > SMALL_ENTRY {
        if me.size_on_disk != be.size_on_disk {
            return false;
        }
        if me.offset == be.offset && same_sample(m.stored_sample(me), b.stored_sample(be)) {
            return true;
        }
    }
    if alike && matches!((m.read_stored(me), b.read_stored(be)), (Ok(x), Ok(y)) if x == y) {
        return true;
    }
    matches!((m.read(me), b.read(be)), (Ok(x), Ok(y)) if x == y)
}

/// Where OpenRAGE keeps the originals of game files it changed in place
/// (GTA IV, when writing into the game folder is chosen).
pub fn originals_dir(game_dir: &Path) -> Option<std::path::PathBuf> {
    Some(mods_dir(game_dir)?.join(crate::overlay::OPENRAGE_FOLDER).join(crate::overlay::ORIGINALS_FOLDER))
}

/// Changes made to the game's own files (compared with the kept originals):
/// entries of changed image archives, or the whole file for anything else.
pub fn list_game_changes(game_dir: &Path) -> Vec<Change> {
    let Some(root) = originals_dir(game_dir) else { return Vec::new() };
    let mut files = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_none_or(|x| x != "openrage-tmp") {
                files.push(p);
            }
        }
    }
    files.sort();
    let mut out = Vec::new();
    for original in files {
        let rel = original.strip_prefix(&root).unwrap_or(&original).to_string_lossy().replace('\\', "/");
        let Some(current) = vfs::find_case_insensitive(game_dir, &rel).filter(|p| p.is_file()) else { continue };
        if files_identical(&current, &original) {
            continue;
        }
        let size = std::fs::metadata(&current).map_or(0, |m| m.len());
        if rage_rpf::Gta4Archive::file_is_gta4(&original)
            && let Some(found) = gta4_archive_changes(&current, &original, &rel, CompareMode::Quick)
        {
            out.extend(found);
            continue;
        }
        out.push(Change { vpath: rel, kind: ChangeKind::ReplacedFile, is_dir: false, size });
    }
    out
}

/// Every change of every file in the mods folder, relative to the game.
///
/// `progress` is called before each mod file with (index, total, path).
pub fn list_changes(
    game_dir: &Path,
    keys: Option<Arc<GtaVKeys>>,
    mode: CompareMode,
    progress: &mut dyn FnMut(usize, usize, &str),
) -> Vec<Change> {
    let all = list_changes_while(game_dir, keys, mode, &mut |i, n, p| {
        progress(i, n, p);
        true
    });
    all.unwrap_or_default()
}

/// [`list_changes`] that ends before the next mod file, with `None`, once `progress` says `false`.
pub fn list_changes_while(
    game_dir: &Path,
    keys: Option<Arc<GtaVKeys>>,
    mode: CompareMode,
    progress: &mut dyn FnMut(usize, usize, &str) -> bool,
) -> Option<Vec<Change>> {
    let Some(mods) = mods_dir(game_dir) else { return Some(Vec::new()) };
    let files: Vec<ModFile> = scan(game_dir);
    let ctx = ModsCompare { game_dir, mods: &mods, keys, mode };
    let mut out = Vec::new();
    for (i, f) in files.iter().enumerate() {
        if !progress(i, files.len(), &f.rel) {
            return None;
        }
        ctx.file_changes(f, &mut out);
    }
    Some(out)
}

/// What [`list_changes`] compares: the game, its mods folder and how.
struct ModsCompare<'a> {
    game_dir: &'a Path,
    mods: &'a Path,
    keys: Option<Arc<GtaVKeys>>,
    mode: CompareMode,
}

impl ModsCompare<'_> {
    /// The changes one mod file makes.
    fn file_changes(&self, f: &ModFile, out: &mut Vec<Change>) {
        if crate::overlay::is_rdr2(self.game_dir) {
            self.rdr2_changes(f, out);
            return;
        }
        if let Some(change) = self.whole_file_change(f) {
            out.push(change);
            return;
        }
        let (Some(mod_path), Some(base_path)) =
            (vfs::find_case_insensitive(self.mods, &f.rel), vfs::find_case_insensitive(self.game_dir, &f.rel))
        else {
            return;
        };
        if files_identical(&mod_path, &base_path) {
            out.push(whole_file(f, ChangeKind::IdenticalCopy));
            return;
        }
        // GTA IV archives: one level of entries, compared by name.
        if f.is_archive
            && rage_rpf::Gta4Archive::file_is_gta4(&base_path)
            && let Some(found) = gta4_archive_changes(&mod_path, &base_path, &f.rel, self.mode)
        {
            push_or_identical(f, found, out);
            return;
        }
        self.rpf7_changes(f, &mod_path, &base_path, out);
    }

    /// RDR2: each file in lml/replace stands for one inside a game archive. An archive is compared with that one,
    /// entry by entry; anything else is a replaced file.
    fn rdr2_changes(&self, f: &ModFile, out: &mut Vec<Change>) {
        if f.kind == ModFileKind::New {
            out.push(whole_file(f, ChangeKind::NewFile));
            return;
        }
        let compare = || match vfs::resolve(self.game_dir, &f.rel, None).ok()? {
            vfs::Node::Rpf8Dir(original, dir) if dir.is_empty() => {
                let changed = Rpf8::open_default(&f.path).ok()?;
                proven(self.mode, |mode| rpf8_changes(&changed, &original, mode, &f.rel))
            }
            _ => None,
        };
        match f.is_archive.then(compare).flatten() {
            Some(found) => push_or_identical(f, found, out),
            None => out.push(whole_file(f, ChangeKind::ReplacedFile)),
        }
    }

    /// Mod files that are not compared with the game's: new files.
    fn whole_file_change(&self, f: &ModFile) -> Option<Change> {
        // GTA VI: a loose file stands for one inside an archive.
        if crate::overlay::gta6_split(self.game_dir, &f.rel).is_some() {
            return Some(self.gta6_change(f));
        }
        (f.kind == ModFileKind::New).then(|| whole_file(f, ChangeKind::NewFile))
    }

    /// A loose file for a GTA VI archive: new, the same as the game's or another.
    fn gta6_change(&self, f: &ModFile) -> Change {
        if f.kind == ModFileKind::New {
            return whole_file(f, ChangeKind::NewFile);
        }
        let read = |node: Result<vfs::Node, rage_rpf::RpfError>| match node {
            Ok(vfs::Node::Rpf9File(rpf, i)) => rpf.read_at(i).ok(),
            _ => None,
        };
        let now = read(crate::overlay::resolve(self.game_dir, &f.rel, None).map(|(node, _)| node));
        let same = now.is_some() && now == read(vfs::resolve(self.game_dir, &f.rel, None));
        whole_file(f, if same { ChangeKind::IdenticalCopy } else { ChangeKind::ReplacedFile })
    }

    /// GTA V archives entry by entry, anything else as a replaced file.
    fn rpf7_changes(&self, f: &ModFile, mod_path: &Path, base_path: &Path, out: &mut Vec<Change>) {
        let archives = if f.is_archive {
            Rpf7::open(mod_path, self.keys.clone()).ok().zip(Rpf7::open(base_path, self.keys.clone()).ok())
        } else {
            None
        };
        match archives {
            Some((m, b)) => {
                let found = proven(self.mode, |mode| {
                    let mut found = Vec::new();
                    let mut diff = Diff { mode, out: &mut found, stop_at_first: false };
                    diff.dirs(&m, Rpf7::ROOT, &b, Rpf7::ROOT, &f.rel);
                    Some(found)
                });
                push_or_identical(f, found.unwrap_or_default(), out);
            }
            None => out.push(whole_file(f, ChangeKind::ReplacedFile)),
        }
    }
}

/// The changes `compare` finds in `mode`. None at all makes the file a copy that can be deleted, so that is looked at
/// entry by entry.
fn proven(mode: CompareMode, compare: impl Fn(CompareMode) -> Option<Vec<Change>>) -> Option<Vec<Change>> {
    match compare(mode)? {
        found if found.is_empty() && mode == CompareMode::Quick => compare(CompareMode::Deep),
        found => Some(found),
    }
}

/// A change of a mod file as a whole.
fn whole_file(f: &ModFile, kind: ChangeKind) -> Change {
    Change { vpath: f.rel.clone(), kind, is_dir: false, size: f.size }
}

/// The entry changes of an archive, or the archive as an identical copy if
/// there are none.
fn push_or_identical(f: &ModFile, found: Vec<Change>, out: &mut Vec<Change>) {
    let empty = found.is_empty();
    out.extend(found);
    if empty {
        out.push(whole_file(f, ChangeKind::IdenticalCopy));
    }
}
