//! Schemas put together: one PSO file takes the structures and enums of others, so XML can
//! use what no single file of the game has all of (a manifest with map dependencies, type
//! dependencies and interior bounds).

use std::collections::HashMap;

use super::{PsoError, names, split_sections, u32_at};

/// The name of the structures that describe the key/item pairs of maps: several in a file.
const PAIR: u32 = 0x100;

type Elements<'a> = Vec<(u32, &'a [u8])>;

/// The elements (structure and enum infos) of a `PSCH` section, in the order of its index.
fn elements(schema: &[u8]) -> Result<Elements<'_>, String> {
    let count = u32_at(schema, 8)?.min(0x10000) as usize;
    let mut index = Vec::with_capacity(count);
    for i in 0..count {
        index.push((u32_at(schema, 12 + i * 8)?, u32_at(schema, 16 + i * 8)? as usize));
    }
    // An element ends where the next one starts.
    let mut starts: Vec<usize> = index.iter().map(|(_, at)| *at).collect();
    starts.sort_unstable();
    index
        .into_iter()
        .map(|(name, at)| {
            let end = starts.iter().copied().find(|s| *s > at).unwrap_or(schema.len());
            Ok((name, schema.get(at..end).ok_or("schema element beyond section")?))
        })
        .collect()
}

/// Adds the elements of `theirs` that `mine` lacks.
fn add<'a>(mine: &mut Elements<'a>, theirs: Elements<'a>) -> Result<(), String> {
    let mut seen: HashMap<u32, &[u8]> = mine.iter().copied().collect();
    for (name, element) in theirs {
        if name == PAIR {
            if !mine.contains(&(name, element)) {
                mine.push((name, element));
            }
            continue;
        }
        match seen.get(&name) {
            Some(known) if *known != element => {
                return Err(format!("{} is defined differently in two of the templates", names::field(name)));
            }
            Some(_) => {}
            None => {
                seen.insert(name, element);
                mine.push((name, element));
            }
        }
    }
    Ok(())
}

/// A `PSCH` section with `elements`.
fn section(elements: &Elements<'_>) -> Vec<u8> {
    let mut at = 12 + elements.len() * 8;
    let mut index = Vec::with_capacity(elements.len() * 8);
    for (name, element) in elements {
        index.extend(name.to_be_bytes());
        index.extend((at as u32).to_be_bytes());
        at += element.len();
    }
    let mut out = b"PSCH".to_vec();
    out.extend((at as u32).to_be_bytes());
    out.extend((elements.len() as u32).to_be_bytes());
    out.extend(index);
    elements.iter().for_each(|(_, element)| out.extend(*element));
    out
}

/// The file `base` whose schema also has the structures and enums only `others` describe.
/// Its data stays; a structure or enum two files describe differently is refused.
pub fn with_schema_of(base: &[u8], others: &[&[u8]]) -> Result<Vec<u8>, PsoError> {
    merged(base, others).map_err(PsoError::Invalid)
}

fn merged(base: &[u8], others: &[&[u8]]) -> Result<Vec<u8>, String> {
    let sections = split_sections(base)?;
    let mut all = elements(sections.schema)?;
    for other in others {
        add(&mut all, elements(split_sections(other)?.schema)?)?;
    }
    let schema = section(&all);
    let parts = sections.all.iter().map(|(ident, bytes)| if ident == b"PSCH" { &schema } else { bytes });
    Ok(parts.flatten().copied().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::pso::parse_rdr2;
    use crate::meta::pso::test_support::{Def, Spec};

    /// A file whose root `CRoot` has a number, and which also describes `other`.
    fn file(other: &str, field: &str) -> Vec<u8> {
        let mut root = Def::new("CRoot");
        root.add("radius", 0x07, 0, 4, 0);
        let mut extra = Def::new(other);
        extra.add(field, 0x07, 0, 4, 0);
        let mut spec = Spec::new(true);
        spec.blocks.push((root.name, 1.5f32.to_be_bytes().to_vec()));
        spec.structs = vec![root, extra];
        spec.build()
    }

    #[test]
    fn takes_the_structures_only_others_describe() {
        let (one, two) = (file("COne", "a"), file("CTwo", "b"));
        let out = with_schema_of(&one, &[&two, &one]).unwrap();
        let pso = parse_rdr2(&out).unwrap();
        assert_eq!(pso.structs.len(), 3);
        assert_eq!(pso.to_xml(), parse_rdr2(&one).unwrap().to_xml());
        assert_eq!(with_schema_of(&one, &[]).unwrap(), one);
    }

    #[test]
    fn refuses_a_structure_described_differently() {
        let err = with_schema_of(&file("COne", "a"), &[&file("COne", "b")]).unwrap_err().to_string();
        assert!(err.contains("COne is defined differently"), "{err}");
    }
}
