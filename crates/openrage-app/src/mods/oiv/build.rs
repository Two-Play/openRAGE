//! Writing OpenIV packages (`.oiv`, format 2.2, for GTA IV also 1.1): `assembly.xml`, the files
//! under `content/` and an optional `icon.png`, in a ZIP.
//!
//! A [`PackageBuilder`] takes changes by their path in the game, as the game
//! sees it (`update/update.rpf/common/data/x.meta`). Each `.rpf` (GTA IV: also `.img`) along the path
//! becomes an `<archive>` of the script, so the package says exactly which
//! archive a file goes into, nested ones included.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Seek, Write};
use std::path::Path;

use anyhow::{Context, Result, bail};

use super::package::{Append, EPISODE_FOLDERS, PackageGame};

/// What the package says about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageInfo {
    pub name: String,
    /// `major.minor`, optionally followed by a tag: `1.0`, `1.2 Beta`.
    pub version: String,
    pub author: String,
    /// A web page of the author or the mod.
    pub web: String,
    /// One line shown in lists.
    pub description: String,
    /// The long description shown before installing.
    pub large_description: String,
    pub licence: String,
    /// A PNG shown with the package.
    pub icon: Option<Vec<u8>>,
}

impl Default for PackageInfo {
    fn default() -> Self {
        PackageInfo {
            name: String::new(),
            version: "1.0".to_owned(),
            author: String::new(),
            web: String::new(),
            description: String::new(),
            large_description: String::new(),
            licence: String::new(),
            icon: None,
        }
    }
}

/// The version split into major, minor and tag.
pub fn parse_version(version: &str) -> Result<(u32, u32, String)> {
    let version = version.trim();
    let (number, tag) = version.split_once(char::is_whitespace).unwrap_or((version, ""));
    let (major, minor) = number.split_once('.').unwrap_or((number, "0"));
    let parse = |n: &str| n.parse::<u32>().ok();
    match (parse(major), parse(minor)) {
        (Some(major), Some(minor)) => Ok((major, minor, tag.trim().to_owned())),
        _ => bail!("{version}: a version is major.minor, e.g. 1.0 or 1.2 Beta"),
    }
}

/// Checks what a package needs before it is built.
pub fn check_info(info: &PackageInfo) -> Result<()> {
    if info.name.trim().is_empty() {
        bail!("the package needs a name");
    }
    if info.author.trim().is_empty() {
        bail!("the package needs an author");
    }
    parse_version(&info.version)?;
    if let Some(icon) = &info.icon
        && !icon.starts_with(b"\x89PNG")
    {
        bail!("the icon has to be a PNG image");
    }
    Ok(())
}

/// The format a package is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PackageFormat {
    /// 2.2, the current one.
    #[default]
    New,
    /// 1.1, for versions of OpenIV from before GTA V. It has no place for a version and a web page of the author, and
    /// no commands for XML files and archives inside archives.
    Old,
}

/// The kind of an archive of GTA IV, as packages name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveKind {
    Img3,
    Rpf2,
    Rpf3,
}

