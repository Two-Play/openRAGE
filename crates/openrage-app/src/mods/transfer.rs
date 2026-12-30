//! Copying and moving files and folders inside a game, from one game to another and from outside, as the file
//! list's Copy, Cut and Paste do.
//!
//! A paste is one step of the journal: one undo takes all of it back, and one that fails half way is taken
//! back at once. Files are carried in the form Extract saves them. Nested archives are carried as files.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use rage_core::game::Game;
use rage_crypto::GtaVKeys;
use rage_rpf::vfs;

use crate::batch::{Source, game_of};
use crate::install::{self, Dest, LooseRoot, Op, apply_on, is_archive_name, mods_dir_or_create, same_game, split};
use crate::journal::Journal;

mod accepts;
mod pieces;

use pieces::{Content, Pieces, split_name};

/// How much a paste into an archive may hold: it is put together in memory.
const MEMORY_LIMIT: u64 = 1 << 30;

/// What was copied or cut.
#[derive(Clone)]
pub enum Clip {
    /// Files and folders of a game, by their virtual paths.
    Game { source: Source, vpaths: Vec<String> },
    /// Files and folders from outside.
    Files(Vec<PathBuf>),
}

/// Where a paste goes.
#[derive(Clone)]
pub struct Place {
    pub game_dir: PathBuf,
    pub keys: Option<Arc<GtaVKeys>>,
    /// The folder: a virtual path into an archive, or a path in the game or overlay folder.
    pub dir: String,
    pub into: PasteInto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteInto {
    /// A folder inside an archive, the archive changed at `Dest`.
    Archive(Dest),
    /// A folder on disk.
    Folder(LooseRoot),
}

/// What a paste did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pasted {
    pub files: usize,
    /// Empty folders left out, as the archive cannot hold any.
    pub left_out: usize,
    /// The archive was copied into the overlay folder first.
    pub copied_archive: bool,
}

/// The copied items with everything below them, looked up but not read.
pub struct Contents {
    items: Vec<Item>,
    pieces: Pieces,
}

/// One item as it was picked.
struct Item {
    name: String,
    /// Its virtual path; `None` for a file from outside.
    vpath: Option<String>,
    pieces: Pieces,
}

impl Contents {
    /// How many files there are.
    pub fn files(&self) -> usize {
        self.pieces.files().count()
    }

    /// The size of all files.
    pub fn bytes(&self) -> u64 {
        self.pieces.files().map(|(p, _)| p.size).sum()
    }

    /// The names of the items themselves.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.items.iter().map(|i| i.name.as_str())
    }

    /// Writes the files into the folder `out` as Extract saves them, and gives the items' paths there.
    pub fn write_to(&self, out: &Path) -> Result<Vec<PathBuf>> {
        let target = |rel: &str| vfs::safe_relative_path(rel).map(|p| out.join(p)).with_context(|| rel.to_owned());
        for folder in self.pieces.empty_folders() {
            std::fs::create_dir_all(target(&folder.rel)?)?;
        }
        for (piece, content) in self.pieces.files() {
            let path = target(&piece.rel)?;
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(&path, content.read()?).with_context(|| format!("writing {}", path.display()))?;
        }
        self.names().map(target).collect()
    }
}

/// Looks up what is in `clip`. Fails if an item is not there any more.
pub fn contents(clip: &Clip) -> Result<Contents> {
    let mut items = Vec::new();
    match clip {
        Clip::Game { source, vpaths } => {
            for job in crate::batch::plan(vpaths) {
                let pieces = pieces::of_game(source, &job.vpath)?
                    .with_context(|| format!("{} is not there any more", job.vpath))?;
                items.push(Item { name: job.name, vpath: Some(job.vpath), pieces });
            }
        }
        Clip::Files(paths) => {
            for path in paths {
                let name = path.file_name().context("not a file or folder")?.to_string_lossy().into_owned();
                let pieces = pieces::of_disk(path);
                if pieces.0.is_empty() {
                    bail!("{} is not there any more", path.display());
                }
                items.push(Item { name, vpath: None, pieces });
            }
        }
    }
    let mut all = Pieces::default();
    for item in &items {
        if let Some(twice) = item.pieces.0.keys().find(|k| all.0.contains_key(*k)) {
            bail!("two of the copied items are called {}; paste them one after the other", split_name(twice).1);
        }
        all.0.extend(item.pieces.0.clone());
    }
    Ok(Contents { items, pieces: all })
}

