//! Change journal for the mods folder, so every change can be undone.
//!
//! Stored in `<mods>/.openrage/journal/` (OpenIV ignores it): one small text
//! file per change, plus a binary file with the bytes the change overwrote.
//! Changes are undone in reverse order; all changes of one package install
//! share a group and can be undone together (uninstall).
//!
//! The journal's files are read back as instructions for what to write and
//! delete, so packages and plugins must not be able to write into its folder,
//! and an entry that points outside the game is never undone.
//!
//! An entry that cannot be read is listed as damaged instead of being left out:
//! undoing the changes before it would be out of order and corrupt archives.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, bail};
use rage_mods::overlay::OPENRAGE_FOLDER;
use rage_rpf::{Backup, CommitStats, RpfError, vfs};

/// How often a new entry moves on to the next number when another writer took its own.
const ID_ATTEMPTS: u32 = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// A file was created in the mods folder (copy of a game archive, or a new
    /// archive); undo deletes it.
    Created,
    /// An archive was edited in place (undo: restore the backup): its copy in
    /// the mods folder, or the game's own file if `in_game` (GTA IV, written
    /// into the game on request).
    Edited { old_len: u64, new_len: u64, in_game: bool },
    /// A loose file was written (in the game folder if `in_game`, else in mods);
    /// undo restores the previous content or deletes the file if it did not exist.
    FileWritten { in_game: bool, existed: bool },
    /// A folder was created with the `levels - 1` folders above it that were missing, too;
    /// undo removes them as far as they are empty.
    FolderCreated { in_game: bool, levels: u64 },
    /// An empty folder of the mods folder was removed; undo creates it again.
    FolderRemoved,
    /// A file or folder was renamed or moved from `from` to the entry's path; undo moves it back.
    /// Each path is in the game folder or in the mods folder.
    Moved { from: String, from_in_game: bool, in_game: bool },
    /// The entry's file cannot be read back, so what it changed is unknown. `locked`
    /// if reading it was denied: it may be fine once that is fixed, so it is kept.
    Damaged { reason: String, locked: bool },
}

