//! Previewing and installing packages into the mods folder.
//!
//! The same walk over the package script runs in two modes: a dry run that
//! reads everything and reports what would happen (and what cannot work), and
//! the real installation. Archive changes are batched per top-level archive
//! and written with the in-place editor; text, XML and PSO edits read the
//! current file (including earlier changes of the same package). All journal entries
//! carry the package's group, so the package can be uninstalled as a whole.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use rage_crypto::GtaVKeys;
use rage_rpf::ArchiveWriter;
use rage_rpf::vfs::{self, Node};

use super::package::{Command, EPISODE_FOLDERS, Package, TextCmd, XmlCmd};
use super::{text, xml};
use crate::batch::{Game, game_of};
use crate::defragment;
use crate::install::{self, Op};
use crate::journal::{self, Entry, Journal};

/// One planned (or performed) change.
#[derive(Debug, Clone)]
pub struct Step {
    /// "Add", "Replace", "Delete", "Edit", "Create", "Defragment".
    pub action: &'static str,
    /// Virtual path as the game sees it.
    pub target: String,
    pub detail: String,
}

#[derive(Debug, Clone, Default)]
pub struct Report {
    pub steps: Vec<Step>,
    /// Things that will be skipped or might not do what the author intended.
    pub warnings: Vec<String>,
    /// Problems that prevent installation.
    pub blockers: Vec<String>,
}

/// The journal group used for a package; one of several contents has its own, to be undone by itself.
pub fn group_name(pkg: &Package) -> String {
    let name = format!("{} {}", pkg.metadata.name, pkg.metadata.version).trim().to_owned();
    match pkg.chosen() {
        Some(c) if pkg.contents.len() > 1 => format!("{name} ({})", c.label()),
        _ => name,
    }
}

fn norm(p: &str) -> String {
    p.replace('\\', "/").split('/').filter(|s| !s.is_empty() && *s != ".").collect::<Vec<_>>().join("/")
}

/// The game's mount point for DLC packs, as `dlclist.xml` names them.
const DLCPACKS_MOUNT: &str = "dlcpacks:";

/// A path of a top-level command as a path relative to the game folder:
/// `dlcpacks:/x/dlc.rpf` is `update/x64/dlcpacks/x/dlc.rpf`, and a leading
/// `mods/` (the overlay folder itself) is dropped, since every write already
/// goes there.
fn top_level_path(raw: &str, overlay: &str) -> String {
    let n = norm(raw);
    let n = match n.get(..DLCPACKS_MOUNT.len()) {
        Some(head) if head.eq_ignore_ascii_case(DLCPACKS_MOUNT) => {
            format!("update/x64/dlcpacks/{}", norm(&n[DLCPACKS_MOUNT.len()..]))
        }
        _ => n,
    };
    match n.split_once('/') {
        Some((first, rest)) if first.eq_ignore_ascii_case(overlay) => rest.to_owned(),
        _ => n,
    }
}

/// The name of an archive: `.rpf`, in GTA IV also `.img`.
fn is_archive_name(name: &str, gta4: bool) -> bool {
    let name = name.to_ascii_lowercase();
    name.ends_with(".rpf") || gta4 && name.ends_with(".img")
}

/// Whether a loose file belongs to the data the game itself loads (archives,
/// `update/`, `x64/`, `common/`; GTA IV: `common/`, `pc/` and the episodes):
/// those go to the overlay folder like every other change. Other new files
/// (`.asi`, `.dll`, script folders) are read by loaders from the game folder only.
fn is_game_data(rel: &str, gta4: bool) -> bool {
    let first = rel.split('/').next().unwrap_or_default();
    let is = |d: &&str| first.eq_ignore_ascii_case(d);
    let own = if gta4 {
        ["common", "pc"].iter().any(is) || EPISODE_FOLDERS.iter().any(is)
    } else {
        ["update", "x64", "common"].iter().any(is)
    };
    own || rel.split('/').any(|s| is_archive_name(s, gta4))
}

/// Whether a part of the path ends in a dot or space (`update.`, `dlc.rpf `): Windows drops
/// those, so the file would land somewhere other than the name says.
fn trailing_dot_or_space(path: &str) -> bool {
    norm(path).split('/').any(|s| s != ".." && (s.ends_with('.') || s.ends_with(' ')))
}

