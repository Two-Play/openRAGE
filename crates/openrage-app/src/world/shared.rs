//! Textures that many texture dictionaries share: a dictionary names the one
//! above it (GTA V: `gtxd.ymt`, `gtxd.meta`), which holds what it lacks.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
use rage_crypto::GtaVKeys;
use rage_formats::ytd::TextureDictionary;
use rage_rpf::vfs::Node;

use super::{child, parse_doc, text};
use crate::models::LoadedModel;

/// How many dictionaries above one another are followed at most.
const DEEPEST: usize = 8;

/// A metadata file as XML: converted, or as it is when it is XML already.
pub(super) fn as_xml(data: &[u8]) -> Result<String> {
    if data.trim_ascii_start().starts_with(b"<") {
        return Ok(String::from_utf8_lossy(data).into_owned());
    }
    Ok(crate::metadata::from_bytes(data)?.text)
}

/// The dictionaries a file of relationships (as XML) names, each with the one above it.
pub(super) fn parents(xml: &str) -> Vec<(String, String)> {
    let Some(doc) = parse_doc(xml) else { return Vec::new() };
    let Some(list) = child(doc.root_element(), "txdRelationships") else { return Vec::new() };
    list.children().filter_map(|item| Some((text(item, "child")?, text(item, "parent")?))).collect()
}

/// The dictionary at this path of the game.
pub(super) fn read(game_dir: &Path, keys: Option<Arc<GtaVKeys>>, tpath: &str) -> Option<TextureDictionary> {
    let (Node::ArchiveFile(rpf, id), _) = rage_mods::resolve(game_dir, tpath, keys).ok()? else { return None };
    rage_formats::ytd::parse(&rpf.read_resource(id).ok()?).ok()
}

/// Gives `model` its `own` dictionary and, while it still lacks textures, the ones above it.
pub(super) fn add_textures(
    model: &mut LoadedModel,
    own: Option<&str>,
    parents: &HashMap<String, String>,
    read: &dyn Fn(&str) -> Option<TextureDictionary>,
) {
    let mut next = own;
    for depth in 0..DEEPEST {
        let Some(txd) = next else { return };
        if depth > 0 && !model.lacks_textures() {
            return;
        }
        if let Some(dict) = read(txd) {
            model.add_textures(format!("{txd}.ytd"), dict);
        }
        next = parents.get(txd).map(String::as_str);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relationships_name_the_dictionary_above_in_lowercase() {
        let xml = "<CMapParentTxds><txdRelationships>\
            <item><parent>GlobalRoads</parent><child>dt1_rd1</child></item>\
            <item><parent>x</parent></item></txdRelationships></CMapParentTxds>";
        assert_eq!(parents(xml), [("dt1_rd1".to_owned(), "globalroads".to_owned())]);
        assert!(parents("<other/>").is_empty() && parents("no xml").is_empty());
    }

    #[test]
    fn xml_stays_as_it_is() {
        assert_eq!(as_xml(b"  <a/>").unwrap(), "  <a/>");
    }

    #[test]
    fn a_model_that_lacks_nothing_does_not_read_the_dictionaries_above() {
        let mut model = LoadedModel::from_drawables(Vec::new());
        let parents = HashMap::from([("a".to_owned(), "b".to_owned()), ("b".to_owned(), "a".to_owned())]);
        let asked = std::cell::RefCell::new(Vec::new());
        let read = |txd: &str| {
            asked.borrow_mut().push(txd.to_owned());
            None
        };
        add_textures(&mut model, Some("a"), &parents, &read);
        assert_eq!(*asked.borrow(), ["a"]);
    }
}