/// What a paste meets at its place.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Clashes {
    /// Files that would be replaced, below the place's folder.
    pub files: Vec<String>,
    /// Why the paste cannot be done: a file has the name of a folder, or the other way round.
    pub refused: Option<String>,
}

/// Looks up which of the copied files the place has already.
pub fn clashes(contents: &Contents, place: &Place) -> Result<Clashes> {
    let mut there = Pieces::default();
    for name in contents.names() {
        there.0.extend(existing(place, name)?.unwrap_or_default().0);
    }
    let (new_folders, old_folders) = (contents.pieces.folders(), there.folders());
    let mut out = Clashes::default();
    for (key, piece) in &contents.pieces.0 {
        let old_is_file = there.0.get(key).is_some_and(|p| p.content.is_some());
        if piece.content.is_some() && old_folders.contains(key) {
            out.refused = Some(format!("{} is a folder there", piece.rel));
        } else if piece.content.is_some() && old_is_file {
            out.files.push(piece.rel.clone());
        }
    }
    if let Some(file) = there.files().find(|(p, _)| new_folders.contains(&p.rel.to_ascii_lowercase())) {
        out.refused = Some(format!("{} is a file there", file.0.rel));
    }
    Ok(out)
}

/// What the place has under `name`.
fn existing(place: &Place, name: &str) -> Result<Option<Pieces>> {
    match place.into {
        PasteInto::Archive(dest) => {
            let source =
                Source { game_dir: place.game_dir.clone(), keys: place.keys.clone(), overlay: dest == Dest::Overlay };
            pieces::of_game(&source, &join(&place.dir, name))
        }
        PasteInto::Folder(root) => {
            let path = vfs::find_case_insensitive(&root_dir(&place.game_dir, root), &join(&place.dir, name));
            Ok(path.map(|p| pieces::of_disk(&p)))
        }
    }
}

fn join(dir: &str, name: &str) -> String {
    let dir = dir.trim_matches('/');
    if dir.is_empty() { name.to_owned() } else { format!("{dir}/{name}") }
}

fn root_dir(game_dir: &Path, root: LooseRoot) -> PathBuf {
    match root {
        LooseRoot::Game => game_dir.to_owned(),
        LooseRoot::Overlay => install::mods_dir_path(game_dir),
    }
}

/// Where an item on disk is: in the game folder itself (or in the overlay folder), and its path there.
type OnDisk = (bool, String);

/// The item of a game on disk; `None` for one inside an archive.
fn on_disk(source: &Source, vpath: &str) -> Result<Option<OnDisk>> {
    // An archive of the game itself is on disk, too.
    if split(&source.game_dir, vpath).is_some_and(|t| !t.inner.is_empty()) {
        return Ok(None);
    }
    let mods = install::mods_dir_path(&source.game_dir);
    let game_file = vfs::find_case_insensitive(&source.game_dir, vpath);
    if let Some(rel) = game_file.as_ref().and_then(|p| p.strip_prefix(&mods).ok()) {
        return Ok(Some((false, slashes(rel))));
    }
    let shown = source.overlay && !rage_mods::overlay::is_rdr2(&source.game_dir);
    let in_mods = vfs::find_case_insensitive(&mods, vpath).filter(|_| shown);
    match (in_mods, game_file) {
        (Some(m), Some(g)) if m.is_dir() && g.is_dir() => {
            bail!("{vpath} is in the game folder and in the overlay folder; move what is in it instead")
        }
        (Some(m), _) => Ok(Some((false, slashes(m.strip_prefix(&mods)?)))),
        (None, Some(g)) => Ok(Some((true, slashes(g.strip_prefix(&source.game_dir)?)))),
        (None, None) => bail!("{vpath} is not there any more"),
    }
}

