//! GTA VI files that are shown as a list of what they hold: dictionaries of
//! motions, rigs, filters and particle rules, scripts, and data whose
//! content is only partly understood. Each gives rows of a name and a value;
//! a row without a name is a note.

use crate::extract::human_size;

/// Rows of a name and a value; an empty name marks a note.
pub type Facts = Vec<(String, String)>;
type Meta = Facts;

fn kv(key: &str, value: impl ToString) -> (String, String) {
    (key.to_owned(), value.to_string())
}

fn note(text: impl ToString) -> (String, String) {
    (String::new(), text.to_string())
}

/// `13379` → `13,379`.
fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Whether a file (by its lower-case name) is shown as such a list.
pub fn is_listed(lower: &str) -> bool {
    lower
        .rsplit_once('.')
        .is_some_and(|(_, extension)| plain_reader(extension).is_some() || reader_of(extension).is_some())
}

/// What reads a resource into its rows.
type Reader = fn(&rage_resource::Resource, bool) -> Result<Meta, String>;

/// What reads a plain file into its rows.
type PlainReader = fn(&[u8]) -> Result<Meta, String>;

/// The reader of a kind that is a plain file, not a resource.
fn plain_reader(extension: &str) -> Option<PlainReader> {
    match extension {
        "mrf" => Some(move_facts),
        "mhiu" => Some(map_facts),
        _ => None,
    }
}

/// The resources shown as a list: their extensions and what reads them.
const READERS: &[(&str, Reader)] = &[
    ("#pm", motion_facts),
    ("#pt", particle_facts),
    ("#script", script_facts),
    ("#mmd", matcher_facts),
    ("#rd", rig_facts),
    ("#fd", filter_facts),
    ("#vert", vertex_facts),
    ("#tsl", tangent_facts),
    ("#cps", scheme_facts),
    ("#cg", graph_facts),
    ("#cgc", graph_data_facts),
    ("#smam", asset_map_facts),
    ("#sm", secondary_facts),
    ("#sp", spatial_facts),
    ("#fid", identity_facts),
];

fn reader_of(extension: &str) -> Option<Reader> {
    READERS.iter().find(|(e, _)| *e == extension).map(|(_, reader)| *reader)
}

/// GTA VI files shown as a list of what they hold, by their lower-case name; `None` for other files.
/// Long lists are cut short, for the preview.
pub fn listing(rpf: &rage_rpf::Rpf9, i: usize, lower: &str) -> Option<Meta> {
    facts(rpf, i, lower, false)
}

/// The same as text, a row a line, with every list in full; `None` for other files.
pub fn report(rpf: &rage_rpf::Rpf9, i: usize, lower: &str) -> Option<String> {
    Some(text_of(facts(rpf, i, lower, true)?))
}

/// Rows as text, a line each.
fn text_of(rows: Meta) -> String {
    let line = |(name, value): (String, String)| match name.as_str() {
        "" => format!("  {value}\n"),
        _ => format!("{name}: {value}\n"),
    };
    rows.into_iter().map(line).collect()
}

/// The list of a file on its own, as Extract saves it, with every item. `lower` is its lower-case name.
pub(super) fn list_text(lower: &str, data: &[u8]) -> anyhow::Result<String> {
    let extension = lower.rsplit_once('.').map(|(_, e)| e).unwrap_or_default();
    let rows = match (plain_reader(extension), reader_of(extension)) {
        (Some(read), _) => read(data),
        (None, Some(read)) => read(&super::forms::resource(data)?.0, true),
        (None, None) => Err("files of this kind have no list".to_owned()),
    };
    Ok(text_of(rows.map_err(anyhow::Error::msg)?))
}

fn facts(rpf: &rage_rpf::Rpf9, i: usize, lower: &str, full: bool) -> Option<Meta> {
    let extension = lower.rsplit_once('.')?.1;
    if let Some(read) = plain_reader(extension) {
        let rows = rpf.read_at(i).map_err(|e| e.to_string()).and_then(|data| read(&data));
        return Some(rows.unwrap_or_else(|e| vec![kv("Error", e)]));
    }
    Some(rpf9_listed(rpf, i, reader_of(extension)?, full))
}

/// How many items of a list are shown: all of them, or the first `preview`.
fn limit(full: bool, preview: usize) -> usize {
    if full { usize::MAX } else { preview }
}

