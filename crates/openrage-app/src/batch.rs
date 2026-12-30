//! Extracting several files and folders at once, optionally converting on the
//! way out ("Export to"): texture dictionaries to PNG or DDS images, metadata
//! to XML, models to glTF, audio containers to WAV. Shared by CLI and GUI.
//! Which file can become what says [`crate::formats`].
//!
//! Every selected path is extracted with the game's own extractor into a
//! staging folder inside the target, converted there, and then moved into
//! place. That way a failure never leaves half a file, two selected items of
//! the same name both arrive (the second one numbered), and only files of this
//! run are ever converted or renamed.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, bail};
use rage_crypto::GtaVKeys;
use rage_rpf::vfs::{self, Node};

use crate::extract::{ExtractSummary, human_size};
use crate::formats::{self, Format};

mod convert;
mod files;
mod folder;

pub use files::{numbered, unique_name};

/// The folder inside the target that holds files until they are complete.
const STAGING: &str = ".openrage-extract";

/// The image format textures are written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextureFormat {
    Png,
    Dds,
}

/// What is converted while extracting; everything else is written as it is. Which files that concerns says
/// [`crate::formats`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Conversions {
    /// Texture dictionaries become a folder of images.
    pub textures: Option<TextureFormat>,
    /// Metadata files (and other files with an XML form) become XML text.
    pub meta_xml: bool,
    /// Models become glTF files (`.glb`) with their textures inside.
    pub models_glb: bool,
    /// Models become OBJ files that can be read back. Not part of `all`.
    pub models_obj: bool,
    /// Audio containers become WAV files.
    pub audio_wav: bool,
    /// Models and texture dictionaries of GTA IV and GTA V, and GTA V's audio containers, become OpenIV's openFormats
    /// text files (`.odr`, `.oft`, `.odd`, `.otd`, `.oac`). Not part of `all`: it is the other form of the same files.
    pub openformats: bool,
    /// Text tables and GTA IV's files with a text form become text.
    pub text: bool,
    /// Scaleform movies become Flash files.
    pub movies_swf: bool,
}

/// The kinds of files that have a converter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A texture or particle dictionary, a loose `.dds`, or the picture of a clip recorded in GTA IV.
    Textures,
    Metadata,
    Model,
    Audio,
}

impl Kind {
    /// The kind of the file called `name`, if it has a converter in any game.
    pub fn of(name: &str) -> Option<Self> {
        // (Without an extension only the game says what a file is.)
        if formats::extension(name).is_empty() {
            return None;
        }
        formats::in_any_game(name).find_map(|row| match row.exports.first()? {
            Format::Png | Format::Dds => Some(Self::Textures),
            Format::Xml => Some(Self::Metadata),
            Format::Gltf | Format::Obj | Format::OpenFormats => Some(Self::Model),
            Format::Wav => Some(Self::Audio),
            Format::Text | Format::Swf => None,
        })
    }
}

impl Conversions {
    /// The names `parse` understands, for help texts.
    pub const NAMES: &'static str = "raw, png, dds, xml, glb, obj, wav, text, swf, openformats, all";

    /// `raw`, `png`, `dds`, `xml`, `glb`, `obj`, `wav`, `text`, `swf`, `openformats`, or `all` (PNG, XML, glTF, WAV,
    /// text and SWF).
    pub fn parse(name: &str) -> Option<Self> {
        let none = Self::default();
        Some(match name {
            "raw" => none,
            "png" => Self { textures: Some(TextureFormat::Png), ..none },
            "dds" => Self { textures: Some(TextureFormat::Dds), ..none },
            "xml" => Self { meta_xml: true, ..none },
            "glb" => Self { models_glb: true, ..none },
            "obj" => Self { models_obj: true, ..none },
            "wav" => Self { audio_wav: true, ..none },
            "text" => Self { text: true, ..none },
            "swf" => Self { movies_swf: true, ..none },
            "openformats" => Self { openformats: true, ..none },
            "all" => Self {
                textures: Some(TextureFormat::Png),
                meta_xml: true,
                models_glb: true,
                models_obj: false,
                audio_wav: true,
                openformats: false,
                text: true,
                movies_swf: true,
            },
            _ => return None,
        })
    }

    pub fn is_raw(self) -> bool {
        self == Self::default()
    }