/// The path a command works on.
fn path_of(cmd: &Command) -> Option<&str> {
    match cmd {
        Command::Add { target, .. } | Command::Delete { target } => Some(target),
        Command::Archive { path, .. }
        | Command::Text { path, .. }
        | Command::Xml { path, .. }
        | Command::Pso { path, .. } => Some(path),
        Command::Defragment { .. } => None,
    }
}

/// The command with another path.
fn with_path(cmd: &Command, new: String) -> Command {
    let mut cmd = cmd.clone();
    match &mut cmd {
        Command::Add { target, .. } | Command::Delete { target } => *target = new,
        Command::Archive { path, .. }
        | Command::Text { path, .. }
        | Command::Xml { path, .. }
        | Command::Pso { path, .. } => *path = new,
        Command::Defragment { .. } => {}
    }
    cmd
}

/// The path of a command if it could reach outside the folder it is meant for
/// (`..`, a drive or an absolute path, control characters). Packages come from
/// the internet; a step like that is never what a mod needs.
fn escaping_path(cmd: &Command) -> Option<&str> {
    let raw = path_of(cmd)?;
    let n = norm(raw);
    (!n.is_empty() && vfs::safe_relative_path(&n).is_none()).then_some(raw)
}

fn join(a: &str, b: &str) -> String {
    match (a.is_empty(), b.is_empty()) {
        (true, _) => b.to_owned(),
        (_, true) => a.to_owned(),
        _ => format!("{a}/{b}"),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn xpath_literals() {
        assert_eq!(super::quoted("/A/Item[Name = 'adder']/B[@x=\"1\"]"), ["adder", "1"]);
        assert!(super::quoted("/A/B").is_empty());
        assert_eq!(super::changed_lines("a\n b\nc", "a\nb\nd\ne"), (2, 1));
    }
}

#[derive(Clone, Copy)]
enum Encoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    /// Not UTF-8, as in the older games: every byte is kept as the character of its number (Latin-1).
    Bytes,
}

fn decode(bytes: &[u8]) -> (String, Encoding) {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return (String::from_utf8_lossy(rest).into_owned(), Encoding::Utf8Bom);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = rest.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        return (String::from_utf16_lossy(&units), Encoding::Utf16Le);
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => (text.to_owned(), Encoding::Utf8),
        Err(_) => (bytes.iter().copied().map(char::from).collect(), Encoding::Bytes),
    }
}

/// The first character of `text` that a file in this encoding has no place for.
fn not_encodable(text: &str, enc: Encoding) -> Option<char> {
    text.chars().find(|c| matches!(enc, Encoding::Bytes) && u32::from(*c) > 0xFF)
}

fn encode(text: &str, enc: Encoding) -> Vec<u8> {
    match enc {
        Encoding::Utf8 => text.as_bytes().to_vec(),
        Encoding::Utf8Bom => [&[0xEF, 0xBB, 0xBF][..], text.as_bytes()].concat(),
        Encoding::Utf16Le => [0xFF, 0xFE].into_iter().chain(text.encode_utf16().flat_map(u16::to_le_bytes)).collect(),
        Encoding::Bytes => text.chars().map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?')).collect(),
    }
}

struct Scope {
    /// Top-level archive (relative path), or None for loose files.
    archive: Option<String>,
    /// Path of the current nested archive inside the top-level archive.
    prefix: String,
}

struct Run<'a> {
    game_dir: &'a Path,
    keys: Option<Arc<GtaVKeys>>,
    pkg: &'a Package,
    dry: bool,
    /// GTA IV, with other archives and folders than GTA V.
    gta4: bool,
    group: String,
    report: Report,
    /// Archive changes not yet written, per top-level archive (in order).
    pending: Vec<(String, Vec<(String, Op)>)>,
    /// Contents written by this package so far (None = deleted), by lowercase virtual path.
    staged: HashMap<String, Option<Vec<u8>>>,
    /// Archives created by this package (dry run), by lowercase virtual path.
    created: HashSet<String>,
    /// Archives to defragment at the end, as the package names them.
    defragment: Vec<String>,
}

