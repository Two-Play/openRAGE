//! Light values of a `.ytyp` or `.ymap` XML the game does not read.
//!
//! A light of a `CExtensionDefLightEffect` extension has its position twice. For a light
//! without a bone (`boneTag` 0) the game places it at `hash_30ECA388`: neither `posn` nor
//! the extension's `offsetPosition` moves it (seen in the game).

use std::fmt;
use std::path::Path;

use rage_core::game::Game;
use roxmltree::{Document, Node};

use crate::formats;

/// What two positions may differ by and still be the same, in metres.
const TOLERANCE: f64 = 0.001;

/// What the game does with a light, or the lights of an extension, other than the XML seems to say.
#[derive(Debug, Clone, PartialEq)]
pub struct LightWarning {
    /// The line of the light, or of the `offsetPosition`.
    pub line: u32,
    /// The name of the light extension.
    pub extension: String,
    pub what: Ignored,
}

/// The value the game does not go by.
#[derive(Debug, Clone, PartialEq)]
pub enum Ignored {
    /// `posn` of the light of this number (from 0), which the game places at `used`.
    Position { light: usize, used: [f64; 3] },
    /// `offsetPosition` of the extension.
    Offset,
}

impl fmt::Display for LightWarning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { line, extension: name, what } = self;
        match what {
            Ignored::Position { light, used: [x, y, z] } => write!(
                f,
                "line {line}: light {light} of `{name}`: the game places it at hash_30ECA388 ({x} {y} {z}), \
                 not at posn; give both the same value"
            ),
            Ignored::Offset => write!(
                f,
                "line {line}: light extension `{name}`: the game does not add offsetPosition to its lights; \
                 move them with hash_30ECA388"
            ),
        }
    }
}

/// Every light of `xml` that would not be where `posn` or `offsetPosition` say. Nothing for a document that is not
/// XML. Only for files of Red Dead Redemption 2.
pub fn light_warnings(xml: &str) -> Vec<LightWarning> {
    let Ok(document) = Document::parse(xml) else { return Vec::new() };
    let effects = document.descendants().filter(|n| n.attribute("type") == Some("CExtensionDefLightEffect"));
    effects.flat_map(effect_warnings).collect()
}

/// [`light_warnings`] of the XML in `file` that goes into the entry `vpath` of `game`.
pub fn of_file(game: Game, vpath: &str, file: &Path) -> Vec<LightWarning> {
    let is = |name: &str, extensions: &[&str]| extensions.contains(&formats::extension(name).as_str());
    let name = file.to_string_lossy();
    if game != Game::Rdr2 || !is(vpath, &["ymap", "ytyp"]) || !is(&name, &["xml"]) {
        return Vec::new();
    }
    std::fs::read_to_string(file).map(|xml| light_warnings(&xml)).unwrap_or_default()
}

fn effect_warnings(effect: Node) -> Vec<LightWarning> {
    let name = child(effect, "name").and_then(|n| n.text()).unwrap_or("").trim();
    let warning = |node: Node, what| LightWarning {
        line: effect.document().text_pos_at(node.range().start).row,
        extension: name.to_owned(),
        what,
    };
    let lights = child(effect, "instances").into_iter().flat_map(|i| i.children().filter(Node::is_element));
    let mut warnings: Vec<LightWarning> = lights
        .enumerate()
        .filter_map(|(light, node)| Some(warning(node, Ignored::Position { light, used: elsewhere(node)? })))
        .collect();
    if let Some(node) = child(effect, "offsetPosition")
        && position(node).is_some_and(|o| differ(o, [0.0; 3]))
    {
        warnings.push(warning(node, Ignored::Offset));
    }
    warnings
}

/// Where the game places a light without a bone whose two positions differ.
fn elsewhere(light: Node) -> Option<[f64; 3]> {
    if child(light, "boneTag")?.attribute("value")? != "0" {
        return None;
    }
    let written = position(child(light, "posn")?)?;
    let used = position(child(light, "hash_30ECA388")?)?;
    differ(written, used).then_some(used)
}

fn child<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    node.children().find(|c| c.has_tag_name(name))
}

/// A position written as `x y z` text or as the attributes `x`, `y` and `z`.
fn position(node: Node) -> Option<[f64; 3]> {
    let text = node.text().unwrap_or("").trim();
    let values: Vec<f64> = if text.is_empty() {
        ["x", "y", "z"].iter().filter_map(|a| node.attribute(*a)?.parse().ok()).collect()
    } else {
        text.split_whitespace().filter_map(|v| v.parse().ok()).collect()
    };
    values.try_into().ok()
}

fn differ(a: [f64; 3], b: [f64; 3]) -> bool {
    a.iter().zip(b).any(|(a, b)| (a - b).abs() > TOLERANCE)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn xml(offset: &str, bone: &str, posn: &str, used: &str) -> String {
        format!(
            "<CMapTypes><Item type=\"CExtensionDefLightEffect\"><name>lamp</name>\
             <offsetPosition {offset} /><instances><Item><posn>{posn}</posn><boneTag value=\"{bone}\" />\
             <hash_30ECA388 {used} /></Item></instances></Item></CMapTypes>"
        )
    }

    const ORIGIN: &str = "x=\"0\" y=\"0\" z=\"0\"";

    #[test]
    fn the_same_position_twice_is_fine() {
        let text = xml(ORIGIN, "0", "1.5 0 2.25", "x=\"1.5000001\" y=\"0\" z=\"2.25\"");
        assert!(light_warnings(&text).is_empty());
    }

    #[test]
    fn a_position_changed_in_posn_only_is_warned_about() {
        let warnings = light_warnings(&xml(ORIGIN, "0", "3 0 1", ORIGIN));
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].what, Ignored::Position { light: 0, used: [0.0; 3] });
        assert!(warnings[0].to_string().starts_with("line 1: light 0 of `lamp`"), "{warnings:?}");
    }

    #[test]
    fn a_light_on_a_bone_may_have_two_positions() {
        assert!(light_warnings(&xml(ORIGIN, "10054", "3 0 1", ORIGIN)).is_empty());
    }

    #[test]
    fn an_offset_of_the_extension_is_warned_about() {
        let warnings = light_warnings(&xml("x=\"5\" y=\"0\" z=\"0\"", "0", "0 0 0", ORIGIN));
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].to_string().contains("offsetPosition"), "{warnings:?}");
    }

    #[test]
    fn a_document_without_lights_or_no_document_gives_nothing() {
        assert!(light_warnings("<CMapData />").is_empty());
        assert!(light_warnings("not xml").is_empty());
    }

    #[test]
    fn only_a_map_xml_of_rdr2_is_looked_at() {
        let file = std::env::temp_dir().join(format!("openrage-lights-{}.ytyp.xml", std::process::id()));
        std::fs::write(&file, xml(ORIGIN, "0", "3 0 1", ORIGIN)).unwrap();
        let found = |game, entry| of_file(game, entry, &file).len();
        assert_eq!(found(Game::Rdr2, "a.rpf/lamp.ytyp"), 1);
        assert_eq!(found(Game::Rdr2, "a.rpf/lamp.ydr"), 0);
        assert_eq!(found(Game::Gta5(rage_core::game::Gta5Edition::Legacy), "a.rpf/lamp.ytyp"), 0);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(found(Game::Rdr2, "a.rpf/lamp.ytyp"), 0);
    }
}