fn slashes(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Whether both are the same path, or `path` is below `dir`.
fn is_at_or_below(path: &str, dir: &str) -> bool {
    let (path, dir) = (path.trim_matches('/').to_ascii_lowercase(), dir.trim_matches('/').to_ascii_lowercase());
    path.strip_prefix(&dir).is_some_and(|rest| rest.is_empty() || dir.is_empty() || rest.starts_with('/'))
}

/// Why the copied items cannot be put into the folder `place` (with `cut`: moved there), if they cannot.
pub fn refusal(clip: &Clip, contents: &Contents, place: &Place, cut: bool) -> Option<String> {
    let paste = Paste { clip, place, contents, description: "", game: game_of(&place.game_dir) };
    paste.check_places(cut).err().map(|e| format!("{e:#}"))
}

/// Puts the copied items into the folder `place`; with `cut`, they are taken away where they were. Files that
/// are there already are replaced only with `replace`.
pub fn paste(clip: &Clip, place: &Place, cut: bool, replace: bool, description: &str) -> Result<Pasted> {
    let contents = contents(clip)?;
    let paste = Paste { clip, place, contents: &contents, description, game: game_of(&place.game_dir) };
    paste.check_places(cut)?;
    let clashes = clashes(&contents, place)?;
    if let Some(reason) = clashes.refused {
        bail!(reason);
    }
    if let Some(first) = clashes.files.first().filter(|_| !replace) {
        bail!("{first} is there already");
    }
    let mods = mods_dir_or_create(&place.game_dir)?;
    let step = Journal::new(&mods).step_name(description);
    let journal = Journal::new(&mods).one_step(&step);
    let result = match place.into {
        PasteInto::Archive(dest) => paste.put_in_archive(dest, cut, &journal),
        PasteInto::Folder(root) => paste.put_in_folder(root, cut, clashes.files.is_empty(), &journal),
    };
    result.map_err(|e| take_back(&journal, &step, e))
}

/// Undoes what a failed paste has done so far.
fn take_back(journal: &Journal, step: &str, error: anyhow::Error) -> anyhow::Error {
    let begun = journal.entries().is_ok_and(|e| e.first().is_some_and(|e| e.group.as_deref() == Some(step)));
    if !begun {
        return error;
    }
    match journal.undo_last() {
        Ok(_) => error,
        Err(e) => error.context(format!("part of the change could not be taken back ({e:#}); use Undo")),
    }
}

struct Paste<'a> {
    clip: &'a Clip,
    place: &'a Place,
    contents: &'a Contents,
    description: &'a str,
    game: Game,
}

