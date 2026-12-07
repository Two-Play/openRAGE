//! GTA V's inland waters: lakes, rivers and pools above the sea, which the
//! game draws from the rectangles of `water.xml` rather than from models.

use std::path::Path;
use std::sync::Arc;

use rage_crypto::GtaVKeys;
use rage_formats::model::drawable::{Drawable, Mesh, Shader};
use rage_rpf::vfs::Node;

use crate::models::LoadedModel;

/// Where the game keeps its waters (the update's copy wins).
const WATER: [&str; 2] =
    ["update/update.rpf/common/data/levels/gta5/water.xml", "common.rpf/data/levels/gta5/water.xml"];

/// A rectangle of water: west, south, east, north, and its height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lake {
    pub area: [f32; 4],
    pub height: f32,
}

/// How far above the sea a water must lie to be drawn on its own (the sea is drawn at 0).
const ABOVE_SEA: f32 = 0.5;

/// The visible waters of `water.xml` that lie above the sea.
pub fn parse(xml: &str) -> Vec<Lake> {
    let Ok(doc) = roxmltree::Document::parse(xml) else { return Vec::new() };
    let Some(quads) = doc.descendants().find(|n| n.has_tag_name("WaterQuads")) else { return Vec::new() };
    let value = |item: roxmltree::Node, name: &str| {
        item.children().find(|c| c.has_tag_name(name)).and_then(|c| c.attribute("value")).map(str::to_owned)
    };
    let number = |item, name| value(item, name).and_then(|v| v.parse::<f32>().ok());
    quads
        .children()
        .filter(|c| c.has_tag_name("Item"))
        .filter(|item| value(*item, "IsInvisible").as_deref() != Some("true"))
        .filter_map(|item| {
            let area = [number(item, "minX")?, number(item, "minY")?, number(item, "maxX")?, number(item, "maxY")?];
            Some(Lake { area, height: number(item, "z")? })
        })
        .filter(|l| l.height > ABOVE_SEA && l.area[0] < l.area[2] && l.area[1] < l.area[3])
        .collect()
}

/// The game's inland waters, if it has a `water.xml` (GTA V).
pub fn read(game_dir: &Path, keys: Option<Arc<GtaVKeys>>) -> Vec<Lake> {
    WATER
        .iter()
        .find_map(|vpath| {
            let (Node::ArchiveFile(rpf, id), _) = rage_mods::resolve(game_dir, vpath, keys.clone()).ok()? else {
                return None;
            };
            String::from_utf8(rpf.read(id).ok()?).ok()
        })
        .map(|xml| parse(&xml))
        .unwrap_or_default()
}

/// The waters as one model without textures: each a flat rectangle facing up.
pub fn model(lakes: &[Lake]) -> Option<LoadedModel> {
    if lakes.is_empty() {
        return None;
    }
    let mut mesh = Mesh::default();
    for l in lakes {
        let [w, s, e, n] = l.area;
        let first = mesh.positions.len() as u32;
        mesh.positions.extend([[w, s, l.height], [e, s, l.height], [e, n, l.height], [w, n, l.height]]);
        mesh.indices.extend([0, 1, 2, 0, 2, 3].map(|k| first + k));
    }
    let count = mesh.positions.len();
    mesh.normals = vec![[0.0, 0.0, 1.0]; count];
    mesh.uvs = vec![[0.0, 0.0]; count];
    mesh.colors = vec![[1.0; 4]; count];
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in &mesh.positions {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let drawable = Drawable {
        name: NAME.to_owned(),
        meshes: vec![mesh],
        shaders: vec![Shader::default()],
        bounds_min: lo,
        bounds_max: hi,
        ..Drawable::default()
    };
    Some(LoadedModel::from_drawables(vec![(NAME.to_owned(), drawable)]))
}

/// What the model of the waters is called: a scene draws a model of this name without textures as water.
pub const NAME: &str = "inland water";

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<?xml version="1.0" encoding = "UTF-8"?>
<WaterData>
  <WaterQuads>
    <Item><minX value="-10" /><maxX value="10" /><minY value="0" /><maxY value="4" /><IsInvisible value="false" /><z value="0.0" /></Item>
    <Item><minX value="104" /><maxX value="332" /><minY value="3788" /><maxY value="4376" /><IsInvisible value="false" /><z value="30.0" /></Item>
    <Item><minX value="0" /><maxX value="8" /><minY value="0" /><maxY value="8" /><IsInvisible value="true" /><z value="50.0" /></Item>
  </WaterQuads>
  <CalmingQuads>
    <Item><minX value="0" /><maxX value="8" /><minY value="0" /><maxY value="8" /><z value="70.0" /></Item>
  </CalmingQuads>
</WaterData>"#;

    #[test]
    fn only_the_visible_waters_above_the_sea_are_lakes() {
        assert_eq!(parse(XML), [Lake { area: [104.0, 3788.0, 332.0, 4376.0], height: 30.0 }]);
        assert!(parse("not xml").is_empty());
    }

    #[test]
    fn the_lakes_become_one_flat_untextured_model_named_as_water() {
        let model = model(&parse(XML)).unwrap();
        let (name, d) = &model.drawables[0];
        assert!(name.contains("water"));
        assert_eq!(d.meshes[0].positions.len(), 4);
        assert_eq!(d.meshes[0].indices, [0, 1, 2, 0, 2, 3]);
        assert!(d.meshes[0].positions.iter().all(|p| p[2] == 30.0));
        assert_eq!((d.bounds_min, d.bounds_max), ([104.0, 3788.0, 30.0], [332.0, 4376.0, 30.0]));
        assert!(model.materials.iter().all(|m| !m.textured));
        assert!(super::model(&[]).is_none());
    }
}