impl Kind {
    /// Whether the entry's path is in the game folder itself, not in the mods folder.
    pub fn in_game(&self) -> bool {
        match self {
            Self::Edited { in_game, .. }
            | Self::FileWritten { in_game, .. }
            | Self::FolderCreated { in_game, .. }
            | Self::Moved { in_game, .. } => *in_game,
            Self::Created | Self::FolderRemoved | Self::Damaged { .. } => false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub id: u64,
    /// Unix time.
    pub time: u64,
    pub kind: Kind,
    /// Path relative to the mods folder (or the game folder for files written there).
    pub archive: String,
    pub description: String,
    /// Package (or other batch) this change belongs to.
    pub group: Option<String>,
    /// Part of a step: [`Journal::undo_last`] undoes the whole group at once.
    pub step: bool,
}

impl Entry {
    /// Whether [`Journal::discard_newest`] may remove this entry: undo can never take it back,
    /// being damaged or naming a path outside the game.
    pub fn discardable(&self) -> bool {
        match self.kind {
            Kind::Damaged { locked, .. } => !locked,
            _ => self.unsafe_path().is_some(),
        }
    }

    /// The paths the change is about: the entry's own, and where a moved file came from.
    fn paths(&self) -> impl Iterator<Item = &str> {
        let from = match &self.kind {
            Kind::Moved { from, .. } => Some(from.as_str()),
            _ => None,
        };
        std::iter::once(self.archive.as_str()).chain(from)
    }

    /// The first path of the change that must not be joined to a folder. The paths come from a file on disk.
    fn unsafe_path(&self) -> Option<&str> {
        let of_folder = matches!(self.kind, Kind::FolderCreated { .. } | Kind::FolderRemoved | Kind::Moved { .. });
        self.paths().find(|p| vfs::safe_relative_path(p).is_none() || (of_folder && is_bookkeeping(p)))
    }

    /// Whether both changes are about the same file, or one is about a folder the other's file is in.
    fn overlaps(&self, other: &Entry) -> bool {
        let below = |a: &str, b: &str| {
            let (a, b) = (a.to_ascii_lowercase(), b.to_ascii_lowercase());
            a == b || a.strip_prefix(&b).is_some_and(|rest| rest.starts_with('/'))
        };
        let moves = |e: &Entry| matches!(e.kind, Kind::Moved { .. });
        self.paths().any(|a| {
            other
                .paths()
                .any(|b| a.eq_ignore_ascii_case(b) || (moves(other) && below(a, b)) || (moves(self) && below(b, a)))
        })
    }

    /// Why undo refuses this entry whatever the game's files look like, if it does.
    fn refusal(&self) -> Option<String> {
        const DISCARD: &str = "discard it in History or with `openrage undo --discard-damaged`";
        match &self.kind {
            Kind::Damaged { reason, locked } => {
                let way_out = if *locked { "make its file readable and try again" } else { DISCARD };
                Some(format!(
                    "change {} is damaged and cannot be undone ({reason}), nor can the changes before it: {way_out}",
                    self.id
                ))
            }
            _ => self.unsafe_path().map(|path| {
                format!(
                    "change {} names \"{path}\", which is not a path inside the game: not undone; {DISCARD}",
                    self.id
                )
            }),
        }
    }
}

pub struct Journal {
    mods: PathBuf,
    dir: PathBuf,
    group: Option<String>,
    step: bool,
}

impl Journal {
    pub fn new(mods: &Path) -> Self {
        Self { mods: mods.to_owned(), dir: mods.join(OPENRAGE_FOLDER).join("journal"), group: None, step: false }
    }

    /// Records following changes as part of `group`.
    pub fn grouped(mut self, group: Option<&str>) -> Self {
        self.group = group.map(str::to_owned);
        self
    }

    /// Whether changes are recorded as part of a group already.
    pub fn is_grouped(&self) -> bool {
        self.group.is_some()
    }

    /// Records following changes as one step named `name` (e.g. the files of
    /// one drop): undoing the newest of them undoes them all.
    pub fn one_step(mut self, name: &str) -> Self {
        self.group = Some(name.to_owned());
        self.step = true;
        self
    }

    /// A name for a new step: `description` with the number its first change gets.
    pub fn step_name(&self, description: &str) -> String {
        // An unreadable journal folder is reported by the change that follows.
        format!("{description} (change {})", self.next_id().unwrap_or(1))
    }

    /// The game folder: the overlay folder's parent, two levels up for
    /// RDR2's `lml/replace`.
    fn game_dir(&self) -> PathBuf {
        let parent = self.mods.parent().map(Path::to_path_buf).unwrap_or_default();
        let name_is = |p: &Path, n: &str| p.file_name().is_some_and(|f| f.to_string_lossy().eq_ignore_ascii_case(n));
        if name_is(&self.mods, "replace") && name_is(&parent, "lml") {
            return parent.parent().map(Path::to_path_buf).unwrap_or_default();
        }
        parent
    }

    /// One more than the highest number among the journal's file names. The files are not read, so a
    /// damaged entry still keeps its number and is never overwritten.
    fn next_id(&self) -> Result<u64> {
        let context = || format!("reading {}", self.dir.display());
        let rd = match fs::read_dir(&self.dir) {
            Ok(rd) => rd,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(1),
            Err(e) => return Err(e).with_context(context),
        };
        let mut highest = 0;
        for f in rd {
            let name = f.with_context(context)?.file_name().to_string_lossy().into_owned();
            let number = [".txt", ".bin", ".tmp"].iter().find_map(|suffix| name.strip_suffix(suffix));
            highest = highest.max(number.and_then(|n| n.parse::<u64>().ok()).unwrap_or(0));
        }
        highest.checked_add(1).with_context(|| format!("{}: no entry number is left", self.dir.display()))
    }

    fn write(&self, kind: &Kind, path: &str, description: &str, data: Option<&[u8]>) -> Result<u64> {
        self.write_kept(kind, path, description, data.map(Kept::Bytes))
    }

    fn write_kept(&self, kind: &Kind, path: &str, description: &str, data: Option<Kept>) -> Result<u64> {
        fs::create_dir_all(&self.dir).with_context(|| format!("creating {}", self.dir.display()))?;
        let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let mut text = format!("time={time}\narchive={path}\ndescription={}\n", description.replace('\n', " "));
        if let Some(g) = &self.group {
            text.push_str(&format!("group={}\n", g.replace('\n', " ")));
        }
        if self.step {
            text.push_str("step=true\n");
        }
        match kind {
            Kind::Created => text.push_str("kind=created\n"),
            Kind::Edited { old_len, new_len, in_game } => text.push_str(&format!(
                "kind=edited\nold_len={old_len}\nnew_len={new_len}{}\n",
                if *in_game { "\nin_game=true" } else { "" }
            )),
            Kind::FileWritten { in_game, existed } => {
                text.push_str(&format!("kind=file\nin_game={in_game}\nexisted={existed}\n"))
            }
            Kind::FolderCreated { in_game, levels } => {
                text.push_str(&format!("kind=folder\nin_game={in_game}\nlevels={levels}\n"))
            }
            Kind::FolderRemoved => text.push_str("kind=folder-removed\n"),
            Kind::Moved { from, from_in_game, in_game } => {
                text.push_str(&format!("kind=moved\nfrom={from}\nfrom_in_game={from_in_game}\nin_game={in_game}\n"))
            }
            Kind::Damaged { .. } => unreachable!("only read back, never recorded"),
        }
        let mut id = self.next_id()?;
        for _ in 0..ID_ATTEMPTS {
            match self.create_entry(id, &text, data.as_ref()) {
                Ok(()) => return Ok(id),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => id = id.saturating_add(1),
                Err(e) => return Err(e).with_context(|| format!("writing entry {id} in {}", self.dir.display())),
            }
        }
        bail!("{}: no free entry number; is something else writing the journal?", self.dir.display())
    }

    /// Creates the files of entry `id` without ever overwriting one; on failure none of them is left.
    fn create_entry(&self, id: u64, text: &str, data: Option<&Kept>) -> io::Result<()> {
        let bin = self.dir.join(format!("{id:06}.bin"));
        match data {
            Some(Kept::Bytes(data)) => create_file(&bin, data)?,
            Some(Kept::File(path)) => link_or_copy(path, &bin)?,
            None => {}
        }
        // The text file is written last: an entry only counts once it is complete.
        let written = self.publish_text(id, text);
        if written.is_err() && data.is_some() {
            let _ = fs::remove_file(&bin);
        }
        written
    }

    /// Writes the text file of entry `id` under a temporary name and renames it when complete, so
    /// that a listing taken meanwhile never reads half of it. Only one writer at a time can create
    /// the temporary file, which keeps the rename from replacing another writer's entry.
    fn publish_text(&self, id: u64, text: &str) -> io::Result<()> {
        let tmp = self.dir.join(format!("{id:06}.tmp"));
        let txt = self.dir.join(format!("{id:06}.txt"));
        create_file(&tmp, text.as_bytes())?;
        let published = match txt.try_exists() {
            Ok(false) => fs::rename(&tmp, &txt),
            Ok(true) => Err(io::ErrorKind::AlreadyExists.into()),
            Err(e) => Err(e),
        };
        if published.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        published
    }

    /// Removes entry `id` without undoing it.
    fn drop_entry(&self, id: u64) -> Result<()> {
        // The text file goes first: without it the entry no longer counts.
        let txt = self.dir.join(format!("{id:06}.txt"));
        fs::remove_file(&txt).with_context(|| format!("removing {}", txt.display()))?;
        let _ = fs::remove_file(self.dir.join(format!("{id:06}.bin")));
        Ok(())
    }

    /// Runs an archive commit on `path` that hands its backup to `record` before it writes. A commit
    /// that fails after that is rolled back and its entry removed: an entry for a half-written archive
    /// cannot be undone and would block every undo before it.
    pub(crate) fn recorded_commit(
        &self,
        path: &Path,
        record: &mut dyn FnMut(&Backup) -> Result<u64, RpfError>,
        commit: impl FnOnce(&mut dyn FnMut(&Backup) -> Result<(), RpfError>) -> Result<CommitStats, RpfError>,
    ) -> Result<CommitStats> {
        let mut recorded = None;
        let result = commit(&mut |backup| {
            recorded = Some((record(backup)?, backup.clone()));
            Ok(())
        });
        let error = match result {
            Ok(stats) => return Ok(stats),
            Err(e) => anyhow::Error::new(e),
        };
        let Some((id, backup)) = recorded else { return Err(error) };
        if let Err(e) = backup.roll_back(path) {
            return Err(error.context(format!(
                "{} could not be put back either ({e}); the change stays in the journal",
                path.display()
            )));
        }
        match self.drop_entry(id) {
            Ok(()) => Err(error),
            Err(e) => Err(error.context(format!("the archive was put back, but its journal entry stays ({e:#})"))),
        }
    }

    pub fn record_created(&self, path: &str, description: &str) -> Result<u64> {
        self.write(&Kind::Created, path, description, None)
    }

    pub fn record_edit(&self, archive: &str, description: &str, backup: &Backup) -> Result<u64> {
        let kind = Kind::Edited { old_len: backup.old_len, new_len: backup.new_len, in_game: false };
        self.write(&kind, archive, description, Some(&backup.region))
    }

    /// Like [`Self::record_edit`] for an archive in the game folder itself.
    pub fn record_game_edit(&self, archive: &str, description: &str, backup: &Backup) -> Result<u64> {
        let kind = Kind::Edited { old_len: backup.old_len, new_len: backup.new_len, in_game: true };
        self.write(&kind, archive, description, Some(&backup.region))
    }

    /// Drops every entry that changed `path` in the game folder (after the
    /// original file was put back, they cannot be undone any more).
    pub fn forget_game_file(&self, path: &str) -> Result<usize> {
        let mut n = 0;
        for e in self.entries()? {
            let in_game =
                matches!(e.kind, Kind::Edited { in_game: true, .. } | Kind::FileWritten { in_game: true, .. });
            if in_game && e.archive.eq_ignore_ascii_case(path) {
                self.drop_entry(e.id)?;
                n += 1;
            }
        }
        Ok(n)
    }

    /// Writes a loose file (relative to the game folder if `in_game`, else to
    /// the mods folder), recording its previous content first.
    pub fn write_file(&self, in_game: bool, rel: &str, data: &[u8], description: &str) -> Result<PathBuf> {
        let safe = vfs::safe_relative_path(rel).with_context(|| format!("{rel}: not a valid relative path"))?;
        refuse_bookkeeping(rel)?;
        let root = self.root(in_game);
        if in_game && crate::gta6::install::is_gta6(&root) {
            bail!("{rel}: the game folder of GTA VI is never changed, only its mods folder");
        }
        let path = vfs::find_case_insensitive(&root, rel).unwrap_or_else(|| root.join(safe));
        // Refused before anything is recorded: such an entry could never be undone.
        if path.is_dir() {
            bail!("writing {}: it is a folder", path.display());
        }
        let previous = path
            .is_file()
            .then(|| fs::read(&path))
            .transpose()
            .with_context(|| format!("reading {}", path.display()))?;
        let kind = Kind::FileWritten { in_game, existed: previous.is_some() };
        let id = self.write(&kind, rel, description, previous.as_deref())?;
        if let Err(e) = create_and_write(&path, data) {
            return Err(self.take_back(id, &path, previous.as_deref(), e));
        }
        Ok(path)
    }

    /// Puts the complete file `written` in the place of `rel` in the mods folder, which must be on the same
    /// disk. The old file is kept for undo as it is, without copying it: archives can be many gigabytes.
    pub fn swap_file(&self, rel: &str, written: &Path, description: &str) -> Result<()> {
        vfs::safe_relative_path(rel).with_context(|| format!("{rel}: not a valid relative path"))?;
        refuse_bookkeeping(rel)?;
        let path = vfs::find_case_insensitive(&self.mods, rel).filter(|p| p.is_file()).context("no such file")?;
        let meta = fs::symlink_metadata(&path).with_context(|| format!("reading {}", path.display()))?;
        if meta.is_symlink() {
            bail!("{} is a link to another file, which is left as it is", path.display());
        }
        let permissions = meta.permissions();
        fs::set_permissions(written, permissions).with_context(|| format!("writing {}", written.display()))?;
        // Recorded as a file that was written: undo puts the old one back.
        let kind = Kind::FileWritten { in_game: false, existed: true };
        let id = self.write_kept(&kind, rel, description, Some(Kept::File(&path)))?;
        if let Err(e) = fs::rename(written, &path) {
            let error = anyhow!(e).context(format!("writing {}", path.display()));
            // Nothing was changed, so the entry has nothing to undo.
            return Err(match self.drop_entry(id) {
                Ok(()) => error,
                Err(e) => error.context(format!("the journal entry of the failed change stays ({e:#})")),
            });
        }
        Ok(())
    }

    /// After a failed write: puts `path` back as it was and removes entry `id`. The entry stays if the
    /// previous content could not be restored, as it then holds the only copy of it.
    fn take_back(&self, id: u64, path: &Path, previous: Option<&[u8]>, error: anyhow::Error) -> anyhow::Error {
        let restored = match previous {
            // A file that may not be written at all still has its content.
            Some(old) => fs::read(path).is_ok_and(|now| now == old) || fs::write(path, old).is_ok(),
            None => !path.is_file() || fs::remove_file(path).is_ok(),
        };
        if !restored {
            return error.context(format!("{} could not be put back; undo the change to restore it", path.display()));
        }
        match self.drop_entry(id) {
            Ok(()) => error,
            Err(e) => error.context(format!("the journal entry of the failed change stays ({e:#})")),
        }
    }

    /// Deletes a loose file in the mods folder, keeping its content for undo.
    pub fn delete_file(&self, rel: &str, description: &str) -> Result<()> {
        vfs::safe_relative_path(rel).with_context(|| format!("{rel}: not a valid relative path"))?;
        refuse_bookkeeping(rel)?;
        let path = vfs::find_case_insensitive(&self.mods, rel).filter(|p| p.is_file()).context("no such file")?;
        let previous = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        // Undo puts it back under the name it had, not the one asked for.
        let on_disk = path.strip_prefix(&self.mods).map_or(rel.to_owned(), |p| p.to_string_lossy().replace('\\', "/"));
        // Recorded as "written, existed": undo restores the content.
        let kind = Kind::FileWritten { in_game: false, existed: true };
        let id = self.write(&kind, &on_disk, description, Some(&previous))?;
        if let Err(e) = fs::remove_file(&path) {
            let error = anyhow!(e).context(format!("removing {}", path.display()));
            return Err(self.take_back(id, &path, Some(&previous), error));
        }
        Ok(())
    }

    /// Copies the file `source` to `rel`, like [`Self::write_file`], but without reading it into memory when
    /// there is no file there yet: archives can be many gigabytes.
    pub fn copy_file(&self, in_game: bool, rel: &str, source: &Path, description: &str) -> Result<PathBuf> {
        let root = self.root(in_game);
        let read = || fs::read(source).with_context(|| format!("reading {}", source.display()));
        if vfs::find_case_insensitive(&root, rel).is_some() {
            return self.write_file(in_game, rel, &read()?, description);
        }
        // Checks the path, records the change and creates the file.
        let path = self.write_file(in_game, rel, &[], description)?;
        // Not `fs::copy`, which takes a read-only flag along.
        let copied = fs::File::open(source).and_then(|mut from| {
            let mut to = OpenOptions::new().write(true).truncate(true).open(&path)?;
            io::copy(&mut from, &mut to)
        });
        copied.with_context(|| format!("copying {} to {}", source.display(), path.display()))?;
        Ok(path)
    }

    /// Creates the folder `rel` and those above it that are missing, as one change. Fails if it is there.
    pub fn create_folder(&self, in_game: bool, rel: &str, description: &str) -> Result<PathBuf> {
        let rel = rel.trim_matches('/');
        let safe = vfs::safe_relative_path(rel).with_context(|| format!("{rel}: not a valid relative path"))?;
        refuse_bookkeeping(rel)?;
        let root = self.root(in_game);
        if in_game && crate::gta6::install::is_gta6(&root) {
            bail!("{rel}: the game folder of GTA VI is never changed, only its mods folder");
        }
        // The folders that are there, as they are spelled on disk.
        let mut path = root;
        let mut missing = 0;
        for part in safe.components() {
            let part = part.as_os_str().to_string_lossy();
            match vfs::match_case_insensitive(&path, &part).filter(|_| missing == 0) {
                Some(there) if there.is_dir() => path = there,
                Some(there) => bail!("{} is a file", there.display()),
                None => {
                    path.push(part.as_ref());
                    missing += 1;
                }
            }
        }
        if missing == 0 {
            bail!("{rel} is there already");
        }
        let id = self.write(&Kind::FolderCreated { in_game, levels: missing }, rel, description, None)?;
        if let Err(e) = fs::create_dir_all(&path) {
            let _ = self.drop_entry(id);
            return Err(e).with_context(|| format!("creating {}", path.display()));
        }
        Ok(path)
    }

    /// Renames or moves a file or folder from one place (in the game folder or not, path) to another, where
    /// nothing may be yet (apart from a change of the name's case).
    pub fn move_path(&self, from: (bool, &str), to: (bool, &str), description: &str) -> Result<()> {
        for (in_game, rel) in [from, to] {
            vfs::safe_relative_path(rel).with_context(|| format!("{rel}: not a valid relative path"))?;
            refuse_bookkeeping(rel)?;
            if in_game && crate::gta6::install::is_gta6(&self.game_dir()) {
                bail!("{rel}: the game folder of GTA VI is never changed, only its mods folder");
            }
        }
        let (from_root, to_root) = (self.root(from.0), self.root(to.0));
        // Undo gives it back the name it had, not the one asked for.
        let source = vfs::find_case_insensitive(&from_root, from.1).with_context(|| format!("{} not found", from.1))?;
        if self.mods.starts_with(&source) {
            bail!("{}: the folder with OpenRAGE's own data cannot be moved", from.1);
        }
        let on_disk = relative_to(&from_root, &source).unwrap_or_else(|| from.1.to_owned());
        let kind = Kind::Moved { from: on_disk.clone(), from_in_game: from.0, in_game: to.0 };
        let id = self.write(&kind, to.1, description, None)?;
        move_file((&from_root, &on_disk), (&to_root, to.1)).inspect_err(|_| {
            // Nothing was moved, so the entry has nothing to undo.
            let _ = self.drop_entry(id);
        })
    }

    /// Deletes a file or a folder with everything in it from the mods folder, each file kept for undo.
    pub fn delete_tree(&self, rel: &str, description: &str) -> Result<usize> {
        let path = vfs::find_case_insensitive(&self.mods, rel).with_context(|| format!("{rel} not found"))?;
        // A link to a folder is not followed.
        if !fs::symlink_metadata(&path)?.is_dir() {
            self.delete_file(rel, description)?;
            return Ok(1);
        }
        vfs::safe_relative_path(rel).with_context(|| format!("{rel}: not a valid relative path"))?;
        refuse_bookkeeping(rel)?;
        let mut files = 0;
        for entry in fs::read_dir(&path).with_context(|| format!("reading {}", path.display()))? {
            let name = entry?.file_name().to_string_lossy().into_owned();
            files += self.delete_tree(&format!("{}/{name}", rel.trim_end_matches('/')), description)?;
        }
        let on_disk = relative_to(&self.mods, &path).unwrap_or_else(|| rel.to_owned());
        let id = self.write(&Kind::FolderRemoved, &on_disk, description, None)?;
        if let Err(e) = fs::remove_dir(&path) {
            let _ = self.drop_entry(id);
            return Err(e).with_context(|| format!("removing {}", path.display()));
        }
        Ok(files)
    }

    /// All entries, newest first. One that cannot be read is listed as [`Kind::Damaged`]; a journal
    /// folder that cannot be listed is an error, as its changes are only out of sight, not gone.
    pub fn entries(&self) -> Result<Vec<Entry>> {
        let context = || format!("reading {}", self.dir.display());
        let rd = match fs::read_dir(&self.dir) {
            Ok(rd) => rd,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e).with_context(context),
        };
        let mut out = Vec::new();
        for f in rd {
            let f = f.with_context(context)?;
            let name = f.file_name().to_string_lossy().into_owned();
            let Some(id) = name.strip_suffix(".txt").and_then(|n| n.parse::<u64>().ok()) else { continue };
            // Only the name entries are written under: `7.txt` must not stand in for `000007.txt`.
            if name != format!("{id:06}.txt") {
                continue;
            }
            let read = fs::read_to_string(f.path());
            let parsed = match &read {
                Ok(text) => parse_entry(id, text).map_err(|reason| (reason, false)),
                // Undone or discarded since the folder was listed.
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => Err((e.to_string(), e.kind() == io::ErrorKind::PermissionDenied)),
            };
            let entry = parsed.unwrap_or_else(|(reason, locked)| damaged_entry(id, &f.path(), reason, locked));
            out.push(self.without_backup(entry));
        }
        out.sort_by_key(|e| std::cmp::Reverse(e.id));
        Ok(out)
    }

    /// The folder a change's path is relative to: the game folder if `in_game`, else the mods folder.
    fn root(&self, in_game: bool) -> PathBuf {
        if in_game { self.game_dir() } else { self.mods.clone() }
    }

    fn undo(&self, entry: &Entry) -> Result<()> {
        if let Some(why) = entry.refusal() {
            bail!(why);
        }
        let bin = self.dir.join(format!("{:06}.bin", entry.id));
        match entry.kind {
            Kind::Created => self.undo_created(entry)?,
            Kind::Edited { old_len, new_len, in_game } => self.undo_edit(entry, &bin, (old_len, new_len), in_game)?,
            Kind::FileWritten { in_game, existed } => self.undo_file_write(entry, &bin, in_game, existed)?,
            Kind::FolderCreated { in_game, levels } => self.undo_folder_created(entry, in_game, levels)?,
            Kind::FolderRemoved => {
                let path = self.mods.join(&entry.archive);
                fs::create_dir_all(&path).with_context(|| format!("creating {}", path.display()))?;
            }
            Kind::Moved { ref from, from_in_game, in_game } => {
                move_file((&self.root(in_game), &entry.archive), (&self.root(from_in_game), from))
                    .with_context(|| format!("cannot undo \"{}\"", entry.description))?
            }
            Kind::Damaged { .. } => unreachable!("refused above"),
        }
        self.drop_entry(entry.id)
    }

    /// Deletes the file the change created in the mods folder.
    fn undo_created(&self, entry: &Entry) -> Result<()> {
        let path = vfs::find_case_insensitive(&self.mods, &entry.archive)
            .with_context(|| format!("{} no longer exists in the mods folder", entry.archive))?;
        fs::remove_file(&path).with_context(|| format!("removing {}", path.display()))?;
        Ok(())
    }

    /// Removes the folders the change created, the innermost first, up to one that holds something by now.
    fn undo_folder_created(&self, entry: &Entry, in_game: bool, levels: u64) -> Result<()> {
        let root = self.root(in_game);
        let mut path = vfs::find_case_insensitive(&root, &entry.archive);
        for _ in 0..levels {
            let Some(dir) = path.filter(|p| p.is_dir() && *p != root) else { break };
            match fs::remove_dir(&dir) {
                Ok(()) => path = dir.parent().map(Path::to_path_buf),
                Err(e) if e.kind() == io::ErrorKind::DirectoryNotEmpty => break,
                Err(e) => return Err(e).with_context(|| format!("removing {}", dir.display())),
            }
        }
        Ok(())
    }

    /// Puts the bytes an archive edit overwrote (kept in `bin`) back.
    fn undo_edit(&self, entry: &Entry, bin: &Path, (old_len, new_len): (u64, u64), in_game: bool) -> Result<()> {
        let root = self.root(in_game);
        let path = vfs::find_case_insensitive(&root, &entry.archive)
            .with_context(|| format!("{} no longer exists", entry.archive))?;
        let region = fs::read(bin).with_context(|| format!("reading {}", bin.display()))?;
        let backup = Backup { old_len, new_len, region };
        if let Err(e) = backup.restore(&path) {
            bail!("cannot undo \"{}\": {e}", entry.description);
        }
        Ok(())
    }

    /// Restores a loose file's previous content (kept in `bin`), or deletes it if it did not exist.
    fn undo_file_write(&self, entry: &Entry, bin: &Path, in_game: bool, existed: bool) -> Result<()> {
        let root = self.root(in_game);
        let path = vfs::find_case_insensitive(&root, &entry.archive).unwrap_or_else(|| root.join(&entry.archive));
        restore_file(&path, bin, existed)
    }

    /// Undoes the newest change, or the newest step (all its changes). Returns
    /// the newest change undone.
    pub fn undo_last(&self) -> Result<Option<Entry>> {
        let entries = self.entries()?;
        let Some(newest) = entries.first().cloned() else { return Ok(None) };
        let same_step = |e: &&Entry| e.step && e.group == newest.group;
        let count = if newest.step { entries.iter().take_while(same_step).count() } else { 1 };
        for e in &entries[..count] {
            self.undo(e)?;
        }
        Ok(Some(newest))
    }

    /// Marks an entry as damaged whose backup file is gone: undo has nothing to put back. It keeps its
    /// file name and group, so the history still says what stays changed.
    fn without_backup(&self, mut entry: Entry) -> Entry {
        let needs = matches!(entry.kind, Kind::Edited { .. } | Kind::FileWritten { existed: true, .. });
        let bin = self.dir.join(format!("{:06}.bin", entry.id));
        // Only a file that is certainly not there: one that cannot be looked at may be fine.
        if needs && fs::metadata(&bin).is_err_and(|e| e.kind() == io::ErrorKind::NotFound) {
            let reason = format!("its backup {:06}.bin is missing, so {} stays as changed", entry.id, entry.archive);
            entry.description = format!("{} (cannot be undone: backup missing)", entry.description);
            entry.kind = Kind::Damaged { reason, locked: false };
        }
        entry
    }

    /// Removes the newest entry without undoing it, so that the changes before it can be undone
    /// again. Refused unless the entry is [`Entry::discardable`]: any other would leave a changed
    /// file with no record of it. Returns the entry removed.
    pub fn discard_newest(&self) -> Result<Option<Entry>> {
        let Some(newest) = self.entries()?.into_iter().next() else { return Ok(None) };
        if !newest.discardable() {
            match newest.refusal() {
                Some(why) => bail!(why),
                None => bail!("change {} (\"{}\") can be undone, so it is kept", newest.id, newest.description),
            }
        }
        self.drop_entry(newest.id)?;
        Ok(Some(newest))
    }

    /// Undoes all changes of a group (newest first). Refuses if a later change
    /// outside the group touched the same file, or may have.
    pub fn undo_group(&self, group: &str) -> Result<Vec<Entry>> {
        let entries = self.entries()?;
        let members: Vec<&Entry> = entries.iter().filter(|e| e.group.as_deref() == Some(group)).collect();
        if members.is_empty() {
            bail!("nothing recorded for \"{group}\"");
        }
        // A damaged entry names no file, so a newer one may have changed any of the group's.
        let oldest = members.iter().map(|m| m.id).min().unwrap_or(0);
        let damaged = |e: &&Entry| e.id > oldest && matches!(e.kind, Kind::Damaged { .. });
        // Checked before the first undo: a package must not stay half installed.
        if let Some(why) =
            entries.iter().find(damaged).into_iter().chain(members.iter().copied()).find_map(Entry::refusal)
        {
            bail!(why);
        }
        for m in &members {
            if let Some(later) =
                entries.iter().find(|e| e.id > m.id && e.group.as_deref() != Some(group) && e.overlaps(m))
            {
                bail!("\"{}\" changed {} later; undo that first", later.description, later.archive);
            }
        }
        let mut done = Vec::new();
        for m in members {
            self.undo(m)?;
            done.push(m.clone());
        }
        Ok(done)
    }

    /// Groups (packages) in the journal, newest first, with their entry counts.
    pub fn groups(&self) -> Result<Vec<(String, usize)>> {
        let mut out: Vec<(String, usize)> = Vec::new();
        for e in self.entries()? {
            if let Some(g) = e.group {
                match out.iter_mut().find(|(name, _)| *name == g) {
                    Some((_, n)) => *n += 1,
                    None => out.push((g, 1)),
                }
            }
        }
        Ok(out)
    }
}

/// The `key=value` lines of an entry's text file. Nothing undo relies on is guessed: a missing
/// `existed` would, for one, delete the file.
struct Fields<'a>(&'a str);