    fn wants(self, format: Format) -> bool {
        match format {
            Format::Png => self.textures == Some(TextureFormat::Png),
            Format::Dds => self.textures == Some(TextureFormat::Dds),
            Format::Gltf => self.models_glb,
            Format::Obj => self.models_obj,
            Format::OpenFormats => self.openformats,
            Format::Wav => self.audio_wav,
            Format::Xml => self.meta_xml,
            Format::Text => self.text,
            Format::Swf => self.movies_swf,
        }
    }

    /// The format the file called `name` of `game` is converted to: the first of its formats that is asked for.
    pub fn for_file(self, game: Game, name: &str) -> Option<Format> {
        formats::exports(game, name).iter().copied().find(|f| self.wants(*f))
    }
}

pub use rage_core::game::Game;

/// The game whose files are extracted (the same extension differs between them).
/// A folder with no game, or with the programs of several, gives GTA V unless
/// one of RDR2, GTA IV is there (in that order).
pub fn game_of(game_dir: &Path) -> Game {
    use rage_core::game::Gta5Edition;
    crate::detect::game_of(game_dir, &["rdr2", "gta4", "gta5", "gta6"]).unwrap_or(Game::Gta5(Gta5Edition::Legacy))
}

/// Where the files come from.
#[derive(Clone)]
pub struct Source {
    pub game_dir: PathBuf,
    pub keys: Option<Arc<GtaVKeys>>,
    /// Read files the way the game sees them, with the mods folder applied.
    pub overlay: bool,
}

impl Source {
    pub(crate) fn resolve(&self, vpath: &str) -> Result<Node> {
        Ok(if self.overlay {
            rage_mods::resolve(&self.game_dir, vpath, self.keys.clone())?.0
        } else {
            vfs::resolve(&self.game_dir, vpath, self.keys.clone())?
        })
    }
}

/// One selected path and the name it gets in the target folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub vpath: String,
    pub name: String,
}

/// The jobs of a selection: every path once, and nothing that a selected
/// folder above it brings along anyway.
pub fn plan(vpaths: &[String]) -> Vec<Job> {
    let clean: Vec<String> = vpaths.iter().map(|v| v.trim_matches(['/', '\\']).replace('\\', "/")).collect();
    let mut seen = HashSet::new();
    let mut jobs = Vec::new();
    for v in &clean {
        let lower = v.to_ascii_lowercase();
        let covered = clean.iter().any(|other| {
            let other = other.to_ascii_lowercase();
            lower.len() > other.len() + 1 && lower.starts_with(&other) && lower.as_bytes()[other.len()] == b'/'
        });
        if v.is_empty() || covered || !seen.insert(lower) {
            continue;
        }
        let name = v.rsplit('/').next().unwrap_or(v).to_owned();
        jobs.push(Job { vpath: v.clone(), name });
    }
    jobs
}

/// What happened to a batch.
#[derive(Debug, Default, Clone)]
pub struct BatchSummary {
    /// The folder everything was extracted into.
    pub target: PathBuf,
    /// Files read from the game (before converting).
    pub files: u64,
    pub bytes: u64,
    /// Files that were converted.
    pub converted: u64,
    /// Files written as they are although a conversion was asked for: their
    /// kind has no converter, or converting failed.
    pub unconverted: u64,
    /// `name → new name` of everything renamed because the name was taken.
    pub renamed: Vec<String>,
    pub failures: Vec<String>,
    /// `file: what its converted form does not have`; not failures.
    pub notes: Vec<String>,
    pub cancelled: bool,
}

impl BatchSummary {
    /// The status line for the finished batch.
    pub fn message(&self) -> String {
        if self.cancelled {
            return format!("Cancelled after {} files.", self.files);
        }
        let mut m = format!("Extracted {} files ({}) to {}", self.files, human_size(self.bytes), self.target.display());
        if self.converted + self.unconverted > 0 {
            m.push_str(&format!(" — {} converted, {} extracted as they are", self.converted, self.unconverted));
        }
        if let Some(first) = self.renamed.first() {
            m.push_str(&format!(" — {} renamed (name used twice), first: {first}", self.renamed.len()));
        }
        if let Some(first) = self.failures.first() {
            m.push_str(&format!(" — {} failures, first: {first}", self.failures.len()));
        }
        m
    }
}

/// Progress of a batch: called after every file.
#[derive(Debug, Clone, Copy)]
pub struct Step<'a> {
    /// False while extracting, true while converting.
    pub converting: bool,
    pub files: u64,
    pub bytes: u64,
    pub path: &'a str,
}