impl Paste<'_> {
    /// Refuses to paste an item into itself or over itself, and to move what cannot be taken away.
    fn check_places(&self, cut: bool) -> Result<()> {
        let Clip::Game { source, .. } = self.clip else {
            return if cut { Err(anyhow::anyhow!("files from outside are only copied")) } else { Ok(()) };
        };
        let own_game = same_game(&source.game_dir, &self.place.game_dir);
        if cut && !own_game {
            bail!("files are moved only inside one game: copy them instead");
        }
        for item in self.contents.items.iter().filter(|_| own_game) {
            let vpath = item.vpath.as_deref().unwrap_or_default();
            if cut {
                self.check_removable(source, vpath, &item.pieces)?;
            }
            self.check_item(source, vpath, &item.name)?;
        }
        Ok(())
    }

    fn check_item(&self, source: &Source, vpath: &str, name: &str) -> Result<()> {
        let (from, to) = match self.place.into {
            PasteInto::Archive(_) => {
                let plain = |path: &str| {
                    split(&source.game_dir, path).map_or_else(|| path.to_owned(), |t| join(&t.archive, &t.inner))
                };
                (plain(vpath), plain(&self.place.dir))
            }
            PasteInto::Folder(root) => {
                let inside = split(&source.game_dir, vpath).is_some_and(|t| !t.inner.is_empty());
                let path = (!inside).then(|| physical(source, vpath)).flatten();
                let Some(path) = path else { return Ok(()) };
                let dir = root_dir(&self.place.game_dir, root).join(self.place.dir.trim_matches('/'));
                (slashes(&path), slashes(&dir))
            }
        };
        if is_at_or_below(&to, &from) {
            bail!("{name} cannot be put into itself");
        }
        if from.trim_matches('/').eq_ignore_ascii_case(join(&to, name).trim_matches('/')) {
            bail!("{name} is in this folder already");
        }
        Ok(())
    }

    /// The overlay folders of RDR2 and GTA VI only add files: the game's own cannot be taken away.
    fn check_removable(&self, source: &Source, vpath: &str, pieces: &Pieces) -> Result<()> {
        let archive = split(&source.game_dir, vpath).filter(|t| !t.inner.is_empty());
        let Some(archive) = archive else {
            let (in_game, rel) = on_disk(source, vpath)?.with_context(|| format!("{vpath} not found"))?;
            if in_game && is_archive_name(&rel) {
                bail!("{rel} is one of the game's archives, which stay where they are: copy it instead");
            }
            if in_game && !matches!(self.place.into, PasteInto::Folder(_)) {
                bail!("{rel} is one of the game's own files, which are not deleted: copy it instead");
            }
            return Ok(());
        };
        let nested = split_name(&archive.inner).0.split('/').any(is_archive_name);
        let loose_only = match self.game {
            Game::Gta6 => true,
            Game::Rdr2 => !nested && self.dest_of(&archive.archive) == Dest::Overlay,
            _ => false,
        };
        if loose_only && has_original(source, vpath, pieces) {
            bail!("{vpath}: the game's own files cannot be taken out of its archives: copy them instead");
        }
        Ok(())
    }

    /// Where a change of the archive the items come from is written: with the rest if they go into the same one.
    fn dest_of(&self, archive: &str) -> Dest {
        let target = split(&self.place.game_dir, &self.place.dir);
        match self.place.into {
            PasteInto::Archive(dest) if target.is_some_and(|t| t.archive.eq_ignore_ascii_case(archive)) => dest,
            _ => Dest::chosen(&self.place.game_dir),
        }
    }

    /// The content of a file, if the game takes it.
    fn read(&self, rel: &str, content: &Content) -> Result<Vec<u8>> {
        let data = content.read().with_context(|| format!("{rel} cannot be read"))?;
        match accepts::refusal(self.game, split_name(rel).1, &data) {
            Some(reason) => bail!(reason),
            None => Ok(data),
        }
    }

    fn put_in_archive(&self, dest: Dest, cut: bool, journal: &Journal) -> Result<Pasted> {
        let dir = self.place.dir.trim_matches('/');
        let (mut ops, left_out) = self.set_ops(dir, dest)?;
        if left_out > 0 && (cut || ops.is_empty()) {
            bail!("this archive cannot hold empty folders (its folders are only parts of the files' names)");
        }
        let files = self.contents.files();
        let mut done = Pasted { files, left_out, copied_archive: false };
        let mut loose = Vec::new();
        for item in self.contents.items.iter().filter(|_| cut) {
            let vpath = item.vpath.clone().unwrap_or_default();
            match self.disk_item(&vpath)? {
                Some((_, rel)) => loose.push(rel),
                None => ops.push((vpath, Op::Remove)),
            }
        }
        done.copied_archive = self.apply(ops, dest, journal)?;
        for rel in loose {
            journal.delete_tree(&rel, self.description)?;
        }
        Ok(done)
    }

    /// The changes that put the items into the archive folder `dir`, and how many empty folders it cannot hold.
    fn set_ops(&self, dir: &str, dest: Dest) -> Result<(Vec<(String, Op)>, usize)> {
        if self.contents.bytes() > MEMORY_LIMIT {
            bail!("more than {} GB cannot be put into an archive at once", MEMORY_LIMIT >> 30);
        }
        let mut ops = Vec::new();
        for (piece, content) in self.contents.pieces.files() {
            let vpath = join(dir, &piece.rel);
            if self.game == Game::Rdr2 && content.is_unnamed() {
                bail!(
                    "{}: the name of this file is not known, so it can only be copied into a folder on disk",
                    piece.rel
                );
            }
            ops.push(self.set_op(vpath, &piece.rel, content)?);
        }
        let holds_folders = match self.game {
            Game::Gta6 => false,
            // A folder of lml/replace; the archives themselves have none.
            Game::Rdr2 => {
                let nested = split(&self.place.game_dir, dir).is_some_and(|t| t.inner.split('/').any(is_archive_name));
                dest == Dest::Overlay && !nested
            }
            _ => true,
        };
        let mut left_out = 0;
        for folder in self.contents.pieces.empty_folders() {
            if !holds_folders {
                left_out += 1;
            } else if existing(self.place, &folder.rel)?.is_none() {
                ops.push((join(dir, &folder.rel), Op::CreateDir));
            }
        }
        Ok((ops, left_out))
    }

    /// Refuses an archive with files of the other edition of GTA V, which carries them past [`Self::read`].
    fn check_archive(&self, rel: &str, content: &Content) -> Result<()> {
        let from = match self.clip {
            Clip::Game { source, .. } => Some(game_of(&source.game_dir)),
            Clip::Files(_) => None,
        };
        // What comes from yet another game is refused by its own first bytes.
        let checked = matches!(self.game, Game::Gta5(_)) && matches!(from, None | Some(Game::Gta5(_)));
        if !checked || from == Some(self.game) {
            return Ok(());
        }
        let Some(archive) = content.gta5_archive(self.place.keys.clone()) else { return Ok(()) };
        let refused = archive.and_then(|a| accepts::archive_refusal(self.game, &a, from.is_some()));
        match refused {
            Ok(Some(reason)) => bail!("{rel}: {reason}"),
            Err(e) if from.is_some() => Err(e).with_context(|| format!("{rel} cannot be checked")),
            // A file from outside may be damaged or no archive at all: it is copied as it is.
            _ => Ok(()),
        }
    }

    fn set_op(&self, vpath: String, rel: &str, content: &Content) -> Result<(String, Op)> {
        self.check_archive(rel, content)?;
        if let (Game::Gta5(_), Some(stored)) = (self.game, content.stored_script())
            && let Clip::Game { source, .. } = self.clip
        {
            if game_of(&source.game_dir) != self.game {
                bail!("{rel}: scripts of one edition of GTA V do not run in the other");
            }
            return Ok((vpath, Op::SetRaw(stored?)));
        }
        if let (Clip::Files(_), Content::Disk(path)) = (self.clip, content) {
            // Like an import: exported XML, OBJ and pictures become GTA VI's own format. In the other games the
            // file keeps its name, so an export (`a.gfx` as `a.swf`) is a file of its own beside the original.
            let keys = self.place.keys.clone();
            let (vpath, data) = crate::reimport::read_file(&self.place.game_dir, keys, &vpath, path)?;
            return match accepts::refusal(self.game, split_name(rel).1, &data) {
                Some(reason) => bail!(reason),
                None => Ok((vpath, Op::Set(data))),
            };
        }
        Ok((vpath, Op::Set(self.read(rel, content)?)))
    }

    /// Where an item of the open game is on disk; `None` if it is in an archive.
    fn disk_item(&self, vpath: &str) -> Result<Option<OnDisk>> {
        match self.clip {
            Clip::Game { source, .. } => on_disk(source, vpath),
            Clip::Files(_) => Ok(None),
        }
    }

    /// Applies changes archive by archive, in the order the archives come up; whether one was copied first.
    fn apply(&self, ops: Vec<(String, Op)>, dest: Dest, journal: &Journal) -> Result<bool> {
        let mut grouped: Vec<(String, Vec<(String, Op)>)> = Vec::new();
        for (vpath, op) in ops {
            let t = split(&self.place.game_dir, &vpath).with_context(|| format!("{vpath} is not in an archive"))?;
            match grouped.iter_mut().find(|(a, _)| a.eq_ignore_ascii_case(&t.archive)) {
                Some((_, list)) => list.push((t.inner, op)),
                None => grouped.push((t.archive, vec![(t.inner, op)])),
            }
        }
        let mut copied = false;
        for (n, (archive, ops)) in grouped.into_iter().enumerate() {
            let dest = if n == 0 { dest } else { self.dest_of(&archive) };
            let keys = self.place.keys.clone();
            let applied = apply_on(&self.place.game_dir, keys, &archive, &ops, self.description, journal, dest)?;
            copied |= applied.created;
        }
        Ok(copied)
    }

    fn put_in_folder(&self, root: LooseRoot, cut: bool, free: bool, journal: &Journal) -> Result<Pasted> {
        let done = Pasted { files: self.contents.files(), ..Default::default() };
        let in_game = root == LooseRoot::Game;
        if self.game == Game::Gta6 && in_game {
            bail!("GTA VI: the game folder is never changed; copy the files into the mods folder");
        }
        for (piece, _) in self.contents.pieces.files() {
            install::check_target(&self.place.game_dir, root, &join(&self.place.dir, &piece.rel))?;
        }
        let mut from_archives = Vec::new();
        for item in &self.contents.items {
            let vpath = item.vpath.clone().unwrap_or_default();
            let source = if cut { self.disk_item(&vpath)? } else { None };
            match source {
                // Nothing is in the way: the item itself is moved.
                Some((from_game, rel)) if free && existing(self.place, &item.name)?.is_none() => {
                    let to = join(&self.place.dir, &item.name);
                    journal.move_path((from_game, &rel), (in_game, &to), self.description)?;
                }
                Some((true, rel)) => {
                    bail!("{rel} is one of the game's own files and would replace another one: copy it instead")
                }
                source => {
                    self.write_files(&item.pieces, in_game, journal)?;
                    match source {
                        Some((_, rel)) => _ = journal.delete_tree(&rel, self.description)?,
                        None if cut => from_archives.push((vpath, Op::Remove)),
                        None => {}
                    }
                }
            }
        }
        if !from_archives.is_empty() {
            self.apply(from_archives, Dest::chosen(&self.place.game_dir), journal)?;
        }
        Ok(done)
    }

    /// Writes an item into the place's folder on disk.
    fn write_files(&self, pieces: &Pieces, in_game: bool, journal: &Journal) -> Result<()> {
        for folder in pieces.empty_folders() {
            if existing(self.place, &folder.rel)?.is_none() {
                journal.create_folder(in_game, &join(&self.place.dir, &folder.rel), self.description)?;
            }
        }
        for (piece, content) in pieces.files() {
            let rel = join(&self.place.dir, &piece.rel);
            // A folder of GTA VI's mods folder may stand for an archive, whose files are checked.
            if self.game == Game::Gta6 && split(&self.place.game_dir, &rel).is_some_and(|t| !t.inner.is_empty()) {
                let op = self.set_op(rel, &piece.rel, content)?;
                self.apply(vec![op], Dest::Overlay, journal)?;
                continue;
            }
            self.check_archive(&piece.rel, content)?;
            match content {
                Content::Disk(path) => {
                    self.check_start(&piece.rel, path)?;
                    journal.copy_file(in_game, &rel, path, self.description)?;
                }
                _ => _ = journal.write_file(in_game, &rel, &self.read(&piece.rel, content)?, self.description)?,
            }
        }
        Ok(())
    }

    /// Like [`Self::read`] for a file on disk, which is not read whole: it may be a large archive.
    fn check_start(&self, rel: &str, path: &Path) -> Result<()> {
        use std::io::Read;
        let mut start = Vec::new();
        std::fs::File::open(path)
            .and_then(|f| f.take(16).read_to_end(&mut start))
            .with_context(|| format!("reading {}", path.display()))?;
        match accepts::refusal(self.game, split_name(rel).1, &start) {
            Some(reason) => bail!(reason),
            None => Ok(()),
        }
    }
}

/// The path on disk of an item of a game that is not in an archive.
fn physical(source: &Source, vpath: &str) -> Option<PathBuf> {
    let (in_game, rel) = on_disk(source, vpath).ok()??;
    let root = if in_game { source.game_dir.clone() } else { install::mods_dir_path(&source.game_dir) };
    Some(root.join(rel))
}

/// Whether the game's own archives have the item, or a file of it.
fn has_original(source: &Source, vpath: &str, pieces: &Pieces) -> bool {
    let of_game = Source { overlay: false, ..source.clone() };
    let own = pieces::of_game(&of_game, vpath).ok().flatten().unwrap_or_default();
    pieces.0.keys().any(|key| own.0.contains_key(key)) || own.files().next().is_some()
}

#[cfg(test)]
mod tests;