impl Run<'_> {
    fn vpath(scope: &Scope, p: &str) -> String {
        match &scope.archive {
            Some(a) => join(&join(a, &scope.prefix), &norm(p)),
            None => norm(p),
        }
    }

    fn resolve(&self, vpath: &str) -> Option<Node> {
        rage_mods::resolve(self.game_dir, vpath, self.keys.clone()).ok().map(|(n, _)| n)
    }

    fn exists(&self, vpath: &str) -> bool {
        let key = vpath.to_ascii_lowercase();
        if let Some(s) = self.staged.get(&key) {
            return s.is_some();
        }
        self.created.contains(&key) || self.resolve(vpath).is_some()
    }

    fn read(&self, vpath: &str) -> Option<Vec<u8>> {
        if let Some(s) = self.staged.get(&vpath.to_ascii_lowercase()) {
            return s.clone();
        }
        match self.resolve(vpath)? {
            Node::ArchiveFile(rpf, id) => rpf.read(id).ok(),
            Node::Gta4File(archive, id) => archive.read(id).ok(),
            Node::PlainFile(p) => std::fs::read(p).ok(),
            _ => None,
        }
    }

    fn step(&mut self, action: &'static str, target: &str, detail: impl Into<String>) {
        self.report.steps.push(Step { action, target: target.to_owned(), detail: detail.into() });
    }

    fn queue(&mut self, archive: &str, inner: String, op: Op) {
        let vpath = join(archive, &inner).to_ascii_lowercase();
        match &op {
            Op::Set(data) => {
                self.staged.insert(vpath, Some(data.clone()));
            }
            Op::Remove => {
                self.staged.insert(vpath, None);
            }
            _ => {}
        }
        match self.pending.iter_mut().find(|(a, _)| a.eq_ignore_ascii_case(archive)) {
            Some((_, ops)) => ops.push((inner, op)),
            None => self.pending.push((archive.to_owned(), vec![(inner, op)])),
        }
    }

    /// Forgets what was done inside the archive `rel`, which is replaced or removed as a whole.
    fn forget_archive(&mut self, rel: &str) {
        let key = rel.to_ascii_lowercase();
        let inside = format!("{key}/");
        self.pending.retain(|(a, _)| !a.eq_ignore_ascii_case(rel));
        self.staged.retain(|k, _| !k.starts_with(&inside));
        self.created.remove(&key);
    }

    /// Refuses a path that the archives of GTA IV have no place for, so the preview says so.
    fn refuse_inner_path(&mut self, archive: &str, inner: &str) -> bool {
        let folders = self.gta4 && archive.to_ascii_lowercase().ends_with(".img") && inner.contains('/');
        if folders {
            self.report.blockers.push(format!("{archive}/{inner}: image archives have no folders"));
        }
        folders
    }

    fn flush(&mut self) -> Result<()> {
        for (archive, ops) in std::mem::take(&mut self.pending) {
            if self.dry || ops.is_empty() {
                continue;
            }
            let description = format!("{}: {} change(s) in {archive}", self.group, ops.len());
            install::apply_grouped(self.game_dir, self.keys.clone(), &archive, &ops, &description, Some(&self.group))?;
        }
        Ok(())
    }

    /// Refuses a loose file for RDR2, whose loader only replaces files inside the game's
    /// archives: a blocker, so the preview shows it and nothing is written.
    fn refuse_rdr2(&mut self, rel: &str) -> bool {
        let rdr2 = rage_mods::overlay::is_rdr2(self.game_dir);
        if rdr2 {
            self.report
                .blockers
                .push(format!("{rel}: for Red Dead Redemption 2 only files inside the game's archives can be changed"));
        }
        rdr2
    }

    /// Writes a loose file. The game's data (archives, `update/`, `x64/`, `common/`) goes
    /// into the mods folder (or, if the user chose to write into the game itself, the
    /// game folder). Other files (`.asi`, `.dll`, script folders) are read by loaders from
    /// the game folder only: they are written there, and one that is replaced is kept in
    /// the journal, so uninstalling puts it back.
    fn write_loose(&mut self, rel: &str, data: Vec<u8>, action: &'static str) -> Result<()> {
        if self.refuse_rdr2(rel) {
            return Ok(());
        }
        self.forget_archive(rel);
        let in_game = vfs::find_case_insensitive(self.game_dir, rel).is_some_and(|p| p.is_file());
        let plugin_file = !is_game_data(rel, self.gta4);
        let direct = install::write_target(self.game_dir) == install::WriteTarget::Game;
        let detail = match (plugin_file, in_game, direct) {
            (true, false, _) => "new file in the game folder".to_owned(),
            (true, true, _) => "in the game folder (uninstalling puts the original back)".to_owned(),
            (false, _, true) => "in the game folder (writing into the game is chosen)".to_owned(),
            (false, _, false) => format!("in the {} folder", self.overlay()),
        };
        self.step(action, rel, detail);
        self.staged.insert(rel.to_ascii_lowercase(), Some(data.clone()));
        if !self.dry {
            let description = format!("{}: wrote {rel}", self.group);
            if plugin_file {
                let mods = install::mods_dir_or_create(self.game_dir)?;
                Journal::new(&mods).grouped(Some(&self.group)).write_file(true, rel, &data, &description)?;
            } else {
                install::put_loose_grouped(self.game_dir, rel, &data, &description, Some(&self.group))?;
            }
        }
        Ok(())
    }

    /// The name of the folder changes are written to.
    fn overlay(&self) -> &'static str {
        rage_mods::overlay::folder_name(self.game_dir)
    }

    /// Whether `prefix` is an archive: in the game or mods folder, or made by this package.
    fn is_archive(&self, prefix: &str) -> bool {
        if !is_archive_name(prefix, self.gta4) {
            return false;
        }
        let key = prefix.to_ascii_lowercase();
        if let Some(s) = self.staged.get(&key) {
            return s.is_some();
        }
        let is_file = |root: &Path| vfs::find_case_insensitive(root, prefix).is_some_and(|p| p.is_file());
        self.created.contains(&key)
            || is_file(self.game_dir)
            || rage_mods::mods_dir(self.game_dir).is_some_and(|m| is_file(&m))
    }

    /// A top-level path that runs through an archive (`update/update.rpf/common/data/dlclist.xml`),
    /// split into the archive and the path inside it.
    fn through_archive(&self, rel: &str) -> Option<(String, String)> {
        let segs: Vec<&str> = rel.split('/').collect();
        (1..segs.len()).find_map(|n| {
            let prefix = segs[..n].join("/");
            self.is_archive(&prefix).then(|| (prefix, segs[n..].join("/")))
        })
    }

    fn write_edited(&mut self, scope: &Scope, path: &str, data: Vec<u8>) -> Result<()> {
        match &scope.archive {
            Some(a) => {
                let inner = join(&scope.prefix, &norm(path));
                if !self.refuse_inner_path(a, &inner) {
                    self.queue(a, inner, Op::Set(data));
                }
                Ok(())
            }
            None => self.write_loose(&norm(path), data, "Edit"),
        }
    }

    fn walk(&mut self, commands: &[Command], scope: &Scope) -> Result<()> {
        for original in commands {
            // A path of the game folder is made relative to it first (`dlcpacks:/`, `mods/`).
            let top = match (&scope.archive, path_of(original)) {
                (None, Some(p)) => {
                    with_path(original, top_level_path(p, rage_mods::overlay::folder_name(self.game_dir)))
                }
                _ => original.clone(),
            };
            if let Some(raw) = path_of(original).filter(|_| path_of(&top).is_some_and(trailing_dot_or_space)) {
                self.report.blockers.push(format!(
                    "\"{raw}\" has a name ending in a dot or space, which Windows drops; the package is not safe \
                     to install"
                ));
                continue;
            }
            if let Some(raw) = path_of(original).filter(|_| path_of(&top).is_some_and(journal::is_bookkeeping)) {
                self.report
                    .blockers
                    .push(format!("\"{raw}\" writes into OpenRAGE's own folder; the package is not safe to install"));
                continue;
            }
            if escaping_path(&top).is_some() {
                let raw = path_of(original).unwrap_or_default();
                self.report
                    .blockers
                    .push(format!("\"{raw}\" leaves the game folder; the package is not safe to install"));
                continue;
            }
            // A top-level path through an archive is a change inside that archive.
            let inside = match (&scope.archive, path_of(&top)) {
                (None, Some(rel)) => self.through_archive(rel),
                _ => None,
            };
            match inside {
                Some((archive, inner)) => {
                    let inner_scope = Scope { archive: Some(archive), prefix: String::new() };
                    self.command(&with_path(&top, inner), &inner_scope)?;
                }
                None => self.command(&top, scope)?,
            }
        }
        Ok(())
    }

    fn command(&mut self, cmd: &Command, scope: &Scope) -> Result<()> {
        match cmd {
            Command::Add { source, target } => self.add(scope, source, target),
            Command::Delete { target } => self.delete(scope, target),
            Command::Archive { path, create, kind, commands } => self.archive(scope, path, *create, kind, commands),
            Command::Text { path, create, commands } => self.edit_text(scope, path, *create, commands),
            Command::Xml { path, commands } => self.edit_xml(scope, path, commands),
            Command::Pso { path, commands } => self.edit_pso(scope, path, commands),
            Command::Defragment { archive } => {
                self.defragment.push(archive.clone());
                Ok(())
            }
        }
    }

    /// GTA IV loads its `update` folder only with FusionFix: the user should know before installing.
    fn note_update_folder(&mut self) {
        let overlay = install::write_target(self.game_dir) == install::WriteTarget::Overlay;
        let used = self.report.steps.iter().any(|s| is_game_data(&s.target, self.gta4));
        if let Some(note) = crate::gta4::update_folder_note(self.game_dir).filter(|_| overlay && used) {
            self.report.warnings.push(note.to_owned());
        }
    }

    /// Defragments the archives the package asked for, after its last change. That only saves disk space, so what
    /// cannot be done is a warning.
    fn defragment_all(&mut self) {
        for archive in std::mem::take(&mut self.defragment) {
            if let Err(e) = self.defragment_one(&archive) {
                self.report.warnings.push(format!("defragmentation of {archive} skipped ({e:#})"));
            }
        }
    }

    fn defragment_one(&mut self, archive: &str) -> Result<()> {
        if install::write_target(self.game_dir) == install::WriteTarget::Game {
            bail!("the game's own archives are changed in place and left as they are");
        }
        let rel = top_level_path(archive, rage_mods::overlay::folder_name(self.game_dir));
        // In a dry run, the copy this package's changes would make is not there yet.
        let changed = format!("{}/", rel.to_ascii_lowercase());
        let there = defragment::overlay_archive(self.game_dir, &rel).is_some()
            || self.created.contains(&rel.to_ascii_lowercase())
            || self.staged.keys().any(|k| k.starts_with(&changed));
        if !there {
            bail!("it is not in the mods folder");
        }
        if !self.dry {
            defragment::defragment(self.game_dir, self.keys.clone(), &rel, Some(&self.group))?;
        }
        self.step("Defragment", &rel, "");
        Ok(())
    }

    fn add(&mut self, scope: &Scope, source: &str, target: &str) -> Result<()> {
        let Some(data) = self.pkg.file(source).map(<[u8]>::to_vec) else {
            self.report.blockers.push(format!("the package lacks content file \"{source}\""));
            return Ok(());
        };
        let vpath = Self::vpath(scope, target);
        let action = if self.exists(&vpath) { "Replace" } else { "Add" };
        match &scope.archive {
            Some(a) => {
                let inner = join(&scope.prefix, &norm(target));
                if self.refuse_inner_path(a, &inner) {
                    return Ok(());
                }
                self.step(action, &vpath, format!("{} bytes", data.len()));
                self.queue(a, inner, Op::Set(data));
            }
            None => self.write_loose(&norm(target), data, action)?,
        }
        Ok(())
    }

    fn delete(&mut self, scope: &Scope, target: &str) -> Result<()> {
        let vpath = Self::vpath(scope, target);
        if !self.exists(&vpath) {
            self.report.warnings.push(format!("{vpath} does not exist; nothing to delete"));
            return Ok(());
        }
        match &scope.archive {
            Some(a) => {
                self.step("Delete", &vpath, "");
                self.queue(a, join(&scope.prefix, &norm(target)), Op::Remove);
                Ok(())
            }
            None => self.delete_loose(&norm(target)),
        }
    }

    fn delete_loose(&mut self, rel: &str) -> Result<()> {
        if self.refuse_rdr2(rel) {
            return Ok(());
        }
        let in_mods = rage_mods::mods_dir(self.game_dir)
            .and_then(|m| vfs::find_case_insensitive(&m, rel))
            .is_some_and(|p| p.is_file());
        // In a dry run, what this package put there before is not on disk.
        let key = rel.to_ascii_lowercase();
        let written = is_game_data(rel, self.gta4)
            && install::write_target(self.game_dir) == install::WriteTarget::Overlay
            && matches!(self.staged.get(&key), Some(Some(_)));
        if !in_mods && !written && !self.created.contains(&key) {
            self.report.warnings.push(format!("{rel}: game files are never deleted; skipped"));
            return Ok(());
        }
        self.step("Delete", rel, format!("from the {} folder", self.overlay()));
        self.forget_archive(rel);
        self.staged.insert(key, None);
        if !self.dry {
            let mods = install::mods_dir_or_create(self.game_dir)?;
            Journal::new(&mods)
                .grouped(Some(&self.group))
                .delete_file(rel, &format!("{}: deleted {rel}", self.group))?;
        }
        Ok(())
    }

    fn archive(&mut self, scope: &Scope, path: &str, create: bool, kind: &str, commands: &[Command]) -> Result<()> {
        let vpath = Self::vpath(scope, path);
        let exists = self.exists(&vpath);
        if self.refuse_kind(kind, &vpath, exists) {
            return Ok(());
        }
        if self.gta4 && scope.archive.is_some() {
            self.report.blockers.push(format!("{vpath}: GTA IV has no archives inside archives"));
            return Ok(());
        }
        if !exists && !create {
            self.report.blockers.push(format!("archive {vpath} does not exist"));
            return Ok(());
        }
        let inner_scope = match &scope.archive {
            None => self.enter_top_archive(path, exists)?,
            Some(a) => self.enter_nested_archive(scope, a, path, &vpath, exists)?,
        };
        self.walk(commands, &inner_scope)
    }

    /// Refuses an archive of a kind the game does not have. GTA IV's archives are told by the files themselves: the
    /// packages made for it say `RPF7` as well. There the kind only counts for an archive that is created.
    fn refuse_kind(&mut self, kind: &str, vpath: &str, exists: bool) -> bool {
        let (known, game) = if self.gta4 {
            let image = vpath.to_ascii_lowercase().ends_with(".img");
            // New sound packages (RPF3) are nothing the game would open, and OpenRAGE makes none.
            let new = is_archive_name(vpath, true) && (image || !kind.eq_ignore_ascii_case("RPF3"));
            (exists || new, "GTA IV")
        } else {
            (kind.eq_ignore_ascii_case("RPF7"), "GTA V")
        };
        if !known {
            self.report.blockers.push(format!("archive type {kind} is not supported for {game}"));
        }
        !known
    }

    /// The scope of a top-level archive, which is created in the mods folder if it is new.
    fn enter_top_archive(&mut self, path: &str, exists: bool) -> Result<Scope> {
        let rel = norm(path);
        if !exists && self.refuse_rdr2(&rel) {
            return Ok(Scope { archive: Some(rel), prefix: String::new() });
        }
        if !exists {
            self.step("Create", &rel, format!("new archive in the {} folder", self.overlay()));
            self.created.insert(rel.to_ascii_lowercase());
            if !self.dry {
                self.flush()?;
                install::create_archive(
                    self.game_dir,
                    &rel,
                    &format!("{}: created {rel}", self.group),
                    Some(&self.group),
                )?;
            }
        }
        Ok(Scope { archive: Some(rel), prefix: String::new() })
    }

    /// The scope of an archive inside the top-level archive `a`, which is queued if it is new.
    fn enter_nested_archive(&mut self, scope: &Scope, a: &str, path: &str, vpath: &str, exists: bool) -> Result<Scope> {
        let inner = join(&scope.prefix, &norm(path));
        if !exists {
            self.step("Create", vpath, "new nested archive");
            self.created.insert(vpath.to_ascii_lowercase());
            self.queue(a, inner.clone(), Op::Set(ArchiveWriter::new().build()?));
            // Written now so that changes inside it can find it.
            self.flush()?;
        }
        Ok(Scope { archive: Some(a.to_owned()), prefix: inner })
    }

    fn edit_text(&mut self, scope: &Scope, path: &str, create: bool, commands: &[TextCmd]) -> Result<()> {
        let vpath = Self::vpath(scope, path);
        let (before, enc) = match self.read(&vpath) {
            Some(bytes) => decode(&bytes),
            None if create => (String::new(), Encoding::Utf8),
            None => {
                self.report.blockers.push(format!("text file {vpath} does not exist"));
                return Ok(());
            }
        };
        let (after, notes) = text::apply(&before, commands);
        self.report.warnings.extend(notes.into_iter().map(|n| format!("{vpath}: {n}")));
        self.warn_encoding(&vpath, &after, enc);
        self.step("Edit", &vpath, format!("{} text command(s)", commands.len()));
        self.write_edited(scope, path, encode(&after, enc))
    }

    fn edit_xml(&mut self, scope: &Scope, path: &str, commands: &[XmlCmd]) -> Result<()> {
        let vpath = Self::vpath(scope, path);
        let Some(bytes) = self.read(&vpath) else {
            self.report.blockers.push(format!("XML file {vpath} does not exist"));
            return Ok(());
        };
        let (doc, enc) = decode(&bytes);
        let Some(doc) = self.apply_xml(&vpath, &doc, commands) else { return Ok(()) };
        self.warn_encoding(&vpath, &doc, enc);
        self.step("Edit", &vpath, format!("{} XML command(s)", commands.len()));
        self.write_edited(scope, path, encode(&doc, enc))
    }

    /// Applies the commands in order; one that fails becomes a blocker, skipped ones are warned about.
    fn apply_xml(&mut self, vpath: &str, doc: &str, commands: &[XmlCmd]) -> Option<String> {
        match xml::apply_all(doc, commands) {
            Ok((doc, notes)) => {
                self.warn(vpath, notes);
                Some(doc)
            }
            Err(e) => {
                self.report.blockers.push(format!("{vpath}: {e:#}"));
                None
            }
        }
    }

    fn warn_encoding(&mut self, vpath: &str, text: &str, enc: Encoding) {
        if let Some(c) = not_encodable(text, enc) {
            self.warn(vpath, vec![format!("the file's encoding has no \"{c}\"; it becomes \"?\"")]);
        }
    }

    fn warn(&mut self, vpath: &str, notes: Vec<String>) {
        self.report.warnings.extend(notes.into_iter().map(|n| format!("{vpath}: {n}")));
    }

    fn edit_pso(&mut self, scope: &Scope, path: &str, commands: &[XmlCmd]) -> Result<()> {
        let vpath = Self::vpath(scope, path);
        let Some(bytes) = self.read(&vpath) else {
            self.report.blockers.push(format!("PSO file {vpath} does not exist"));
            return Ok(());
        };
        match edit_pso(&bytes, commands) {
            Ok((data, detail, notes)) => {
                self.warn(&vpath, notes);
                self.step("Edit", &vpath, detail);
                self.write_edited(scope, path, data)?;
            }
            Err(e) => self.report.blockers.push(format!("{vpath}: {e:#}")),
        }
        Ok(())
    }
}

