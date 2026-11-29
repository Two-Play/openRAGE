//! What a metadata file describes, in a few lines: per known root type
//! (`CMapData`, `CMapTypes`, vehicle, ped and weapon lists, …) its key
//! figures, else the number of structures per type and the largest lists.
//! Everything is counted from the tree; nothing is assumed.

use std::collections::BTreeMap;

use super::Node;
use super::explain::{Names, resolve_text};

/// A title and (label, text) lines.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Summary {
    pub title: String,
    pub facts: Vec<(String, String)>,
}

type Summarizer = fn(&Node, &dyn Names) -> Summary;

/// Root types with a summary of their own.
const SUMMARIES: &[(&str, Summarizer)] = &[
    ("CMapData", map),
    ("CMapTypes", archetypes),
    ("CVehicleModelInfo__InitDataList", vehicles),
    ("CPedModelInfo__InitDataList", peds),
    ("CWeaponInfoBlob", weapons),
    ("CHandlingDataMgr", handling),
];

/// The summary of a parsed file.
pub fn summarize(root: &Node, names: &dyn Names) -> Summary {
    match SUMMARIES.iter().find(|(tag, _)| *tag == root.tag) {
        Some((_, f)) => f(root, names),
        None => generic(root),
    }
}

/// A field by its name in the XML.
fn field<'a>(n: &'a Node, key: &str) -> Option<&'a str> {
    n.keys.iter().position(|k| k == key).map(|i| n.fields[i].1.as_str()).filter(|v| !v.is_empty() && *v != "—")
}

fn child<'a>(n: &'a Node, tag: &str) -> Option<&'a Node> {
    n.children.iter().find(|c| c.tag == tag)
}

/// The structures of the list `tag` of `n`.
fn items<'a>(n: &'a Node, tag: &str) -> impl Iterator<Item = &'a Node> {
    child(n, tag).into_iter().flat_map(|c| c.children.iter().filter(|i| i.tag == "Item"))
}

/// The simple values of the list `tag` of `n` (names, hashes).
fn simple_items<'a>(n: &'a Node, tag: &str) -> Vec<&'a str> {
    let Some(c) = child(n, tag) else { return Vec::new() };
    c.keys.iter().zip(&c.fields).filter(|(k, _)| *k == "Item").map(|(_, (_, v))| v.as_str()).collect()
}

/// Items of a list: structures and simple values.
fn list_len(n: &Node) -> usize {
    n.children.iter().filter(|c| c.tag == "Item").count() + n.keys.iter().filter(|k| *k == "Item").count()
}

/// `a, b, c and 4 more`.
fn name_list(names: &[String], max: usize) -> String {
    let shown = names.iter().take(max).cloned().collect::<Vec<_>>().join(", ");
    if names.len() > max { format!("{shown} and {} more", names.len() - max) } else { shown }
}

/// `12 (10 high detail, 2 LOD)`: a total and its non-zero parts.
fn count_with_parts(total: usize, parts: &[(usize, &str)]) -> String {
    let parts: Vec<String> = parts.iter().filter(|(n, _)| *n > 0).map(|(n, what)| format!("{n} {what}")).collect();
    if parts.is_empty() { total.to_string() } else { format!("{total} ({})", parts.join(", ")) }
}

fn title(kind: &str, root: &Node, names: &dyn Names) -> String {
    match field(root, "name") {
        Some(name) => format!("{kind} · {}", resolve_text(name, names)),
        None => kind.to_owned(),
    }
}

/// Distinct non-empty values of a field over structures, in first-seen order.
fn distinct<'a>(nodes: impl Iterator<Item = &'a Node>, key: &str, names: &dyn Names) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    nodes.filter_map(|n| field(n, key)).filter(|v| seen.insert(*v)).map(|v| resolve_text(v, names)).collect()
}