impl<'a> Fields<'a> {
    fn get(&self, key: &str) -> Option<&'a str> {
        self.0.lines().find_map(|l| l.strip_prefix(key).and_then(|v| v.strip_prefix('=')))
    }

    fn need(&self, key: &str) -> Result<&'a str, String> {
        self.get(key).filter(|v| !v.is_empty()).ok_or_else(|| format!("{key} is missing"))
    }

    fn number(&self, key: &str) -> Result<u64, String> {
        self.need(key)?.parse().map_err(|_| format!("{key} is not a number"))
    }

    fn flag(&self, key: &str) -> Result<bool, String> {
        match self.need(key)? {
            "true" => Ok(true),
            "false" => Ok(false),
            _ => Err(format!("{key} is neither true nor false")),
        }
    }

    /// `in_game` is only written when true for an edited archive.
    fn in_game(&self) -> Result<bool, String> {
        self.get("in_game").map_or(Ok(false), |_| self.flag("in_game"))
    }

    fn kind(&self) -> Result<Kind, String> {
        match self.need("kind")? {
            "created" => Ok(Kind::Created),
            "edited" => Ok(Kind::Edited {
                old_len: self.number("old_len")?,
                new_len: self.number("new_len")?,
                in_game: self.in_game()?,
            }),
            "folder" => Ok(Kind::FolderCreated { in_game: self.in_game()?, levels: self.number("levels")? }),
            "folder-removed" => Ok(Kind::FolderRemoved),
            "moved" => Ok(Kind::Moved {
                from: self.need("from")?.to_owned(),
                from_in_game: self.flag("from_in_game")?,
                in_game: self.flag("in_game")?,
            }),
            "file" => Ok(Kind::FileWritten { in_game: self.in_game()?, existed: self.flag("existed")? }),
            _ => Err("unknown kind of change".into()),
        }
    }
}