/// One command of the script being built.
#[derive(Debug, Clone)]
enum Item {
    Add { source: String, target: String },
    Delete { target: String },
    Archive { path: String, kind: &'static str, create: bool, items: Vec<Item> },
    Xml { path: String, adds: Vec<(String, Append, String)> },
}

/// Collects the changes of a package and writes it.
#[derive(Debug, Clone)]
pub struct PackageBuilder {
    info: PackageInfo,
    game: PackageGame,
    format: PackageFormat,
    /// GTA IV: the packages (by lower-case path) known to be other than RPF2.
    kinds: BTreeMap<String, ArchiveKind>,
    items: Vec<Item>,
    /// Content files by their path under `content/`.
    files: BTreeMap<String, Vec<u8>>,
}

/// A path as `/`-separated parts, without a leading mods folder.
fn parts(game_path: &str) -> Result<Vec<String>> {
    let mut parts: Vec<String> = game_path.split(['/', '\\']).filter(|p| !p.is_empty()).map(str::to_owned).collect();
    if parts.first().is_some_and(|p| p.eq_ignore_ascii_case("mods")) {
        parts.remove(0);
    }
    if parts.is_empty() || parts.iter().any(|p| p == "." || p == ".." || p.contains(':')) {
        bail!("{game_path}: not a path in the game");
    }
    Ok(parts)
}

/// Whether a file is an archive by its name: `.rpf`, in GTA IV also `.img`.
pub fn is_archive_name(game: PackageGame, name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.ends_with(".rpf") || game != PackageGame::Five && name.ends_with(".img")
}

/// `parts` split at every archive: the archives along the way (each relative
/// to the one before) and what is left inside the last one.
fn split_archives(game: PackageGame, parts: &[String]) -> (Vec<String>, Vec<String>) {
    let mut archives = Vec::new();
    let mut start = 0;
    for (i, p) in parts.iter().enumerate().take(parts.len().saturating_sub(1)) {
        if is_archive_name(game, p) {
            archives.push(parts[start..=i].join("\\"));
            start = i + 1;
        }
    }
    (archives, parts[start..].to_vec())
}

impl PackageBuilder {
    /// A package for GTA V.
    pub fn new(info: PackageInfo) -> Self {
        Self::for_game(info, PackageGame::Five, PackageFormat::New)
    }

    /// A package for `game` in `format` (see [`PackageFormat`]; checked when it is written).
    pub fn for_game(info: PackageInfo, game: PackageGame, format: PackageFormat) -> Self {
        PackageBuilder { info, game, format, kinds: BTreeMap::new(), items: Vec::new(), files: BTreeMap::new() }
    }

    pub fn game(&self) -> PackageGame {
        self.game
    }

    /// Says what kind of archive the one at `game_path` is (GTA IV), as its name does not tell RPF3 from RPF2.
    pub fn archive_kind(&mut self, game_path: &str, kind: ArchiveKind) {
        self.kinds.insert(game_path.to_ascii_lowercase(), kind);
    }

    /// The game the package is written for: one for GTA IV that only changes the episodes is for those.
    fn target(&self) -> PackageGame {
        let in_episode = |i: &Item| {
            let path = match i {
                Item::Add { target, .. } | Item::Delete { target } => target,
                Item::Archive { path, .. } | Item::Xml { path, .. } => path,
            };
            let first = path.split('\\').next().unwrap_or_default();
            EPISODE_FOLDERS.iter().any(|e| first.eq_ignore_ascii_case(e))
        };
        match self.game {
            PackageGame::Iv if !self.items.is_empty() && self.items.iter().all(in_episode) => PackageGame::Eflc,
            game => game,
        }
    }

    /// What the script calls the kind of the archive at `path` (parts joined by `\`).
    fn kind_of(&self, path: &str) -> &'static str {
        if self.game == PackageGame::Five {
            return "RPF7";
        }
        let image = path.to_ascii_lowercase().ends_with(".img");
        match self.kinds.get(&path.replace('\\', "/").to_ascii_lowercase()) {
            Some(ArchiveKind::Rpf3) => "RPF3",
            Some(ArchiveKind::Rpf2) => "RPF2",
            Some(ArchiveKind::Img3) => "IMG3",
            None if image => "IMG3",
            None => "RPF2",
        }
    }

    pub fn info(&self) -> &PackageInfo {
        &self.info
    }

    /// Whether nothing was added yet.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The commands of the archives along `archives`, created as needed.
    fn scope(&mut self, archives: &[String]) -> &mut Vec<Item> {
        let kinds: Vec<&'static str> = archives.iter().map(|a| self.kind_of(a)).collect();
        let mut items = &mut self.items;
        for (path, kind) in archives.iter().zip(kinds) {
            let at =
                items.iter().position(|i| matches!(i, Item::Archive { path: p, .. } if p.eq_ignore_ascii_case(path)));
            let at = at.unwrap_or_else(|| {
                items.push(Item::Archive { path: path.clone(), kind, create: false, items: Vec::new() });
                items.len() - 1
            });
            let Item::Archive { items: inner, .. } = &mut items[at] else { unreachable!("an archive") };
            items = inner;
        }
        items
    }