/// Extracts `vpaths` (files, folders, archives) into `out` and converts what
/// `conversions` names. A path that cannot be extracted is listed in the
/// summary's failures; the others are still extracted. Setting `cancel` stops
/// at the next file; what is complete by then stays.
pub fn extract_batch(
    source: &Source,
    vpaths: &[String],
    out: &Path,
    conversions: Conversions,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Step),
) -> Result<BatchSummary> {
    fs::create_dir_all(out).with_context(|| format!("creating {}", out.display()))?;
    let staging = out.join(STAGING);
    let _ = fs::remove_dir_all(&staging);
    let mut run = Run {
        source,
        game: game_of(&source.game_dir),
        conversions,
        cancel,
        progress,
        summary: BatchSummary { target: out.to_path_buf(), ..Default::default() },
        claimed: HashSet::new(),
    };
    for (n, job) in plan(vpaths).iter().enumerate() {
        if run.cancelled() {
            break;
        }
        run.job(job, &staging.join(n.to_string()), out);
    }
    let _ = fs::remove_dir_all(&staging);
    Ok(run.summary)
}

struct Run<'a> {
    source: &'a Source,
    game: Game,
    conversions: Conversions,
    cancel: &'a AtomicBool,
    progress: &'a mut dyn FnMut(Step),
    summary: BatchSummary,
    /// Names already used at the top of the target folder (lower case).
    claimed: HashSet<String>,
}

impl Run<'_> {
    fn cancelled(&mut self) -> bool {
        self.summary.cancelled |= self.cancel.load(Ordering::Relaxed);
        self.summary.cancelled
    }

    /// Extracts one job into its staging folder, converts it and moves it into `out`.
    fn job(&mut self, job: &Job, stage: &Path, out: &Path) {
        if let Err(e) = self.extract(job, stage, out) {
            self.summary.failures.push(format!("{}: {e:#}", job.vpath));
        }
        if !self.conversions.is_raw() {
            self.convert_tree(stage, &job.vpath);
        }
        self.deliver(job, stage, out);
    }

    fn extract(&mut self, job: &Job, stage: &Path, out: &Path) -> Result<()> {
        fs::create_dir_all(stage)?;
        let node = self.source.resolve(&job.vpath)?;
        if matches!(node, Node::Dir(_)) {
            // (Before everything in it is copied for nothing.)
            self.refuse_itself(job, &out.join(&job.name))?;
        }
        let (files, bytes) = (self.summary.files, self.summary.bytes);
        let progress = &mut *self.progress;
        let mut step = |s: &ExtractSummary, path: &str| {
            progress(Step { converting: false, files: files + s.files, bytes: bytes + s.bytes, path })
        };
        let done = match node {
            Node::Dir(dir) => {
                let written = [out, &out.join(&job.name), &out.join(STAGING)];
                let contents = folder::contents(self.source, &job.vpath, &dir, &written);
                folder::extract(contents, &job.name, stage, self.cancel, &mut step)?
            }
            node => extract_node(node, &job.name, stage, self.cancel, &mut step)?,
        };
        self.summary.files += done.files;
        self.summary.bytes += done.bytes;
        self.summary.failures.extend(done.failures);
        self.summary.cancelled |= done.cancelled;
        Ok(())
    }

    /// Converts the files below `stage` that have a converter; `job` is the
    /// virtual path of the file or folder they come from.
    fn convert_tree(&mut self, stage: &Path, job: &str) {
        let ctx = convert::Context { source: self.source, game: self.game };
        for (n, path) in files::walk(stage).into_iter().enumerate() {
            if self.cancelled() {
                return;
            }
            let rel = files::relative(stage, &path);
            let name = rel.rsplit('/').next().unwrap_or(&rel);
            let conversion = self.conversions.for_file(self.game, name);
            let mut left_out = Vec::new();
            let outcome = conversion.map(|c| convert::convert(&ctx, c, &path, &staged_from(job, &rel), &mut left_out));
            self.summary.notes.extend(left_out.into_iter().map(|n| format!("{rel}: {n}")));
            match outcome {
                Some(Ok(problems)) => {
                    self.summary.converted += 1;
                    self.summary.failures.extend(problems.into_iter().map(|p| format!("{rel}: {p}")));
                }
                Some(Err(e)) => {
                    self.summary.unconverted += 1;
                    self.summary.failures.push(format!("{rel}: not converted, extracted as it is ({e:#})"));
                }
                None => self.summary.unconverted += 1,
            }
            (self.progress)(Step { converting: true, files: n as u64 + 1, bytes: 0, path: &rel });
        }
    }

    /// Moves what a job staged into the target folder, under a name not used yet in this run.
    fn deliver(&mut self, job: &Job, stage: &Path, out: &Path) {
        for name in files::children(stage) {
            let free = unique_name(&name, &mut self.claimed);
            if free != name {
                self.summary.renamed.push(format!("{name} → {free}"));
            }
            let target = out.join(&free);
            let moved =
                self.refuse_itself(job, &target).and_then(|()| Ok(files::move_merge(&stage.join(&name), &target)?));
            if let Err(e) = moved {
                self.summary.failures.push(format!("{free}: {e}"));
            }
        }
    }
}