/// Reads the text file of entry `id`, or says what is wrong with it.
fn parse_entry(id: u64, text: &str) -> Result<Entry, String> {
    let fields = Fields(text);
    Ok(Entry {
        id,
        time: fields.get("time").and_then(|t| t.parse().ok()).unwrap_or(0),
        kind: fields.kind()?,
        archive: fields.need("archive")?.to_owned(),
        description: fields.get("description").unwrap_or_default().to_owned(),
        group: fields.get("group").filter(|g| !g.is_empty()).map(str::to_owned),
        step: fields.get("step") == Some("true"),
    })
}

/// The stand-in for an entry whose text file `path` cannot be read back.
fn damaged_entry(id: u64, path: &Path, reason: String, locked: bool) -> Entry {
    // The file's own time, so the history can still say how old it is.
    let modified = fs::metadata(path).and_then(|m| m.modified()).ok();
    let time = modified.and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    Entry {
        id,
        time,
        description: format!("Damaged entry {id:06} (cannot be undone): {reason}"),
        kind: Kind::Damaged { reason, locked },
        // Where the broken file is, for whoever wants to look.
        archive: format!("{OPENRAGE_FOLDER}/journal/{id:06}.txt"),
        group: None,
        step: false,
    }
}

/// Whether a part of `rel` is OpenRAGE's own folder, in any spelling a file system may take for it
/// (Windows ignores case and trailing dots and spaces, and knows the folder by a short name too).
pub(crate) fn is_bookkeeping(rel: &str) -> bool {
    rel.split(['/', '\\'])
        .map(|s| s.trim_end_matches(['.', ' ']))
        .any(|s| s.eq_ignore_ascii_case(OPENRAGE_FOLDER) || is_short_name(s))
}