    /// Puts `data` at `game_path`, replacing what is there.
    pub fn add(&mut self, game_path: &str, data: Vec<u8>) -> Result<()> {
        let parts = parts(game_path)?;
        let source = parts.join("/");
        let (archives, inner) = split_archives(self.game, &parts);
        let target = inner.join("\\");
        let items = self.scope(&archives);
        let same = |i: &Item| matches!(i, Item::Add { target: t, .. } | Item::Delete { target: t } if t.eq_ignore_ascii_case(&target));
        let add = Item::Add { source: source.clone(), target: target.clone() };
        match items.iter().position(same) {
            Some(at) => items[at] = add,
            None => items.push(add),
        }
        self.files.insert(source, data);
        Ok(())
    }

    /// Reads the file at `file` and puts it at `game_path`.
    pub fn add_file(&mut self, game_path: &str, file: &Path) -> Result<()> {
        let data = fs::read(file).with_context(|| format!("reading {}", file.display()))?;
        self.add(game_path, data)
    }

    /// Removes the file or folder at `game_path` (inside an archive).
    pub fn delete(&mut self, game_path: &str) -> Result<()> {
        let parts = parts(game_path)?;
        let (archives, inner) = split_archives(self.game, &parts);
        if archives.is_empty() {
            bail!("{game_path}: packages only remove files inside archives");
        }
        let target = inner.join("\\");
        self.scope(&archives).push(Item::Delete { target });
        Ok(())
    }

    /// Marks the archive at `game_path` as one the package creates when it is missing.
    pub fn create_archive(&mut self, game_path: &str) -> Result<()> {
        let parts = parts(game_path)?;
        if !parts.last().is_some_and(|p| is_archive_name(self.game, p)) {
            bail!("{game_path} is not an archive");
        }
        let (mut archives, last) = split_archives(self.game, &parts);
        archives.push(last.join("\\"));
        let (parent, own) = archives.split_at(archives.len() - 1);
        let kind = self.kind_of(&own[0]);
        let items = self.scope(parent);
        let own = &own[0];
        match items.iter_mut().find(|i| matches!(i, Item::Archive { path, .. } if path.eq_ignore_ascii_case(own))) {
            Some(Item::Archive { create, .. }) => *create = true,
            _ => items.push(Item::Archive { path: own.clone(), kind, create: true, items: Vec::new() }),
        }
        Ok(())
    }

    /// Adds `content` (raw XML) to the XML file at `file_game_path`, relative to the node at `xpath`.
    pub fn xml_add(&mut self, file_game_path: &str, xpath: &str, append: Append, content: &str) -> Result<()> {
        let parts = parts(file_game_path)?;
        let (archives, inner) = split_archives(self.game, &parts);
        let path = inner.join("\\");
        let items = self.scope(&archives);
        let add = (xpath.to_owned(), append, content.to_owned());
        match items.iter_mut().find(|i| matches!(i, Item::Xml { path: p, .. } if p.eq_ignore_ascii_case(&path))) {
            Some(Item::Xml { adds, .. }) => adds.push(add),
            _ => items.push(Item::Xml { path, adds: vec![add] }),
        }
        Ok(())
    }

