//! Reading OpenIV packages (`.oiv`, formats 1.x and 2.x; see the OpenIV-PackageFormat
//! specification): a ZIP with `assembly.xml`, `content/` and an optional `icon.png`.
//!
//! A 2.x package is for one game and has one script. A 1.x package names the games it is for and has one or more
//! scripts for each ([`Content`]), which are alternatives: the user picks one ([`Package::choose`]).

use std::collections::HashMap;
use std::io::{Read, Seek};
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use rage_rpf::vfs;

use crate::batch::{Game, game_of};

/// A game packages are made for, by the names the format has for them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PackageGame {
    /// GTA V.
    #[default]
    Five,
    /// GTA IV.
    Iv,
    /// Episodes from Liberty City: in the Complete Edition the folders `TLAD` and `TBoGT` next to GTA IV.
    Eflc,
    /// Max Payne 3, which OpenRAGE does not open.
    Payne,
}

impl PackageGame {
    pub const ALL: [Self; 4] = [Self::Five, Self::Iv, Self::Eflc, Self::Payne];

    /// The name in `target=` and `gameID=`.
    pub fn id(self) -> &'static str {
        match self {
            Self::Five => "Five",
            Self::Iv => "IV",
            Self::Eflc => "EFLC",
            Self::Payne => "Payne",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|g| g.id().eq_ignore_ascii_case(id.trim()))
    }

    /// The name shown to the user.
    pub fn name(self) -> &'static str {
        match self {
            Self::Five => "GTA V",
            Self::Iv => "GTA IV",
            Self::Eflc => "Episodes from Liberty City",
            Self::Payne => "Max Payne 3",
        }
    }

    /// Whether packages for this game can be installed into the game in `game_dir`.
    pub fn is_in(self, game_dir: &Path) -> bool {
        match (self, game_of(game_dir)) {
            (Self::Five, Game::Gta5(_)) | (Self::Iv, Game::Gta4) => true,
            (Self::Eflc, Game::Gta4) => has_episodes(game_dir),
            _ => false,
        }
    }
}

/// The folders of the two episodes in the folder of GTA IV.
pub const EPISODE_FOLDERS: [&str; 2] = ["TLAD", "TBoGT"];

/// Whether the folder of GTA IV holds one of the episodes.
pub fn has_episodes(game_dir: &Path) -> bool {
    EPISODE_FOLDERS.iter().any(|d| vfs::find_case_insensitive(game_dir, d).is_some_and(|p| p.is_dir()))
}

/// A script of the package: what to do for one game. Several for the same game are alternatives.
#[derive(Debug, Clone, Default)]
pub struct Content {
    /// The game's name as the package writes it (`IV`); may be empty (2.x).
    pub game: String,
    /// The name of the choice and a line about it (1.x only).
    pub name: String,
    pub description: String,
    pub commands: Vec<Command>,
}

impl Content {
    /// Whether it can be installed into the game in `game_dir`. One that names no game may be for any.
    pub fn is_for(&self, game_dir: &Path) -> bool {
        self.game.trim().is_empty() || PackageGame::from_id(&self.game).is_some_and(|g| g.is_in(game_dir))
    }

    /// The name of the game it is for.
    pub fn game_name(&self) -> &str {
        PackageGame::from_id(&self.game).map_or(self.game.as_str(), |game| game.name())
    }