/// Whether Windows may have given `name` to OpenRAGE's folder as its short (8.3) name: `OPENRA~1`, or
/// `OP`, four hexadecimal digits and `~1` once several names of the folder start alike.
fn is_short_name(name: &str) -> bool {
    let Some((stem, number)) = name.split_once('~') else { return false };
    let stem = stem.to_ascii_lowercase();
    let hashed = |s: &str| s.len() == 4 && s.bytes().all(|b| b.is_ascii_hexdigit());
    !number.is_empty()
        && number.bytes().all(|b| b.is_ascii_digit())
        && (stem.strip_prefix("openra").is_some_and(str::is_empty) || stem.strip_prefix("op").is_some_and(hashed))
}

pub(crate) fn refuse_bookkeeping(rel: &str) -> Result<()> {
    if is_bookkeeping(rel) {
        bail!("{rel}: the {OPENRAGE_FOLDER} folder belongs to OpenRAGE");
    }
    Ok(())
}

/// Writes a new file; fails with `AlreadyExists` instead of overwriting, and leaves no partial file.
fn create_file(path: &Path, data: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    let written = file.write_all(data);
    if written.is_err() {
        drop(file);
        let _ = fs::remove_file(path);
    }
    written
}

fn create_and_write(path: &Path, data: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    fs::write(path, data).with_context(|| format!("writing {}", path.display()))
}