    /// `assembly.xml` of the package.
    pub fn assembly(&self) -> Result<String> {
        check_info(&self.info)?;
        if self.format == PackageFormat::Old {
            return self.old_assembly();
        }
        let (major, minor, tag) = parse_version(&self.info.version)?;
        let i = &self.info;
        let mut out = String::new();
        out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
        out.push_str(&format!(
            "<package version=\"2.2\" id=\"{}\" target=\"{}\">\n",
            package_id(&i.name),
            self.target().id()
        ));
        out.push_str("  <metadata>\n");
        out.push_str(&format!("    <name>{}</name>\n", escape(&i.name)));
        out.push_str(&format!("    <version>\n      <major>{major}</major>\n      <minor>{minor}</minor>\n"));
        if !tag.is_empty() {
            out.push_str(&format!("      <tag>{}</tag>\n", escape(&tag)));
        }
        out.push_str("    </version>\n    <author>\n");
        out.push_str(&format!("      <displayName>{}</displayName>\n", escape(&i.author)));
        if !i.web.is_empty() {
            out.push_str(&format!("      <web>{}</web>\n", escape(&i.web)));
        }
        out.push_str("    </author>\n");
        out.push_str(&format!("    <description>{}</description>\n", cdata(&i.description)));
        if !i.large_description.is_empty() {
            out.push_str(&format!(
                "    <largeDescription displayName=\"Description\">{}</largeDescription>\n",
                cdata(&i.large_description)
            ));
        }
        if !i.licence.is_empty() {
            out.push_str(&format!("    <licence displayName=\"Licence\">{}</licence>\n", cdata(&i.licence)));
        }
        out.push_str("  </metadata>\n");
        out.push_str("  <colors>\n    <headerBackground useBlackTextColor=\"False\">$FF2B2B2B</headerBackground>\n    <iconBackground>$FF2B2B2B</iconBackground>\n  </colors>\n");
        out.push_str("  <content>\n");
        write_items(&mut out, &self.items, 2);
        out.push_str("  </content>\n</package>\n");
        Ok(out)
    }

    /// `assembly.xml` in format 1.1.
    fn old_assembly(&self) -> Result<String> {
        if self.game == PackageGame::Five {
            bail!("format 1.1 is from before GTA V: packages for it have format 2.2");
        }
        let (i, game) = (&self.info, self.target().id());
        let mut out = String::new();
        out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<package version=\"1.1\">\n  <metadata>\n");
        // There is no place for a version: it stays readable in the name, which also tells two versions apart.
        out.push_str(&format!("    <name>{} {}</name>\n", escape(&i.name), escape(i.version.trim())));
        out.push_str(&format!("    <author>{}</author>\n", escape(&i.author)));
        out.push_str(&format!("    <target>\n      <game>{game}</game>\n    </target>\n"));
        // One line, as the format asks for.
        let line = i.description.split_whitespace().collect::<Vec<_>>().join(" ");
        out.push_str(&format!("    <description>{}</description>\n", escape(&line)));
        let link = |web: &str| match web {
            "" => String::new(),
            web => format!(" link=\"{0}\" linkTitle=\"{0}\"", escape(web)),
        };
        if !i.large_description.is_empty() || !i.web.is_empty() {
            out.push_str(&format!(
                "    <largeDescription displayName=\"Description\"{}>{}</largeDescription>\n",
                link(&i.web),
                cdata(if i.large_description.is_empty() { &i.description } else { &i.large_description })
            ));
        }
        if !i.licence.is_empty() {
            out.push_str(&format!("    <licence displayName=\"Licence\">{}</licence>\n", cdata(&i.licence)));
        }
        out.push_str("  </metadata>\n");
        out.push_str(&format!(
            "  <content gameID=\"{game}\" name=\"Install\" description=\"{}\">\n",
            escape(if line.is_empty() { &i.name } else { &line })
        ));
        write_old_items(&mut out, &self.items, 2)?;
        out.push_str("  </content>\n</package>\n");
        Ok(out)
    }

    /// Writes the package as a ZIP to `out`.
    pub fn write_to<W: Write + Seek>(&self, out: W) -> Result<()> {
        if self.items.is_empty() {
            bail!("the package changes nothing");
        }
        let assembly = self.assembly()?;
        let mut zip = zip::ZipWriter::new(out);
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        zip_file(&mut zip, "assembly.xml".to_owned(), assembly.as_bytes(), opts)?;
        if let Some(icon) = &self.info.icon {
            zip_file(&mut zip, "icon.png".to_owned(), icon, opts)?;
        }
        for (name, data) in &self.files {
            zip_file(&mut zip, format!("content/{name}"), data, opts)?;
        }
        zip.finish()?;
        Ok(())
    }

    /// Writes the package to `path` (first next to it, then moved there).
    pub fn write(&self, path: &Path) -> Result<u64> {
        let mut tmp_name = path.file_name().context("no file name")?.to_owned();
        tmp_name.push(".part");
        let tmp = path.with_file_name(tmp_name);
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let written = (|| -> Result<u64> {
            self.write_to(fs::File::create(&tmp).with_context(|| format!("creating {}", tmp.display()))?)?;
            fs::rename(&tmp, path).with_context(|| format!("writing {}", path.display()))?;
            Ok(fs::metadata(path)?.len())
        })();
        if written.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        written
    }
}