/// Names for the preview: the first of them, and how many more there are.
fn name_list(meta: &mut Meta, full: bool, title: &str, names: &[String]) {
    let shown = limit(full, 12);
    meta.push(kv(title, names.len()));
    meta.extend(names.iter().take(shown).map(|n| kv("", n)));
    if names.len() > shown {
        meta.push(note(format!("… and {} more", names.len() - shown)));
    }
}

/// The facts of a GTA VI resource that `read` understands, or the error that kept it from being read.
fn rpf9_listed(rpf: &rage_rpf::Rpf9, i: usize, read: Reader, full: bool) -> Meta {
    let facts = crate::rpf9::resource(rpf, i)
        .map_err(|e| format!("{e:#}"))
        .and_then(|(system, graphics)| read(&rage_resource::Resource { version: 0, system, graphics }, full));
    facts.unwrap_or_else(|e| vec![kv("Error", e)])
}

/// A GTA VI motion matcher dictionary (`.#mmd`): its matchers with their tables and bones.
fn matcher_facts(res: &rage_resource::Resource, full: bool) -> Result<Meta, String> {
    let dict = rage_formats::anim::matcher6::parse(res).map_err(|e| e.to_string())?;
    let mut meta =
        vec![kv("Format", "Motion matchers (GTA VI)"), kv("Name", &dict.name), kv("Matchers", dict.matchers.len())];
    for m in dict.matchers.iter().take(limit(full, 20)) {
        let size =
            format!("{} rows × {} · {} features · {} bones", m.rows, m.row_width, m.features.len(), m.bones.len());
        meta.push(kv(&m.name, size));
    }
    if let [only] = dict.matchers.as_slice() {
        let bones: Vec<String> = only.bones.iter().map(|b| b.name.clone()).collect();
        name_list(&mut meta, full, "Bones", &bones);
    }
    meta.push(note("What the features measure, and the rows themselves, are not understood yet."));
    Ok(meta)
}

/// A GTA VI rig dictionary (`.#rd`): its rigs by name.
fn rig_facts(res: &rage_resource::Resource, full: bool) -> Result<Meta, String> {
    let shown = limit(full, 40);
    let dict = rage_formats::anim::rig6::parse(res).map_err(|e| e.to_string())?;
    let mut meta = vec![kv("Format", "Rigs (GTA VI)"), kv("Name", &dict.name), kv("Rigs", dict.rigs.len())];
    for rig in dict.rigs.iter().take(shown) {
        let size = human_size(rig.size as u64);
        meta.push(kv(&rig.name, format!("{size} · {} and {} channels", rig.first.len(), rig.second.len())));
    }
    if dict.rigs.len() > shown {
        meta.push(note(format!("… and {} more", dict.rigs.len() - shown)));
    }
    meta.push(note("What a rig computes is not understood yet; its two lists name what it works on."));
    Ok(meta)
}

/// A GTA VI filter dictionary (`.#fd`): its animation filters and how many tracks each names.
fn filter_facts(res: &rage_resource::Resource, full: bool) -> Result<Meta, String> {
    let shown = limit(full, 60);
    let dict = rage_formats::anim::filter6::parse(res).map_err(|e| e.to_string())?;
    let mut meta = vec![kv("Format", "Animation filters (GTA VI)"), kv("Filters", dict.filters.len())];
    meta.extend(dict.filters.iter().take(shown).map(|f| kv(&f.name, format!("{} tracks", f.entries.len()))));
    if dict.filters.len() > shown {
        meta.push(note(format!("… and {} more", dict.filters.len() - shown)));
    }
    Ok(meta)
}

/// GTA VI vertex buffers on their own (`.#vert`): how many vertices, and where they lie.
fn vertex_facts(res: &rage_resource::Resource, _full: bool) -> Result<Meta, String> {
    let buffers = rage_formats::model::vertex6::parse(res).map_err(|e| e.to_string())?;
    let vertices: usize = buffers.iter().map(|b| b.positions.len()).sum();
    let mut meta =
        vec![kv("Format", "Vertex buffers (GTA VI)"), kv("Buffers", buffers.len()), kv("Vertices", grouped(vertices))];
    let bounds = buffers.iter().filter_map(|b| b.bounds()).reduce(|(lo, hi), (min, max)| {
        (std::array::from_fn(|k| lo[k].min(min[k])), std::array::from_fn(|k| hi[k].max(max[k])))
    });
    if let Some((lo, hi)) = bounds {
        meta.push(kv("From", format!("{:.2}, {:.2}, {:.2}", lo[0], lo[1], lo[2])));
        meta.push(kv("To", format!("{:.2}, {:.2}, {:.2}", hi[0], hi[1], hi[2])));
    }
    meta.push(note("These are vertices without triangles; which model they belong to is not known."));
    Ok(meta)
}

