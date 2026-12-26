//! The colours a map gives its objects (GTA V): the row of the model's palettes (`tintValue`).
//!
//! A model in another row than the first is one of its own for everything that draws a map, so it goes
//! by a name of its own: `prop_bin_08a+2`.

use super::{World, child};

/// The name of a model in the colours of `row`; in the first it is the model's.
pub(super) fn coloured(model: String, row: u16) -> String {
    if row == 0 { model } else { format!("{model}+{row}") }
}

/// The model and the row of a [`coloured`] name.
pub fn model_and_colour(name: &str) -> (&str, u16) {
    let numbered = |(model, row): (&'_ str, &str)| {
        let digits = !row.is_empty() && row.bytes().all(|b| b.is_ascii_digit());
        Some((model.len(), row.parse().ok().filter(|_| digits)?))
    };
    name.rsplit_once('+').and_then(numbered).map_or((name, 0), |(end, row)| (&name[..end], row))
}

/// The row an entity names.
pub(super) fn row_of(entity: roxmltree::Node) -> u16 {
    child(entity, "tintValue").and_then(|n| n.attribute("value")?.parse().ok()).unwrap_or(0)
}

/// Gives the objects inside interiors their models' plain names: for a game that colours otherwise (RDR2).
pub(super) fn forget(world: &mut World) {
    for object in world.archetypes.values_mut().flat_map(|a| &mut a.interior) {
        object.archetype.truncate(model_and_colour(&object.archetype).0.len());
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Archetype, find_named, map_entities, read_ytyp};
    use super::*;

    const ENTITY: &str = r#"<Item type="CEntityDef"><archetypeName>prop_a</archetypeName>
        <position x="1" y="2" z="3" /><rotation x="0" y="0" z="0" w="1" /><tintValue value="3" /></Item>"#;

    #[test]
    fn names_with_a_colour_lead_back_to_the_model() {
        assert_eq!(coloured("prop_a".into(), 0), "prop_a");
        assert_eq!(model_and_colour(&coloured("prop_a".into(), 12)), ("prop_a", 12));
        for plain in ["prop_a", "prop_a+hi", "prop_a+", "a+99999999", ""] {
            assert_eq!(model_and_colour(plain), (plain, 0));
        }
        let known = [("prop_a".to_owned(), 7)].into();
        assert_eq!(find_named(&known, "PROP_A+3").map(|(_, v)| *v), Some(7));
    }

    #[test]
    fn a_map_names_the_colour_of_each_object() {
        let xml = format!("<CMapData><entities>{ENTITY}</entities></CMapData>");
        let names = |world: &World| -> Vec<String> {
            map_entities(world, &xml).into_iter().map(|e| e.placed.archetype).collect()
        };
        assert_eq!(names(&World { tinted: true, ..World::default() }), ["prop_a+3"]);
        assert_eq!(names(&World::default()), ["prop_a"], "another game's");
    }

    #[test]
    fn objects_inside_interiors_have_colours_too() {
        let xml = format!(
            r#"<CMapTypes><archetypes><Item type="CMloArchetypeDef"><name>room</name>
            <entities>{ENTITY}</entities></Item></archetypes></CMapTypes>"#
        );
        let archetypes: std::collections::HashMap<String, Archetype> = read_ytyp(&xml).into_iter().collect();
        let mut world = World { archetypes, ..World::default() };
        assert_eq!(world.archetypes["room"].interior[0].archetype, "prop_a+3");
        forget(&mut world);
        assert_eq!(world.archetypes["room"].interior[0].archetype, "prop_a");
    }
}