/// One file of the ZIP.
fn zip_file<W: Write + Seek>(
    zip: &mut zip::ZipWriter<W>,
    name: String,
    data: &[u8],
    opts: zip::write::SimpleFileOptions,
) -> Result<()> {
    zip.start_file(name, opts)?;
    zip.write_all(data)?;
    Ok(())
}

fn write_items(out: &mut String, items: &[Item], depth: usize) {
    let pad = "  ".repeat(depth);
    for item in items {
        match item {
            Item::Add { source, target } => {
                out.push_str(&format!("{pad}<add source=\"{}\">{}</add>\n", escape(source), escape(target)));
            }
            Item::Delete { target } => out.push_str(&format!("{pad}<delete>{}</delete>\n", escape(target))),
            Item::Archive { path, kind, create, items } => {
                let create = if *create { "True" } else { "False" };
                out.push_str(&format!(
                    "{pad}<archive path=\"{}\" createIfNotExist=\"{create}\" type=\"{kind}\">\n",
                    escape(path)
                ));
                write_items(out, items, depth + 1);
                out.push_str(&format!("{pad}</archive>\n"));
            }
            Item::Xml { path, adds } => {
                out.push_str(&format!("{pad}<xml path=\"{}\">\n", escape(path)));
                for (xpath, append, content) in adds {
                    let append = match append {
                        Append::First => "First",
                        Append::Last => "Last",
                        Append::Before => "Before",
                        Append::After => "After",
                    };
                    out.push_str(&format!(
                        "{pad}  <add xpath=\"{}\" append=\"{append}\">\n{pad}    {content}\n{pad}  </add>\n",
                        escape(xpath)
                    ));
                }
                out.push_str(&format!("{pad}</xml>\n"));
            }
        }
    }
}

/// [`write_items`] for format 1.1: other names, and the sources count from the package itself.
fn write_old_items(out: &mut String, items: &[Item], depth: usize) -> Result<()> {
    let pad = "  ".repeat(depth);
    for item in items {
        match item {
            Item::Add { source, target } => {
                let source = escape(&source.replace('/', "\\"));
                out.push_str(&format!("{pad}<add source=\"content\\{source}\">{}</add>\n", escape(target)));
            }
            Item::Delete { target } => out.push_str(&format!("{pad}<delete>{}</delete>\n", escape(target))),
            Item::Archive { path, .. } if depth > 2 => bail!("{path}: format 1.1 has no archives inside archives"),
            Item::Archive { path, kind, create, items } => {
                let create = if *create { "True" } else { "False" };
                out.push_str(&format!(
                    "{pad}<archive:open path=\"{}\" createIfNotExist=\"{create}\" type=\"{kind}\">\n",
                    escape(path)
                ));
                write_old_items(out, items, depth + 1)?;
                out.push_str(&format!("{pad}</archive:open>\n"));
            }
            Item::Xml { path, .. } => bail!("{path}: format 1.1 cannot edit XML files"),
        }
    }
    Ok(())
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Text in a CDATA section (a `]]>` inside is split across two sections).
fn cdata(text: &str) -> String {
    format!("<![CDATA[{}]]>", text.replace("]]>", "]]]]><![CDATA[>"))
}

/// A GUID-like id for the package, different for every build.
fn package_id(name: &str) -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut words = [0u64; 2];
    for (i, w) in words.iter_mut().enumerate() {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write(name.as_bytes());
        h.write_usize(i);
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos());
        *w = h.finish();
    }
    let hex = format!("{:016X}{:016X}", words[0], words[1]);
    format!("{{{}-{}-{}-{}-{}}}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
}

#[cfg(test)]
mod tests;
