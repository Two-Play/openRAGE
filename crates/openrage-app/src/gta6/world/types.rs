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
    let (mut inside, mut far, mut name) = (false, 0.0, None);
    for line in xml.lines() {
        match line {
            " <archetypes>" => inside = true,
            " </archetypes>" => inside = false,
            "  <Item>" | "  </Item>" => (far, name) = (0.0, None),
            _ if line.starts_with("  <Item ") => (far, name) = (0.0, None),
            _ => {}
        }
        let Some(field) = line.strip_prefix("   <").filter(|_| inside) else { continue };
        if field.starts_with("lodDist ") {
            far = value(line.trim()).unwrap_or(0.0);
        } else if let Some(text) = between(field, "name>", "<") {
            name = Some(name_hash(text));
        } else if let (Some(text), Some(name)) = (between(field, "assetName>", "<"), name) {
            if far > 0.0 {
                types.far.insert(name, far);
            }
            let asset = name_hash(text);
            if asset != name && !text.is_empty() {
                types.assets.insert(name, asset);
            }
        }
    }
    types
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