impl Run<'_> {
    /// Refuses to write to `target` if that is what `job` extracts: a file or folder of the game itself. With a
    /// changed copy in the mods folder it would otherwise replace the original.
    fn refuse_itself(&self, job: &Job, target: &Path) -> Result<()> {
        let own = vfs::find_case_insensitive(&self.source.game_dir, &job.vpath);
        let real = |path: &Path| fs::canonicalize(path).ok();
        if own.and_then(|own| real(&own)).is_some_and(|own| real(target) == Some(own)) {
            bail!("this is the game's own; choose another folder to extract it to");
        }
        Ok(())
    }
}

/// The virtual path of the file staged as `rel` by the job for the path `job`.
///
/// A file on its own is the job itself: GTA VI finds files by names that are not those they are saved under.
fn staged_from(job: &str, rel: &str) -> String {
    match (rel.contains('/'), job.rsplit_once('/')) {
        (false, _) => job.to_owned(),
        (true, Some((parent, _))) => format!("{parent}/{rel}"),
        (true, None) => rel.to_owned(),
    }
}

type NodeProgress<'a> = &'a mut dyn FnMut(&ExtractSummary, &str);

/// Extracts what `node` stands for below `stage`, as a file or folder called `name`.
fn extract_node(
    node: Node,
    name: &str,
    stage: &Path,
    cancel: &AtomicBool,
    progress: NodeProgress,
) -> Result<ExtractSummary> {
    match node {
        Node::ArchiveFile(rpf, id) | Node::ArchiveDir(rpf, id) => {
            crate::extract::extract_entry(&rpf, id, stage, false, cancel, progress)
        }
        Node::Gta4Dir(a, id) | Node::Gta4File(a, id) => crate::gta4::extract(&a, id, stage, cancel, progress),
        Node::PlainFile(path) => copy_plain(&path, name, stage),
        other => extract_flat(other, name, stage, cancel, progress),
    }
}

/// Red Dead Redemption 2 and GTA VI archives: their folders are only paths,
/// so a folder is extracted into one named after it.
fn extract_flat(
    node: Node,
    name: &str,
    stage: &Path,
    cancel: &AtomicBool,
    progress: NodeProgress,
) -> Result<ExtractSummary> {
    let folder = || vfs::safe_relative_path(name).map(|n| stage.join(n)).with_context(|| format!("unsafe name {name}"));
    match node {
        Node::Rpf8File(rpf, i) => crate::extract::extract_rpf8(&rpf, "", Some(i), stage, cancel, progress),
        Node::Rpf8Dir(rpf, dir) => crate::extract::extract_rpf8(&rpf, &dir, None, &folder()?, cancel, progress),
        Node::Rpf9File(rpf, i) => crate::rpf9::extract(&rpf, "", Some(i), stage, false, cancel, progress),
        Node::Rpf9Dir(rpf, dir) => crate::rpf9::extract(&rpf, &dir, None, &folder()?, false, cancel, progress),
        _ => bail!("cannot be extracted"),
    }
}

/// A loose file of the game folder is copied.
fn copy_plain(path: &Path, name: &str, stage: &Path) -> Result<ExtractSummary> {
    let safe = vfs::safe_relative_path(name).with_context(|| format!("unsafe name {name}"))?;
    let target = stage.join(safe);
    let bytes = files::copy(path, &target)?;
    Ok(ExtractSummary { target, files: 1, bytes, ..Default::default() })
}

#[cfg(test)]
mod tests;