fn map(root: &Node, names: &dyn Names) -> Summary {
    let mut facts = vec![("Entities".to_owned(), entity_counts(root))];
    let interiors = items(root, "entities").filter(|e| e.ty.as_deref() == Some("CMloInstanceDef")).count();
    if interiors > 0 {
        facts.push(("Interiors".into(), interiors.to_string()));
    }
    if let Some(extents) = extents(root, "entitiesExtents").or_else(|| extents(root, "streamingExtents")) {
        facts.push(("Extents".into(), extents));
    }
    if let Some(parent) = field(root, "parent") {
        facts.push(("Parent map".into(), resolve_text(parent, names)));
    }
    let physics: Vec<String> =
        simple_items(root, "physicsDictionaries").iter().map(|v| resolve_text(v, names)).collect();
    if !physics.is_empty() {
        facts.push(("Physics dictionaries".into(), name_list(&physics, 8)));
    }
    facts.extend(other_lists(root));
    Summary { title: title("Map", root, names), facts }
}

/// The entities by level of detail (`lodLevel`).
fn entity_counts(root: &Node) -> String {
    let mut by_level: BTreeMap<&str, usize> = BTreeMap::new();
    let mut total = 0;
    for e in items(root, "entities") {
        total += 1;
        *by_level.entry(field(e, "lodLevel").unwrap_or("")).or_default() += 1;
    }
    let get = |l: &str| by_level.get(l).copied().unwrap_or(0);
    let slod: usize = by_level.iter().filter(|(l, _)| l.starts_with("LODTYPES_DEPTH_SLOD")).map(|(_, n)| n).sum();
    count_with_parts(
        total,
        &[
            (get("LODTYPES_DEPTH_HD"), "high detail"),
            (get("LODTYPES_DEPTH_ORPHANHD"), "high detail without LOD"),
            (get("LODTYPES_DEPTH_LOD"), "LOD"),
            (slod, "SLOD"),
        ],
    )
}

/// `120 × 80 × 30 m, from -10, 20, 0 to 110, 100, 30` from `…Min` and `…Max`.
fn extents(root: &Node, prefix: &str) -> Option<String> {
    let min = vector(field(root, &format!("{prefix}Min"))?)?;
    let max = vector(field(root, &format!("{prefix}Max"))?)?;
    let size: Vec<String> = (0..3).map(|i| metres(max[i] - min[i])).collect();
    let corner = |v: [f64; 3]| v.iter().map(|c| metres(*c)).collect::<Vec<_>>().join(", ");
    Some(format!("{} m, from {} to {}", size.join(" × "), corner(min), corner(max)))
}

fn vector(text: &str) -> Option<[f64; 3]> {
    let mut c = text.split(", ").map(|v| v.trim().parse::<f64>());
    Some([c.next()?.ok()?, c.next()?.ok()?, c.next()?.ok()?])
}

/// A length rounded to a tenth, without a trailing `.0`.
fn metres(v: f64) -> String {
    let r = (v * 10.0).round() / 10.0;
    if r.fract() == 0.0 { format!("{r:.0}") } else { format!("{r:.1}") }
}

/// Other lists of a map, when they are not empty.
fn other_lists(root: &Node) -> Vec<(String, String)> {
    const LISTS: [(&str, &str); 4] = [
        ("carGenerators", "Car generators"),
        ("timeCycleModifiers", "Time cycle modifiers"),
        ("boxOccluders", "Box occluders"),
        ("occludeModels", "Occlusion models"),
    ];
    LISTS
        .iter()
        .filter_map(|(tag, label)| {
            child(root, tag).map(list_len).filter(|n| *n > 0).map(|n| ((*label).into(), n.to_string()))
        })
        .collect()
}