/// Applies XML edits to a PSO file: converts it to XML, edits that, and
/// writes it back with the file's own schema. Returns the new file and a
/// summary of the change for the preview, with notes on skipped commands.
fn edit_pso(bytes: &[u8], commands: &[XmlCmd]) -> Result<(Vec<u8>, String, Vec<String>)> {
    use rage_formats::{meta, pso};
    let resource = bytes.starts_with(b"RSC7");
    if !resource && !pso::is_pso(bytes) {
        bail!("not a PSO file or metadata resource (only those can be edited with <pso>)");
    }
    // Hashes print as names only when the name is known: names the XPaths
    // compare with (`Item[Name = 'adder']`) are made known first, so they
    // select what the author meant.
    rage_formats::names::register(commands.iter().flat_map(|c| {
        let xpath = match c {
            XmlCmd::Add { xpath, .. } | XmlCmd::Replace { xpath, .. } | XmlCmd::Remove { xpath } => xpath,
        };
        quoted(xpath)
    }));
    let (before, problems) = if resource {
        meta::parse(&rage_resource::Resource::from_rsc7(bytes)?)?.to_xml_with_limit(1 << 30)
    } else {
        pso::parse(bytes)?.to_xml_with_limit(1 << 30)
    };
    if let Some(p) = problems.first() {
        bail!("parts of the file cannot be read ({p}), so it cannot be written back safely");
    }
    let (doc, notes) = xml::apply_all(&before, commands)?;
    let data = crate::metadata::with_xml(bytes, &doc).context("the edited XML does not fit the file's structure")?;
    let (added, removed) = changed_lines(&before, &doc);
    let detail = format!("{} XML command(s) on the PSO data: {added} line(s) added, {removed} removed", commands.len());
    Ok((data, detail, notes))
}