/// A GTA VI tangent table (`.#tsl`).
fn tangent_facts(res: &rage_resource::Resource, _full: bool) -> Result<Meta, String> {
    let table = rage_formats::model::tangent_lut6::parse(res).map_err(|e| e.to_string())?;
    Ok(vec![
        kv("Format", "Tangent table (GTA VI)"),
        kv("Vertices", grouped(table.vertices.len())),
        note("Four vertex numbers per vertex of a head; what they are used for is not verified."),
    ])
}

/// A GTA VI compute scheme (`.#cps`): the tracks of its two halves.
fn scheme_facts(res: &rage_resource::Resource, _full: bool) -> Result<Meta, String> {
    let scheme = rage_formats::anim::compute_scheme6::parse(res).map_err(|e| e.to_string())?;
    let mut meta =
        vec![kv("Format", "Compute scheme (GTA VI)"), kv("Name", rage_formats::names::value(scheme.name_hash))];
    for (i, half) in scheme.halves.iter().enumerate() {
        let tracks = format!(
            "{} facial, {} bone and {} other tracks · {} values",
            half.facial.len(),
            half.bones.len(),
            half.other.len(),
            half.values()
        );
        meta.push(kv(&format!("Part {}", i + 1), tracks));
    }
    Ok(meta)
}

/// A GTA VI compute graph (`.#cg`): the size of its program.
fn graph_facts(res: &rage_resource::Resource, _full: bool) -> Result<Meta, String> {
    let graph = rage_formats::anim::compute_graph6::parse(res).map_err(|e| e.to_string())?;
    Ok(vec![
        kv("Format", "Compute graph (GTA VI)"),
        kv("Key", format!("{:016x}", graph.key)),
        kv("Program", format!("{} words", graph.program.len())),
        kv("Version", format!("{}.{}", graph.version[0], graph.version[1])),
        note("The program is not understood yet. Its data is in the .#cgc with the same key."),
    ])
}

/// The data of a GTA VI compute graph (`.#cgc`).
fn graph_data_facts(res: &rage_resource::Resource, _full: bool) -> Result<Meta, String> {
    let data = rage_formats::anim::compute_graph6::parse_data(res).map_err(|e| e.to_string())?;
    Ok(vec![
        kv("Format", "Compute graph data (GTA VI)"),
        kv("Key", format!("{:016x}", data.key)),
        kv("Data", human_size(data.data.len() as u64)),
        note("The data is not understood yet. Its program is in the .#cg with the same key."),
    ])
}

/// A GTA VI MoVE network (`.mrf`): its version and the names it lists.
fn move_facts(data: &[u8]) -> Result<Meta, String> {
    let n = rage_formats::anim::move6::parse(data).map_err(|e| e.to_string())?;
    Ok(vec![
        kv("Format", "MoVE network (GTA VI)"),
        kv("Version", n.version),
        kv("Name", rage_formats::names::value(n.name_hash)),
        kv("Names listed", format!("{}, {} and {}", n.first.len(), n.second.len(), n.third.len())),
        kv("First node", format!("kind {}", n.root_kind)),
        note("Only the start of the network is read; its nodes are not understood yet."),
    ])
}

/// The height map of the world for the game's interface (`.mhiu`).
pub fn map_facts(data: &[u8]) -> Result<Meta, String> {
    let map = rage_formats::world::uimap::parse(data).map_err(|e| e.to_string())?;
    let mut meta = vec![
        kv("Format", "Height map of the world for the interface (GTA VI)"),
        kv("Cells", format!("{} × {}", map.width, map.height)),
        kv("Cells with a height", grouped(map.cells.iter().flatten().count())),
        kv("From", format!("{}, {}", map.min[0], map.min[1])),
        kv("To", format!("{}, {}", map.max[0], map.max[1])),
    ];
    if let Some((low, high)) = map.range() {
        meta.push(kv("Heights", format!("{low:.1} to {high:.1}")));
    }
    meta.push(note("It cannot be written: a word in its header, which looks like a checksum, is not understood."));
    Ok(meta)
}

/// A GTA VI secondary motion asset map (`.#smam`): its assets and the files they name.
fn asset_map_facts(res: &rage_resource::Resource, _full: bool) -> Result<Meta, String> {
    let map = rage_formats::anim::secondary6::parse_map(res).map_err(|e| e.to_string())?;
    Ok(vec![
        kv("Format", "Secondary motion asset map (GTA VI)"),
        kv("Assets", grouped(map.assets.len())),
        kv("Files named", grouped(map.file_count())),
        kv("Groups", grouped(map.groups.len())),
        note("An asset names its secondary motion files (.#sm) by the hashes of their names."),
    ])
}