    /// The choice as `EFLC: Install`, as the games of a package tend to use the same names.
    pub fn label(&self) -> String {
        match (self.game.is_empty(), self.name.is_empty()) {
            (true, _) => self.name.clone(),
            (_, true) => self.game.clone(),
            _ => format!("{}: {}", self.game, self.name),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Metadata {
    pub name: String,
    /// `major.minor` plus optional tag, e.g. `1.2 Beta`.
    pub version: String,
    pub author: String,
    pub web: String,
    pub description: String,
    pub large_description: String,
    pub licence: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Condition {
    Equal,
    StartWith,
    Mask,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextCmd {
    /// Append a line.
    Add(String),
    Insert {
        before: bool,
        line: String,
        condition: Condition,
        text: String,
    },
    Replace {
        line: String,
        condition: Condition,
        text: String,
    },
    Delete {
        line: String,
        condition: Condition,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Append {
    First,
    Last,
    Before,
    After,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XmlCmd {
    /// Insert `content` (raw XML) relative to the selected node.
    Add {
        xpath: String,
        append: Append,
        content: String,
    },
    Replace {
        xpath: String,
        content: String,
    },
    Remove {
        xpath: String,
    },
}

/// One command of the content script. Paths are as written in the package
/// (backslashes allowed), relative to the game folder or the enclosing archive.
#[derive(Debug, Clone)]
pub enum Command {
    Add {
        source: String,
        target: String,
    },
    Delete {
        target: String,
    },
    Archive {
        path: String,
        create: bool,
        kind: String,
        commands: Vec<Command>,
    },
    Text {
        path: String,
        create: bool,
        commands: Vec<TextCmd>,
    },
    Xml {
        path: String,
        commands: Vec<XmlCmd>,
    },
    /// Edits of a binary PSO metadata file (`<pso>`): converted to XML, edited
    /// with the same commands as `<xml>`, and written back as PSO.
    Pso {
        path: String,
        commands: Vec<XmlCmd>,
    },
    /// Archive rebuild to reclaim space; optional, skipped.
    Defragment {
        archive: String,
    },
}

/// Cheap to clone: the files are shared.
#[derive(Clone)]
pub struct Package {
    pub format_version: String,
    pub id: String,
    /// The games it is for, as the package names them (`Five`; 1.x: `IV, EFLC`).
    pub target: String,
    pub metadata: Metadata,
    pub icon: Option<Vec<u8>>,
    /// Never empty.
    pub contents: Vec<Content>,
    /// The content to install, once it is chosen.
    chosen: Option<usize>,
    /// The files, keyed by lowercase path (with `/`): relative to `content/` in format 2.x, to the package in 1.x,
    /// as the scripts name them.
    files: Arc<HashMap<String, Vec<u8>>>,
}

/// Most files in a package.
const MAX_FILES: usize = 200_000;
/// Most bytes all files of a package may take once unpacked (the package is
/// held in memory while it is checked and installed).
const MAX_UNPACKED: u64 = 8 << 30;
/// Most bytes reserved for one file before reading it.
const PREALLOCATE: u64 = 64 << 20;

impl Package {
    pub fn open(path: &Path) -> Result<Self> {
        let f = std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
        Self::read(f)
    }

    pub fn read<R: Read + Seek>(reader: R) -> Result<Self> {
        let mut zip = zip::ZipArchive::new(reader).context("not a valid .oiv (ZIP) package")?;
        let mut files = HashMap::new();
        let mut assembly = None;
        let mut icon = None;
        if zip.len() > MAX_FILES {
            bail!("the package has more than {MAX_FILES} files");
        }
        let mut total = 0u64;
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i)?;
            if entry.is_dir() {
                continue;
            }
            let name = entry.name()?.replace('\\', "/");
            // The declared size cannot be trusted (ZIP bombs): never reserve
            // more than a little up front, and read at most what is left.
            let left = MAX_UNPACKED - total;
            let mut data = Vec::with_capacity(entry.size().min(PREALLOCATE) as usize);
            (&mut entry)
                .take(left + 1)
                .read_to_end(&mut data)
                .with_context(|| format!("reading {name} from the package"))?;
            total += data.len() as u64;
            if total > MAX_UNPACKED {
                bail!("the package unpacks to more than {} GB", MAX_UNPACKED >> 30);
            }
            let lower = name.to_ascii_lowercase();
            if lower == "assembly.xml" {
                assembly = Some(data);
            } else if lower == "icon.png" {
                icon = Some(data);
            } else {
                files.insert(lower, data);
            }
        }
        let assembly = assembly.context("package has no assembly.xml")?;
        let text =
            String::from_utf8_lossy(assembly.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&assembly)).into_owned();
        let mut pkg = parse_assembly(&text)?;
        pkg.icon = icon;
        if !is_old_format(&pkg.format_version) {
            files = files
                .into_iter()
                .filter_map(|(name, data)| Some((name.strip_prefix("content/")?.to_owned(), data)))
                .collect();
        }
        pkg.files = Arc::new(files);
        Ok(pkg)
    }

    /// A content file by its `source` attribute.
    pub fn file(&self, source: &str) -> Option<&[u8]> {
        self.files.get(&source.replace('\\', "/").trim_start_matches('/').to_ascii_lowercase()).map(Vec::as_slice)
    }

    /// The contents (by index) that can be installed into the game in `game_dir`.
    pub fn choices(&self, game_dir: &Path) -> Vec<usize> {
        (0..self.contents.len()).filter(|&i| self.contents[i].is_for(game_dir)).collect()
    }

    /// Chooses the content to install.
    pub fn choose(&mut self, index: usize) -> Result<()> {
        if index >= self.contents.len() {
            bail!("the package has no content {}", index + 1);
        }
        self.chosen = Some(index);
        Ok(())
    }

    /// Chooses the content for `game_dir` if there is only one, and none was chosen.
    pub fn choose_only(&mut self, game_dir: &Path) {
        if self.chosen.is_none()
            && let [only] = self.choices(game_dir)[..]
        {
            self.chosen = Some(only);
        }
    }

    /// The content that was chosen, or the only one there is.
    pub fn chosen(&self) -> Option<&Content> {
        match (self.chosen, &self.contents[..]) {
            (Some(i), _) => self.contents.get(i),
            (None, [only]) => Some(only),
            _ => None,
        }
    }
}

/// Whether a package has the format before 2.0, which differs in more than the names of its commands.
fn is_old_format(version: &str) -> bool {
    version.starts_with("1.") || version == "1"
}

/// The namespace prefixes the commands of format 1.x use, which its packages never declare.
const OLD_PREFIXES: [&str; 2] = ["archive", "text"];

/// `text` (an `assembly.xml`) with the prefixes of 1.x commands declared at its root, as XML needs them to be.
fn declare_prefixes(text: &str) -> String {
    let Some(at) = text.to_ascii_lowercase().find("<package").map(|at| at + "<package".len()) else {
        return text.to_owned();
    };
    let missing = OLD_PREFIXES.iter().filter(|p| !text.contains(&format!("xmlns:{p}=")));
    let declared: String = missing.map(|p| format!(" xmlns:{p}=\"openiv:{p}\"")).collect();
    format!("{}{declared}{}", &text[..at], &text[at..])
}

/// An element's name as it is written, with its prefix, in lower case (`archive:open`).
fn written_name(source: &str, node: roxmltree::Node<'_, '_>) -> String {
    let rest = &source[node.range().start + 1..];
    let end = rest.find(|c: char| c.is_whitespace() || c == '/' || c == '>').unwrap_or(rest.len());
    rest[..end].to_ascii_lowercase()
}

fn child<'a>(node: roxmltree::Node<'a, 'a>, name: &str) -> Option<roxmltree::Node<'a, 'a>> {
    node.children().find(|c| c.is_element() && c.tag_name().name().eq_ignore_ascii_case(name))
}

fn text_of(node: Option<roxmltree::Node<'_, '_>>) -> String {
    node.map(|n| n.descendants().filter(|d| d.is_text()).filter_map(|d| d.text()).collect::<String>())
        .unwrap_or_default()
        .trim()
        .to_owned()
}

fn attr(node: roxmltree::Node<'_, '_>, name: &str) -> Option<String> {
    node.attributes().find(|a| a.name().eq_ignore_ascii_case(name)).map(|a| a.value().to_owned())
}

fn flag(node: roxmltree::Node<'_, '_>, name: &str) -> bool {
    attr(node, name).is_some_and(|v| v.eq_ignore_ascii_case("true"))
}

fn condition(node: roxmltree::Node<'_, '_>) -> Result<Condition> {
    Ok(match attr(node, "condition").unwrap_or_else(|| "Equal".into()).to_ascii_lowercase().as_str() {
        "equal" => Condition::Equal,
        "startwith" | "startswith" => Condition::StartWith,
        "mask" => Condition::Mask,
        other => bail!("unknown text condition \"{other}\""),
    })
}

/// The raw XML inside a command node (e.g. `<Item>…</Item>` of an `<add>`), dedented.
fn inner_xml(source: &str, node: roxmltree::Node<'_, '_>) -> String {
    let children: Vec<_> = node.children().collect();
    let (Some(first), Some(last)) = (children.first(), children.last()) else { return String::new() };
    let raw = &source[first.range().start..last.range().end];
    let lines: Vec<&str> = raw.trim().lines().collect();
    let indent = lines
        .iter()
        .skip(1)
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.len() - l.trim_start().len())
        .min()
        .unwrap_or(0);
    lines
        .iter()
        .enumerate()
        .map(|(i, l)| if i == 0 { l.trim_start() } else { l.get(indent..).unwrap_or_else(|| l.trim_start()) })
        .collect::<Vec<_>>()
        .join("\n")
}

fn parse_commands(source: &str, node: roxmltree::Node<'_, '_>) -> Result<Vec<Command>> {
    let mut out = Vec::new();
    for c in node.children().filter(|c| c.is_element()) {
        let tag = written_name(source, c);
        out.push(parse_command(source, c, &tag)?);
    }
    Ok(out)
}

fn parse_command(source: &str, c: roxmltree::Node<'_, '_>, tag: &str) -> Result<Command> {
    match tag {
        // The specification has both names for the same thing in 1.x.
        "add" | "replace" => add_command(c, tag),
        "delete" => Ok(Command::Delete { target: text_of(Some(c)) }),
        "archive" | "archive:open" => archive_command(source, c),
        "text" | "text:open" => text_block(c),
        "xml" | "pso" => xml_block(source, c, tag),
        "archive:rebuild" => Ok(Command::Defragment { archive: attr(c, "path").unwrap_or_default() }),
        "defragmentation" => Ok(Command::Defragment { archive: attr(c, "archive").unwrap_or_default() }),
        other => bail!("unknown package command <{other}>"),
    }
}

fn add_command(c: roxmltree::Node<'_, '_>, tag: &str) -> Result<Command> {
    let source = attr(c, "source").with_context(|| format!("<{tag}> without source"))?;
    Ok(Command::Add { source, target: text_of(Some(c)) })
}

/// An `<xml>` or `<pso>` command: its path and edits.
fn xml_block(source: &str, c: roxmltree::Node<'_, '_>, tag: &str) -> Result<Command> {
    let path = attr(c, "path").with_context(|| format!("<{tag}> without path"))?;
    let commands = xml_commands(source, c)?;
    Ok(if tag == "xml" { Command::Xml { path, commands } } else { Command::Pso { path, commands } })
}

fn archive_command(source: &str, c: roxmltree::Node<'_, '_>) -> Result<Command> {
    Ok(Command::Archive {
        path: attr(c, "path").context("<archive> without path")?,
        create: flag(c, "createIfNotExist"),
        kind: attr(c, "type").unwrap_or_else(|| "RPF7".into()),
        commands: parse_commands(source, c)?,
    })
}

fn text_block(c: roxmltree::Node<'_, '_>) -> Result<Command> {
    let mut commands = Vec::new();
    for t in c.children().filter(|t| t.is_element()) {
        commands.push(text_command(t)?);
    }
    Ok(Command::Text {
        path: attr(c, "path").context("<text> without path")?,
        create: flag(c, "createIfNotExist"),
        commands,
    })
}

/// One edit inside a `<text>` command.
fn text_command(t: roxmltree::Node<'_, '_>) -> Result<TextCmd> {
    let value = text_of(Some(t));
    Ok(match t.tag_name().name().to_ascii_lowercase().as_str() {
        "add" => TextCmd::Add(value),
        "insert" => TextCmd::Insert {
            before: attr(t, "where").is_some_and(|w| w.eq_ignore_ascii_case("before")),
            line: attr(t, "line").unwrap_or_default(),
            condition: condition(t)?,
            text: value,
        },
        "replace" => {
            TextCmd::Replace { line: attr(t, "line").unwrap_or_default(), condition: condition(t)?, text: value }
        }
        "delete" => TextCmd::Delete { line: value, condition: condition(t)? },
        other => bail!("unknown text command <{other}>"),
    })
}

/// The XML edits inside an `<xml>` or `<pso>` command.
fn xml_commands(source: &str, c: roxmltree::Node<'_, '_>) -> Result<Vec<XmlCmd>> {
    let mut commands = Vec::new();
    for x in c.children().filter(|x| x.is_element()) {
        let xpath = attr(x, "xpath").context("XML command without xpath")?;
        commands.push(match x.tag_name().name().to_ascii_lowercase().as_str() {
            "add" => XmlCmd::Add {
                append: match attr(x, "append").unwrap_or_else(|| "Last".into()).to_ascii_lowercase().as_str() {
                    "first" => Append::First,
                    "before" => Append::Before,
                    "after" => Append::After,
                    _ => Append::Last,
                },
                content: inner_xml(source, x),
                xpath,
            },
            "replace" => XmlCmd::Replace { content: inner_xml(source, x), xpath },
            "remove" => XmlCmd::Remove { xpath },
            other => bail!("unknown XML command <{other}>"),
        });
    }
    Ok(commands)
}

fn parse_assembly(text: &str) -> Result<Package> {
    let declared = declare_prefixes(text);
    let text = declared.as_str();
    let doc = roxmltree::Document::parse(text).context("assembly.xml is not valid XML")?;
    let root = doc.root_element();
    if !root.tag_name().name().eq_ignore_ascii_case("package") {
        bail!("assembly.xml has no <package> root");
    }
    let format_version = attr(root, "version").unwrap_or_default();
    let old = is_old_format(&format_version);
    if !old && !format_version.starts_with('2') {
        bail!("package format {format_version} is not supported (only 1.x and 2.x)");
    }
    let meta = child(root, "metadata").context("assembly.xml has no <metadata>")?;
    let (target, contents) = if old {
        (old_target(meta), old_contents(text, root)?)
    } else {
        let game = attr(root, "target").unwrap_or_default();
        let content = child(root, "content").context("assembly.xml has no <content>")?;
        let content = Content { game: game.clone(), commands: parse_commands(text, content)?, ..Content::default() };
        (game, vec![content])
    };
    Ok(Package {
        format_version,
        id: attr(root, "id").unwrap_or_default(),
        target,
        metadata: parse_metadata(meta),
        icon: None,
        contents,
        chosen: None,
        files: Arc::default(),
    })
}

fn parse_metadata(meta: roxmltree::Node<'_, '_>) -> Metadata {
    let version = child(meta, "version").map(|v| {
        let mut s = format!("{}.{}", text_of(child(v, "major")), text_of(child(v, "minor")));
        let tag = text_of(child(v, "tag"));
        if !tag.is_empty() {
            s.push(' ');
            s.push_str(&tag);
        }
        s
    });
    let author = child(meta, "author");
    let large = child(meta, "largeDescription");
    // In 1.x the author is a text, and a page about the mod is linked below the long description.
    let (author, web) = match author.and_then(|a| child(a, "displayName")) {
        Some(name) => (text_of(Some(name)), text_of(author.and_then(|a| child(a, "web")))),
        None => (text_of(author), large.and_then(|l| attr(l, "link")).unwrap_or_default()),
    };
    Metadata {
        name: text_of(child(meta, "name")),
        version: version.unwrap_or_default(),
        author,
        web,
        description: text_of(child(meta, "description")),
        large_description: text_of(large),
        licence: text_of(child(meta, "licence")),
    }
}

/// The games a 1.x package says it is for.
fn old_target(meta: roxmltree::Node<'_, '_>) -> String {
    let games = child(meta, "target").into_iter().flat_map(|t| t.children().filter(|g| g.is_element()));
    games.map(|g| text_of(Some(g))).collect::<Vec<_>>().join(", ")
}

/// The scripts of a 1.x package, each for one game.
fn old_contents(text: &str, root: roxmltree::Node<'_, '_>) -> Result<Vec<Content>> {
    let mut out = Vec::new();
    for c in root.children().filter(|c| c.is_element() && c.tag_name().name().eq_ignore_ascii_case("content")) {
        out.push(Content {
            game: attr(c, "gameID").unwrap_or_default().trim().to_owned(),
            name: attr(c, "name").unwrap_or_default().trim().to_owned(),
            description: attr(c, "description").unwrap_or_default().trim().to_owned(),
            commands: parse_commands(text, c)?,
        });
    }
    if out.is_empty() {
        bail!("assembly.xml has no <content>");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ASSEMBLY: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<package version="2.2" id="{X}" target="Five">
  <metadata>
    <name>Test</name>
    <version><major>1</major><minor>2</minor><tag>Beta</tag></version>
    <author><displayName>Me</displayName></author>
    <description><![CDATA[Hello.]]></description>
  </metadata>
  <colors/>
  <content>
    <add source="a.asi">a.asi</add>
    <archive path="update\update.rpf" createIfNotExist="False" type="RPF7">
      <add source="water.xml">data\water.xml</add>
      <archive path="x64\inner.rpf" createIfNotExist="True" type="RPF7">
        <delete>old.txt</delete>
      </archive>
      <text path="t.txt" createIfNotExist="True">
        <insert where="Before" line="Line 1" condition="Equal">first</insert>
        <delete condition="Mask">#*</delete>
      </text>
      <xml path="common\data\dlclist.xml">
        <add xpath="/SMandatoryPacksData/Paths" append="First">
          <Item>dlcpacks:\x\</Item>
        </add>
        <remove xpath="/A/B[2]"/>
      </xml>
    </archive>
    <defragmentation archive="update\update.rpf"/>
  </content>
</package>"#;

    #[test]
    fn parses_assembly() {
        let p = parse_assembly(ASSEMBLY).unwrap();
        assert_eq!(p.metadata.name, "Test");
        assert_eq!(p.metadata.version, "1.2 Beta");
        assert_eq!(p.metadata.description, "Hello.");
        let commands = &p.contents[0].commands;
        assert_eq!(commands.len(), 3);
        let Command::Archive { path, commands, .. } = &commands[1] else { panic!() };
        assert_eq!(path, "update\\update.rpf");
        assert!(matches!(&commands[1], Command::Archive { create: true, .. }));
        let Command::Xml { commands: xml, .. } = &commands[3] else { panic!() };
        assert_eq!(
            xml[0],
            XmlCmd::Add {
                xpath: "/SMandatoryPacksData/Paths".into(),
                append: Append::First,
                content: "<Item>dlcpacks:\\x\\</Item>".into()
            }
        );
        let Command::Text { commands: text, create: true, .. } = &commands[2] else { panic!() };
        assert_eq!(text[1], TextCmd::Delete { line: "#*".into(), condition: Condition::Mask });
    }

    #[test]
    fn parses_pso_edits() {
        let pso = ASSEMBLY.replace(
            "<defragmentation archive=\"update\\update.rpf\"/>",
            r#"<pso path="x64\data\carcols.ymt"><remove xpath="/CVehicleModColors/kits/Item[1]"/></pso>"#,
        );
        let p = parse_assembly(&pso).unwrap();
        let found = &p.contents[0].commands[2];
        let Command::Pso { path, commands } = found else { panic!("{found:?}") };
        assert_eq!(path, "x64\\data\\carcols.ymt");
        assert_eq!(commands, &[XmlCmd::Remove { xpath: "/CVehicleModColors/kits/Item[1]".into() }]);
        assert!(
            parse_assembly(&ASSEMBLY.replace("<defragmentation archive=\"update\\update.rpf\"/>", "<pso/>")).is_err()
        );
    }
}

#[cfg(test)]
mod more_tests;