/// The quoted literals of an XPath (`'…'` or `"…"`).
fn quoted(xpath: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = xpath;
    while let Some(start) = rest.find(['\'', '"']) {
        let q = &rest[start..start + 1];
        let Some(len) = rest[start + 1..].find(q) else { break };
        out.push(rest[start + 1..start + 1 + len].to_owned());
        rest = &rest[start + 2 + len..];
    }
    out
}

/// Lines only in `after` and lines only in `before` (counted with repeats).
fn changed_lines(before: &str, after: &str) -> (usize, usize) {
    let mut count: HashMap<&str, isize> = HashMap::new();
    // Trimmed, so that re-indented lines do not count as changed.
    for l in before.lines() {
        *count.entry(l.trim()).or_default() -= 1;
    }
    for l in after.lines() {
        *count.entry(l.trim()).or_default() += 1;
    }
    let added = count.values().filter(|n| **n > 0).map(|n| *n as usize).sum();
    let removed = count.values().filter(|n| **n < 0).map(|n| n.unsigned_abs()).sum();
    (added, removed)
}

/// Why the package cannot be installed into this game at all: it is for another one, or a choice is still to be made.
fn no_content(game_dir: &Path, pkg: &Package) -> Option<String> {
    if pkg.chosen().is_some_and(|c| c.is_for(game_dir)) {
        return None;
    }
    let choices = pkg.choices(game_dir);
    if pkg.chosen().is_some() || choices.is_empty() {
        let mut games: Vec<&str> = Vec::new();
        for c in pkg.contents.iter().filter(|c| pkg.chosen().is_none_or(|chosen| std::ptr::eq(chosen, *c))) {
            if !games.contains(&c.game_name()) {
                games.push(c.game_name());
            }
        }
        return Some(format!("the package is for {}, not for {}", games.join(", "), game_of(game_dir).name()));
    }
    let labels: Vec<String> = choices.iter().map(|&i| format!("\"{}\"", pkg.contents[i].label())).collect();
    Some(format!("the package has several contents, choose one of them: {}", labels.join(", ")))
}