/// A GTA VI secondary motion file (`.#sm`): its kind, and for the kind that is read its elements.
fn secondary_facts(res: &rage_resource::Resource, _full: bool) -> Result<Meta, String> {
    let motion = rage_formats::anim::secondary6::parse_motion(res).map_err(|e| e.to_string())?;
    let mut meta = vec![kv("Format", "Secondary motion (GTA VI)"), kv("Kind", motion.kind)];
    if motion.kind == 5 {
        meta.push(kv("Elements", motion.elements));
        meta.push(kv("Sets", motion.sets.len()));
        meta.push(note("What the elements hold is not understood yet."));
    } else {
        meta.push(note("Files of this kind are not understood yet."));
    }
    Ok(meta)
}

/// A GTA VI spatial tree of a navigation mesh cell (`.#sp`).
fn spatial_facts(res: &rage_resource::Resource, _full: bool) -> Result<Meta, String> {
    let tree = rage_formats::world::sp6::parse(res).map_err(|e| e.to_string())?;
    Ok(vec![
        kv("Format", "Spatial tree of a navigation mesh cell (GTA VI)"),
        kv("Cell", format!("{}, {}", tree.cell.0, tree.cell.1)),
        kv("From", format!("{}, {}, {}", tree.origin[0], tree.origin[1], tree.origin[2])),
        kv("Size", tree.size[0]),
        kv("Nodes", grouped(tree.nodes.len())),
        kv("Leaves", grouped(tree.leaf_count())),
        kv("Depth", tree.depth()),
        note("An octree over the cell; what its leaves say is not understood yet."),
    ])
}

/// A GTA VI facial identity (`.#fid`): only its size is read.
fn identity_facts(res: &rage_resource::Resource, _full: bool) -> Result<Meta, String> {
    let identity = rage_formats::anim::fid6::parse(res).map_err(|e| e.to_string())?;
    Ok(vec![
        kv("Format", "Facial identity (GTA VI)"),
        kv("Base head", format!("{:08x}", identity.base)),
        kv("Data", human_size(identity.words as u64 * 4)),
        note("The data of a face is not understood yet."),
    ])
}

/// How many lines of a script's code the text of a file shows at most.
const SCRIPT_LINES: usize = 200_000;

/// A GTA VI script (`.#script`): its sizes, the scripts it builds on and its code.
fn script_facts(res: &rage_resource::Resource, full: bool) -> Result<Meta, String> {
    let script = rage_formats::script6::parse(res).map_err(|e| e.to_string())?;
    let mut meta = vec![
        kv("Format", "Script (GTA VI)"),
        kv("Name hash", format!("{:08x}", script.name_hash)),
        kv("Code", human_size(u64::from(script.code_size))),
        kv("Data", human_size(u64::from(script.data_size))),
        kv("Entries", script.entries),
        kv("Natives", script.natives),
        kv("Entry points", script.entry_points.len()),
    ];
    // The first import is an empty record: calls name the scripts built on from 1.
    let imports = script.imports.iter().enumerate().filter(|(_, i)| i.name_hash != 0);
    let imports: Vec<String> =
        imports.map(|(n, i)| format!("script {}: {}", n + 1, rage_formats::names::value(i.name_hash))).collect();
    name_list(&mut meta, full, "Builds on scripts", &imports);
    let code = rage_formats::script6::code(res).map_err(|e| e.to_string())?;
    if full {
        script_code(&mut meta, code, SCRIPT_LINES);
    } else {
        // The info panel does not scroll: only the counts, the code is a double-click away.
        let listing = rage_formats::script6::bytecode::listing(code, 0);
        meta.push(kv("Functions", grouped(listing.functions)));
        meta.push(kv("Instructions", grouped(listing.instructions)));
    }
    Ok(meta)
}

/// The code of a script: how much there is, and its first `shown` lines.
fn script_code(meta: &mut Meta, code: &[u8], shown: usize) {
    let listing = rage_formats::script6::bytecode::listing(code, shown);
    meta.push(kv("Functions", grouped(listing.functions)));
    meta.push(kv("Instructions", grouped(listing.instructions)));
    meta.push(kv("Code listing", ""));
    meta.extend(listing.lines.iter().map(note));
    let lines = listing.instructions + listing.functions;
    if lines > listing.lines.len() {
        meta.push(note(format!("… and {} more lines", grouped(lines - listing.lines.len()))));
    }
    if let Some(stop) = listing.stop {
        meta.push(note(format!("The listing ends early: {stop}.")));
    }
    meta.push(note(
        "Instructions named op_N are not understood yet, only their length. \
         No texts are known: scripts hold no readable strings.",
    ));
}

