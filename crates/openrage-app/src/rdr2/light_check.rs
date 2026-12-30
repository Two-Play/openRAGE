//! Light values of a `.ytyp` or `.ymap` XML the game does not read.
//!
//! A light of a `CExtensionDefLightEffect` extension has its position twice. For a light
//! without a bone (`boneTag` 0) the game places it at `hash_30ECA388`: neither `posn` nor
//! the extension's `offsetPosition` moves it (seen in the game).

use roxmltree::{Document, Node};

/// What two positions may differ by and still be the same, in metres.
const TOLERANCE: f64 = 0.001;

/// One sentence for every light of `xml` that would not be where `posn` or
/// `offsetPosition` say. Nothing for a document that is not XML.
pub fn light_warnings(xml: &str) -> Vec<String> {
    let Ok(document) = Document::parse(xml) else { return Vec::new() };
    let effects = document.descendants().filter(|n| n.attribute("type") == Some("CExtensionDefLightEffect"));
    effects.flat_map(effect_warnings).collect()
}

fn effect_warnings(effect: Node) -> Vec<String> {
    let name = child(effect, "name").and_then(|n| n.text()).unwrap_or("").trim();
    let lights = child(effect, "instances").into_iter().flat_map(|i| i.children().filter(Node::is_element));
    let mut warnings: Vec<String> =
        lights.enumerate().filter_map(|(k, light)| position_warning(name, k, light)).collect();
    let offset = child(effect, "offsetPosition").and_then(position);
    if offset.is_some_and(|o| differ(o, [0.0; 3])) {
        warnings.push(format!(
            "light extension `{name}`: the game does not add offsetPosition to its lights; \
             move them with hash_30ECA388"
        ));
    }
    warnings
}

/// The warning for a light without a bone whose two positions differ.
fn position_warning(name: &str, index: usize, light: Node) -> Option<String> {
    if child(light, "boneTag")?.attribute("value")? != "0" {
        return None;
    }
    let written = position(child(light, "posn")?)?;
    let used = position(child(light, "hash_30ECA388")?)?;
    differ(written, used).then(|| {
        let [x, y, z] = used;
        format!(
            "light {index} of `{name}`: the game places it at hash_30ECA388 ({x} {y} {z}), \
             not at posn; give both the same value"
        )
    })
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
        assert!(warnings[0].starts_with("light 0 of `lamp`"), "{warnings:?}");
    }

    #[test]
    fn a_light_on_a_bone_may_have_two_positions() {
        assert!(light_warnings(&xml(ORIGIN, "10054", "3 0 1", ORIGIN)).is_empty());
    }

    #[test]
    fn an_offset_of_the_extension_is_warned_about() {
        let warnings = light_warnings(&xml("x=\"5\" y=\"0\" z=\"0\"", "0", "0 0 0", ORIGIN));
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("offsetPosition"), "{warnings:?}");
    }

    #[test]
    fn a_document_without_lights_or_no_document_gives_nothing() {
        assert!(light_warnings("<CMapData />").is_empty());
        assert!(light_warnings("not xml").is_empty());
    }
}