fn run(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, pkg: &Package, dry: bool) -> Result<Report> {
    let mut pkg = pkg.clone();
    pkg.choose_only(game_dir);
    if let Some(blocker) = no_content(game_dir, &pkg) {
        return Ok(Report { blockers: vec![blocker], ..Report::default() });
    }
    let mut r = Run {
        game_dir,
        keys,
        pkg: &pkg,
        dry,
        gta4: game_of(game_dir) == Game::Gta4,
        group: group_name(&pkg),
        report: Report::default(),
        pending: Vec::new(),
        staged: HashMap::new(),
        created: HashSet::new(),
        defragment: Vec::new(),
    };
    if let Some(content) = pkg.chosen() {
        r.walk(&content.commands, &Scope { archive: None, prefix: String::new() })?;
    }
    r.flush()?;
    r.defragment_all();
    r.note_update_folder();
    Ok(r.report)
}

/// What installing the package would do, without changing anything.
pub fn preview(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, pkg: &Package) -> Result<Report> {
    run(game_dir, keys, pkg, true)
}

/// Installs the package into the mods folder. Refuses if the preview found blockers.
pub fn install(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, pkg: &Package) -> Result<Report> {
    let plan = preview(game_dir, keys.clone(), pkg)?;
    if !plan.blockers.is_empty() {
        bail!("the package cannot be installed:\n  {}", plan.blockers.join("\n  "));
    }
    run(game_dir, keys, pkg, false)
}

/// Undoes everything a package installed.
pub fn uninstall(game_dir: &Path, group: &str) -> Result<Vec<Entry>> {
    let Some(mods) = rage_mods::mods_dir(game_dir) else { bail!("no mods folder") };
    Journal::new(&mods).undo_group(group)
}

#[cfg(test)]
mod more_tests;