/// A GTA VI particle dictionary (`.#pt`): its rules by name.
fn particle_facts(res: &rage_resource::Resource, full: bool) -> Result<Meta, String> {
    let p = rage_formats::pt6::parse(res).map_err(|e| e.to_string())?;
    let mut meta = vec![kv("Format", "Particle dictionary (GTA VI)"), kv("Name", &p.name)];
    name_list(&mut meta, full, "Effects", &p.effects);
    name_list(&mut meta, full, "Emitters", &p.emitters);
    name_list(&mut meta, full, "Particle rules", &p.particles);
    meta.push(kv("Models used", p.models.len()));
    if !p.errors.is_empty() {
        meta.push(kv("Unreadable parts", p.errors.len()));
    }
    Ok(meta)
}

/// The motions of a GTA VI motion dictionary (`.#pm`): their names and lengths.
fn motion_facts(res: &rage_resource::Resource, full: bool) -> Result<Meta, String> {
    let shown = limit(full, 40);
    let dict = rage_formats::motion6::parse(res).map_err(|e| e.to_string())?;
    let mut meta = vec![kv("Format", "Motion dictionary (GTA VI)"), kv("Motions", dict.motions.len())];
    meta.extend(dict.motions.iter().take(shown).map(|m| kv(&m.name, format!("{:.2} s", m.duration))));
    if dict.motions.len() > shown {
        meta.push(note(format!("… and {} more", dict.motions.len() - shown)));
    }
    meta.push(note("Motions are listed, not played: what they hold besides their name and length is not known."));
    Ok(meta)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A script of one function, `enter 0 0` and `ret`, as the game stores it.
    fn script() -> rage_resource::Resource {
        let mut d = vec![0u8; 0x200];
        for (at, word) in [(0x18usize, 0x6Fu32), (0x1C, 0xEADB_CE67), (0x20, 0x5936_CAB2), (0xF8, 13)] {
            d[at..at + 4].copy_from_slice(&word.to_le_bytes());
        }
        d[0xE8..0xF0].copy_from_slice(&0x5000_0180u64.to_le_bytes());
        d[0x180..0x185].copy_from_slice(&[0x37, 0xAB, 0x85, 0x50, 0x62]);
        rage_resource::Resource { version: 0, system: d, graphics: Vec::new() }
    }

    fn value<'a>(meta: &'a Meta, name: &str) -> &'a str {
        &meta.iter().find(|(n, _)| n == name).unwrap().1
    }

    #[test]
    fn a_script_lists_its_code() {
        let meta = script_facts(&script(), true).unwrap();
        assert_eq!((value(&meta, "Format"), value(&meta, "Code")), ("Script (GTA VI)", "13B"));
        assert_eq!((value(&meta, "Functions"), value(&meta, "Instructions")), ("1", "2"));
        let notes: Vec<&str> = meta.iter().filter(|(n, _)| n.is_empty()).map(|(_, v)| v.as_str()).collect();
        assert_eq!(notes[..3], ["func_000000:", "  000000  enter 0 0", "  000003  ret"]);
        assert!(notes[3].starts_with("Instructions named op_N"));
    }

    #[test]
    fn a_long_listing_is_cut_and_a_bad_one_says_why() {
        let mut meta = Meta::new();
        script_code(&mut meta, &script().system[0x180..0x18D], 1);
        assert_eq!(meta[3..5], [note("func_000000:"), note("… and 2 more lines")]);
        let mut meta = Meta::new();
        script_code(&mut meta, &[0x50, 0x62, 0xFF, 0xFF, 0x01], 9);
        assert_eq!(meta[5], note("The listing ends early: opcode 52459 at 000002 is not understood."));
        let res = script();
        let preview = script_facts(&res, false).unwrap();
        assert!(preview.iter().any(|(k, _)| k == "Instructions"));
        assert!(!preview.iter().any(|(k, _)| k == "Code listing"), "the info panel gets no listing");
        assert!(
            script_facts(&rage_resource::Resource { version: 0, system: vec![0; 0x200], graphics: Vec::new() }, true)
                .is_err()
        );
    }
}