/// `path` below `root`, with `/` between its parts.
fn relative_to(root: &Path, path: &Path) -> Option<String> {
    Some(path.strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/"))
}

/// Moves a file or folder, given as folder and path in it, to a place where nothing is yet.
fn move_file((from_root, from): (&Path, &str), (to_root, to): (&Path, &str)) -> Result<()> {
    let source = vfs::find_case_insensitive(from_root, from).with_context(|| format!("{from} no longer exists"))?;
    let there = vfs::find_case_insensitive(to_root, to);
    if there.is_some_and(|p| p != source) {
        bail!("{to} is there already");
    }
    // The folders on the way as they are spelled on disk, the name as asked for.
    let (dir, name) = to.trim_matches('/').rsplit_once('/').unwrap_or(("", to));
    let dir = vfs::find_case_insensitive(to_root, dir).unwrap_or_else(|| to_root.join(dir));
    fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    fs::rename(&source, dir.join(name)).with_context(|| format!("moving {} to {}", source.display(), dir.display()))
}

/// What an entry keeps for undo.
enum Kept<'a> {
    Bytes(&'a [u8]),
    /// This file as it is now. It must be replaced afterwards, never written into: it may be the same file.
    File(&'a Path),
}

/// Gives the file `from` the second name `to`, or copies it where the file system has no such links.
/// Fails with `AlreadyExists` instead of overwriting.
fn link_or_copy(from: &Path, to: &Path) -> io::Result<()> {
    match fs::hard_link(from, to) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => {}
        done => return done,
    }
    let mut out = OpenOptions::new().write(true).create_new(true).open(to)?;
    let copied = fs::File::open(from).and_then(|mut f| io::copy(&mut f, &mut out)).and_then(|_| out.sync_all());
    if copied.is_err() {
        drop(out);
        let _ = fs::remove_file(to);
    }
    copied
}

/// Files from this size on are not read into memory to put them back.
const LARGE: u64 = 64 << 20;

/// Puts the large file `bin` in the place of `path` without reading it; whether that worked. `bin` stays, so
/// that an undo cut short can be done again.
fn relink(path: &Path, bin: &Path) -> bool {
    // Through a link the file behind it is written, as for small files.
    if fs::symlink_metadata(path).is_ok_and(|m| m.is_symlink()) {
        return false;
    }
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".openrage-undo");
    let beside = path.with_file_name(name);
    let _ = fs::remove_file(&beside);
    let done = fs::hard_link(bin, &beside).and_then(|()| fs::rename(&beside, path)).is_ok();
    // Also left when both were the same file already: renaming does nothing then.
    let _ = fs::remove_file(&beside);
    done
}

/// Writes the content kept in `bin` to `path` if the file `existed`, else deletes `path`.
fn restore_file(path: &Path, bin: &Path, existed: bool) -> Result<()> {
    if existed {
        // The folder may have gone with the file.
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        if fs::metadata(bin)?.len() >= LARGE && relink(path, bin) {
            return Ok(());
        }
        fs::write(path, fs::read(bin)?).with_context(|| format!("restoring {}", path.display()))?;
    } else if path.exists() {
        fs::remove_file(path).with_context(|| format!("removing {}", path.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
