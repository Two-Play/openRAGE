//! The shader presets (`.sps`) of a game.

use super::*;

/// Where GTA IV and its episodes keep them, loose.
const GTA4: [&str; 3] = ["common/shaders/db", "TLAD/common/shaders/db", "TBoGT/common/shaders/db"];
/// Where GTA V keeps them; what a later folder has counts.
const GTA5: [&str; 3] =
    ["common.rpf/shaders/db", "update/update.rpf/common/shaders/db", "update/update2.rpf/common/shaders/db"];

/// A preset: a shader and when it is drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preset {
    pub name: String,
    pub shader: String,
    pub bucket: u8,
}

/// The presets of a game, by name.
#[derive(Debug, Clone, Default)]
pub struct Presets(Vec<Preset>);

impl Preset {
    /// Reads `shader NAME` and `__rage_drawbucket { int N }` of the file; without the latter it is drawn first.
    pub(super) fn parse(name: &str, text: &str) -> Option<Self> {
        let mut words = text.split_whitespace();
        words.find(|w| *w == "shader")?;
        let shader = words.next()?.to_owned();
        let bucket = text.split_once("__rage_drawbucket").and_then(|(_, rest)| {
            let mut words = rest.split_once('{')?.1.split_whitespace();
            (words.next()? == "int").then(|| words.next()?.trim_end_matches('}').parse().ok())?
        });
        Some(Self { name: name.to_owned(), shader, bucket: bucket.unwrap_or(0) })
    }
}

impl Presets {
    /// Those of the game in `game_dir` for models with `layout`: none for the games whose models do not name one.
    pub fn of_game(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, layout: Layout) -> Self {
        let folders = match layout {
            Layout::Gta4 => GTA4,
            Layout::Legacy => GTA5,
            Layout::Enhanced | Layout::Rdr2 | Layout::Gta6 => return Self::default(),
        };
        let mut out = Self::default();
        for folder in folders {
            // Not every version of a game has all of them.
            let Ok((node, _)) = rage_mods::resolve(game_dir, folder, keys.clone()) else { continue };
            for (name, text) in files(node) {
                if let Some(preset) = Preset::parse(&name, &text) {
                    out.add(preset);
                }
            }
        }
        out.0.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    pub(super) fn add(&mut self, preset: Preset) {
        self.0.retain(|p| !p.name.eq_ignore_ascii_case(&preset.name));
        self.0.push(preset);
    }

    fn get(&self, name: &str) -> Option<&Preset> {
        let name = name.strip_suffix(".sps").unwrap_or(name);
        self.0.iter().find(|p| p.name.eq_ignore_ascii_case(name))
    }

    /// The shader of the material: that of its preset, as few models name it otherwise.
    fn shader<'a>(&'a self, material: &'a Material) -> &'a str {
        let preset = material.preset.as_deref().and_then(|p| self.get(p));
        preset.map_or(&material.shader, |p| &p.shader)
    }

    /// The presets the material can have.
    pub fn of(&self, material: &Material) -> Vec<&Preset> {
        if material.preset.is_none() {
            return Vec::new();
        }
        let shader = self.shader(material);
        self.0.iter().filter(|p| p.shader.eq_ignore_ascii_case(shader)).collect()
    }

    /// The preset `name`, if the material can have it.
    pub fn fitting(&self, material: &Material, name: &str) -> Result<&Preset> {
        ensure!(
            material.preset.is_some(),
            "the models of this game do not keep a preset, only when they are drawn: change the draw bucket"
        );
        ensure!(!self.0.is_empty(), "the presets of the game are needed for this, and were not found");
        let preset = self.get(name).with_context(|| format!("the game has no preset {name}"))?;
        let shader = self.shader(material);
        let others = || self.of(material).iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ");
        ensure!(
            preset.shader.eq_ignore_ascii_case(shader),
            "{name} is a preset of the shader {}, the material's is {shader}, which has other parameters. It can have: {}",
            preset.shader,
            others()
        );
        Ok(preset)
    }
}

/// The `.sps` files of a folder: name without the extension, content.
fn files(node: Node) -> Vec<(String, String)> {
    let stem = |name: &str| {
        let (stem, ext) = name.rsplit_once('.')?;
        ext.eq_ignore_ascii_case("sps").then(|| stem.to_ascii_lowercase())
    };
    let text = |bytes: Vec<u8>| String::from_utf8_lossy(&bytes).into_owned();
    match node {
        Node::Dir(dir) => std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| Some((stem(&e.file_name().to_string_lossy())?, text(std::fs::read(e.path()).ok()?))))
            .collect(),
        Node::ArchiveDir(rpf, dir) => {
            rpf.children(dir).filter_map(|id| Some((stem(&rpf.entry(id).name)?, text(rpf.read(id).ok()?)))).collect()
        }
        _ => Vec::new(),
    }
}
