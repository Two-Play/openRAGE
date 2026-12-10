//! The kinds of objects (`.#typ` files): from how far each is seen, and the
//! model of those whose model has another name.

use std::collections::HashMap;

use super::{between, name_hash, value};

/// What is kept of the kinds.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Types {
    pub far: HashMap<u32, f32>,
    pub assets: HashMap<u32, u32>,
}

impl Types {
    pub fn extend(&mut self, other: Types) {
        self.far.extend(other.far);
        self.assets.extend(other.assets);
    }
}

/// The kinds a file lists. Only their own fields count, one step in from the
/// item: a kind with rooms has objects of its own further in.
pub(super) fn read_types(xml: &str) -> Types {
    let mut types = Types::default();
    let (mut inside, mut item) = (false, Item::default());
    for line in xml.lines() {
        match line {
            " <archetypes>" => inside = true,
            " </archetypes>" => inside = false,
            _ if starts_or_ends_item(line) => item = Item::default(),
            _ => {}
        }
        if let Some(field) = line.strip_prefix("   <").filter(|_| inside) {
            item.read(field, line, &mut types);
        }
    }
    types
}

/// Whether an item of the list starts or ends on this line.
fn starts_or_ends_item(line: &str) -> bool {
    matches!(line, "  <Item>" | "  </Item>") || line.starts_with("  <Item ")
}

/// What is known of the kind being read.
#[derive(Default)]
struct Item {
    far: f32,
    name: Option<u32>,
}

impl Item {
    /// Takes one of the kind's own fields; the name of its model ends it.
    fn read(&mut self, field: &str, line: &str, types: &mut Types) {
        if field.starts_with("lodDist ") {
            self.far = value(line.trim()).unwrap_or(0.0);
        } else if let Some(text) = between(field, "name>", "<") {
            self.name = Some(name_hash(text));
        } else if let (Some(text), Some(name)) = (between(field, "assetName>", "<"), self.name) {
            self.keep(name, text, types);
        }
    }

    fn keep(&self, name: u32, asset: &str, types: &mut Types) {
        if self.far > 0.0 {
            types.far.insert(name, self.far);
        }
        let hash = name_hash(asset);
        if hash != name && !asset.is_empty() {
            types.assets.insert(name, hash);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rage_core::hash::joaat;

    #[test]
    fn kinds_give_their_distance_and_model() {
        let xml = r#"<CMapTypes>
 <archetypes>
  <Item type="CBaseArchetypeDef">
   <lodDist value="60" />
   <name>rock</name>
   <assetName>rock</assetName>
   <extensions>
    <Item type="x">
     <name>inner</name>
     <lodDist value="5" />
    </Item>
   </extensions>
  </Item>
  <Item type="CBaseArchetypeDef">
   <lodDist value="0" />
   <name>door</name>
   <assetName>door_frame</assetName>
  </Item>
 </archetypes>
 <name>after</name>
</CMapTypes>"#;
        let types = read_types(xml);
        assert_eq!(types.far, HashMap::from([(joaat("rock"), 60.0)]));
        assert_eq!(types.assets, HashMap::from([(joaat("door"), joaat("door_frame"))]));
    }
}