fn archetypes(root: &Node, names: &dyn Names) -> Summary {
    let count = |ty: &str| items(root, "archetypes").filter(|a| a.ty.as_deref() == Some(ty)).count();
    let total = items(root, "archetypes").count();
    let mut facts = vec![(
        "Archetypes".to_owned(),
        count_with_parts(
            total,
            &[(count("CMloArchetypeDef"), "interiors (MLO)"), (count("CTimeArchetypeDef"), "time-dependent")],
        ),
    )];
    let txds = distinct(items(root, "archetypes"), "textureDictionary", names);
    if !txds.is_empty() {
        facts.push((format!("Texture dictionaries ({})", txds.len()), name_list(&txds, 8)));
    }
    let clips = distinct(items(root, "archetypes"), "clipDictionary", names);
    if !clips.is_empty() {
        facts.push((format!("Clip dictionaries ({})", clips.len()), name_list(&clips, 8)));
    }
    if let Some(n) = child(root, "compositeEntityTypes").map(list_len).filter(|n| *n > 0) {
        facts.push(("Composite entity types".into(), n.to_string()));
    }
    Summary { title: title("Archetype file", root, names), facts }
}

/// A list of named entries: how many, and their names.
fn entry_list<'a>(title: &str, what: &str, entries: impl Iterator<Item = &'a Node>, names: &dyn Names) -> Summary {
    let all: Vec<&Node> = entries.collect();
    let named: Vec<String> = all.iter().filter_map(|e| e.name.as_deref()).map(|n| resolve_text(n, names)).collect();
    let mut facts = vec![(what.to_owned(), all.len().to_string())];
    if !named.is_empty() {
        facts.push(("Names".into(), name_list(&named, 12)));
    }
    Summary { title: title.to_owned(), facts }
}

fn vehicles(root: &Node, names: &dyn Names) -> Summary {
    entry_list("Vehicle metadata", "Vehicles", items(root, "InitDatas"), names)
}

fn peds(root: &Node, names: &dyn Names) -> Summary {
    entry_list("Ped metadata", "Peds", items(root, "InitDatas"), names)
}

fn handling(root: &Node, names: &dyn Names) -> Summary {
    entry_list("Handling data", "Vehicles", items(root, "HandlingData"), names)
}

fn weapons(root: &Node, names: &dyn Names) -> Summary {
    let mut found = Vec::new();
    of_type(root, "CWeaponInfo", &mut found);
    entry_list("Weapon metadata", "Weapons", found.into_iter(), names)
}

/// Every structure of type `ty` below `n`.
fn of_type<'a>(n: &'a Node, ty: &str, out: &mut Vec<&'a Node>) {
    for c in &n.children {
        if c.ty.as_deref() == Some(ty) {
            out.push(c);
        }
        of_type(c, ty, out);
    }
}

/// Unknown root types: structures per type and the largest lists.
fn generic(root: &Node) -> Summary {
    let mut types: BTreeMap<String, usize> = BTreeMap::new();
    let mut lists: Vec<(usize, String)> = Vec::new();
    walk(root, &mut types, &mut lists);
    let mut types: Vec<(String, usize)> = types.into_iter().collect();
    types.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let total: usize = types.iter().map(|(_, n)| n).sum();
    let parts: Vec<String> = types.iter().map(|(t, n)| format!("{n} {t}")).collect();
    let mut facts = vec![("Structures".to_owned(), format!("{total}: {}", name_list(&parts, 6)))];
    lists.sort_by_key(|l| std::cmp::Reverse(l.0));
    if !lists.is_empty() {
        let largest: Vec<String> = lists.iter().take(3).map(|(n, label)| format!("{label} ({n})")).collect();
        facts.push(("Largest lists".into(), largest.join(", ")));
    }
    Summary { title: root.tag.replace("__", "::"), facts }
}

fn walk(n: &Node, types: &mut BTreeMap<String, usize>, lists: &mut Vec<(usize, String)>) {
    let ty = n.ty.as_deref().map_or_else(|| n.tag.replace("__", "::"), |t| t.replace("__", "::"));
    *types.entry(ty).or_default() += 1;
    let len = list_len(n);
    if len > 1 && n.tag != "Item" {
        lists.push((len, super::humanize(&n.tag)));
    }
    for c in &n.children {
        walk(c, types, lists);
    }
}
