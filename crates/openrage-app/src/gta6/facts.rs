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
    lower.rsplit_once('.').is_some_and(|(_, extension)| EXTENSIONS.contains(&extension))
}

/// The extensions [`listing`] knows.
const EXTENSIONS: &[&str] = &[
    "#pm", "#pt", "#script", "#mmd", "#rd", "#fd", "#vert", "#tsl", "#cps", "#cg", "#cgc", "mrf", "#smam", "#sm",
    "#sp", "#fid",
];

/// GTA VI files shown as a list of what they hold, by their lower-case name; `None` for other files.
pub fn listing(rpf: &rage_rpf::Rpf9, i: usize, lower: &str) -> Option<Meta> {
    let extension = lower.rsplit_once('.')?.1;
    Some(match extension {
        "#pm" => rpf9_motions(rpf, i),
        "#pt" => rpf9_listed(rpf, i, particle_facts),
        "#script" => rpf9_listed(rpf, i, script_facts),
        "#mmd" => rpf9_listed(rpf, i, matcher_facts),
        "#rd" => rpf9_listed(rpf, i, rig_facts),
        "#fd" => rpf9_listed(rpf, i, filter_facts),
        "#vert" => rpf9_listed(rpf, i, vertex_facts),
        "#tsl" => rpf9_listed(rpf, i, tangent_facts),
        "#cps" => rpf9_listed(rpf, i, scheme_facts),
        "#cg" => rpf9_listed(rpf, i, graph_facts),
        "#cgc" => rpf9_listed(rpf, i, graph_data_facts),
        "#smam" => rpf9_listed(rpf, i, asset_map_facts),
        "#sm" => rpf9_listed(rpf, i, secondary_facts),
        "#sp" => rpf9_listed(rpf, i, spatial_facts),
        "#fid" => rpf9_listed(rpf, i, identity_facts),
        "mrf" => move_facts(rpf.read_at(i).map_err(|e| e.to_string())),
        _ => return None,
    })
}

/// Names for the preview: the first of them, and how many more there are.
fn name_list(meta: &mut Meta, title: &str, names: &[String]) {
    const SHOWN: usize = 12;
    meta.push(kv(title, names.len()));
    meta.extend(names.iter().take(SHOWN).map(|n| kv("", n)));
    if names.len() > SHOWN {
        meta.push(note(format!("… and {} more", names.len() - SHOWN)));
    }
}

/// The facts of a GTA VI resource that `read` understands, or the error that kept it from being read.
fn rpf9_listed(rpf: &rage_rpf::Rpf9, i: usize, read: fn(&rage_resource::Resource) -> Result<Meta, String>) -> Meta {
    let facts = crate::rpf9::resource(rpf, i)
        .map_err(|e| format!("{e:#}"))
        .and_then(|(system, graphics)| read(&rage_resource::Resource { version: 0, system, graphics }));
    facts.unwrap_or_else(|e| vec![kv("Error", e)])
}

/// A GTA VI motion matcher dictionary (`.#mmd`): its matchers with their tables and bones.
fn matcher_facts(res: &rage_resource::Resource) -> Result<Meta, String> {
    let dict = rage_formats::anim::matcher6::parse(res).map_err(|e| e.to_string())?;
    let mut meta =
        vec![kv("Format", "Motion matchers (GTA VI)"), kv("Name", &dict.name), kv("Matchers", dict.matchers.len())];
    for m in dict.matchers.iter().take(20) {
        let size =
            format!("{} rows × {} · {} features · {} bones", m.rows, m.row_width, m.features.len(), m.bones.len());
        meta.push(kv(&m.name, size));
    }
    if let [only] = dict.matchers.as_slice() {
        let bones: Vec<String> = only.bones.iter().map(|b| b.name.clone()).collect();
        name_list(&mut meta, "Bones", &bones);
    }
    meta.push(note("What the features measure, and the rows themselves, are not understood yet."));
    Ok(meta)
}

/// A GTA VI rig dictionary (`.#rd`): its rigs by name.
fn rig_facts(res: &rage_resource::Resource) -> Result<Meta, String> {
    const SHOWN: usize = 40;
    let dict = rage_formats::anim::rig6::parse(res).map_err(|e| e.to_string())?;
    let mut meta = vec![kv("Format", "Rigs (GTA VI)"), kv("Name", &dict.name), kv("Rigs", dict.rigs.len())];
    for rig in dict.rigs.iter().take(SHOWN) {
        let size = human_size(rig.size as u64);
        meta.push(kv(&rig.name, format!("{size} · {} and {} channels", rig.first.len(), rig.second.len())));
    }
    if dict.rigs.len() > SHOWN {
        meta.push(note(format!("… and {} more", dict.rigs.len() - SHOWN)));
    }
    meta.push(note("What a rig computes is not understood yet; its two lists name what it works on."));
    Ok(meta)
}

/// A GTA VI filter dictionary (`.#fd`): its animation filters and how many tracks each names.
fn filter_facts(res: &rage_resource::Resource) -> Result<Meta, String> {
    const SHOWN: usize = 60;
    let dict = rage_formats::anim::filter6::parse(res).map_err(|e| e.to_string())?;
    let mut meta = vec![kv("Format", "Animation filters (GTA VI)"), kv("Filters", dict.filters.len())];
    meta.extend(dict.filters.iter().take(SHOWN).map(|f| kv(&f.name, format!("{} tracks", f.entries.len()))));
    if dict.filters.len() > SHOWN {
        meta.push(note(format!("… and {} more", dict.filters.len() - SHOWN)));
    }
    Ok(meta)
}

/// GTA VI vertex buffers on their own (`.#vert`): how many vertices, and where they lie.
fn vertex_facts(res: &rage_resource::Resource) -> Result<Meta, String> {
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
fn tangent_facts(res: &rage_resource::Resource) -> Result<Meta, String> {
    let table = rage_formats::model::tangent_lut6::parse(res).map_err(|e| e.to_string())?;
    Ok(vec![
        kv("Format", "Tangent table (GTA VI)"),
        kv("Vertices", grouped(table.vertices.len())),
        note("Four vertex numbers per vertex of a head; what they are used for is not verified."),
    ])
}

/// A GTA VI compute scheme (`.#cps`): the tracks of its two halves.
fn scheme_facts(res: &rage_resource::Resource) -> Result<Meta, String> {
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
fn graph_facts(res: &rage_resource::Resource) -> Result<Meta, String> {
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
fn graph_data_facts(res: &rage_resource::Resource) -> Result<Meta, String> {
    let data = rage_formats::anim::compute_graph6::parse_data(res).map_err(|e| e.to_string())?;
    Ok(vec![
        kv("Format", "Compute graph data (GTA VI)"),
        kv("Key", format!("{:016x}", data.key)),
        kv("Data", human_size(data.data.len() as u64)),
        note("The data is not understood yet. Its program is in the .#cg with the same key."),
    ])
}

/// A GTA VI MoVE network (`.mrf`): its version and the names it lists.
fn move_facts(data: Result<Vec<u8>, String>) -> Meta {
    let network = data.and_then(|d| rage_formats::anim::move6::parse(&d).map_err(|e| e.to_string()));
    match network {
        Ok(n) => vec![
            kv("Format", "MoVE network (GTA VI)"),
            kv("Version", n.version),
            kv("Name", rage_formats::names::value(n.name_hash)),
            kv("Names listed", format!("{}, {} and {}", n.first.len(), n.second.len(), n.third.len())),
            kv("First node", format!("kind {}", n.root_kind)),
            note("Only the start of the network is read; its nodes are not understood yet."),
        ],
        Err(e) => vec![kv("Error", e)],
    }
}

/// A GTA VI secondary motion asset map (`.#smam`): its assets and the files they name.
fn asset_map_facts(res: &rage_resource::Resource) -> Result<Meta, String> {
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
fn secondary_facts(res: &rage_resource::Resource) -> Result<Meta, String> {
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
fn spatial_facts(res: &rage_resource::Resource) -> Result<Meta, String> {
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
fn identity_facts(res: &rage_resource::Resource) -> Result<Meta, String> {
    let identity = rage_formats::anim::fid6::parse(res).map_err(|e| e.to_string())?;
    Ok(vec![
        kv("Format", "Facial identity (GTA VI)"),
        kv("Base head", format!("{:08x}", identity.base)),
        kv("Data", human_size(identity.words as u64 * 4)),
        note("The data of a face is not understood yet."),
    ])
}

/// A GTA VI script (`.#script`): its sizes and the scripts it builds on.
fn script_facts(res: &rage_resource::Resource) -> Result<Meta, String> {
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
    // The first import is an empty record.
    let imports: Vec<String> =
        script.imports.iter().filter(|i| i.name_hash != 0).map(|i| rage_formats::names::value(i.name_hash)).collect();
    name_list(&mut meta, "Builds on scripts", &imports);
    meta.push(note(
        "The code of GTA VI scripts is not understood yet, so there is no disassembly and no list of texts.",
    ));
    Ok(meta)
}

/// A GTA VI particle dictionary (`.#pt`): its rules by name.
fn particle_facts(res: &rage_resource::Resource) -> Result<Meta, String> {
    let p = rage_formats::pt6::parse(res).map_err(|e| e.to_string())?;
    let mut meta = vec![kv("Format", "Particle dictionary (GTA VI)"), kv("Name", &p.name)];
    name_list(&mut meta, "Effects", &p.effects);
    name_list(&mut meta, "Emitters", &p.emitters);
    name_list(&mut meta, "Particle rules", &p.particles);
    meta.push(kv("Models used", p.models.len()));
    if !p.errors.is_empty() {
        meta.push(kv("Unreadable parts", p.errors.len()));
    }
    Ok(meta)
}

/// The motions of a GTA VI motion dictionary (`.#pm`): their names and lengths.
fn rpf9_motions(rpf: &rage_rpf::Rpf9, i: usize) -> Meta {
    const SHOWN: usize = 40;
    let dict = match crate::anim::rpf9_motions(rpf, i) {
        Ok(dict) => dict,
        Err(e) => return vec![kv("Error", format!("{e:#}"))],
    };
    let mut meta = vec![kv("Format", "Motion dictionary (GTA VI)"), kv("Motions", dict.motions.len())];
    meta.extend(dict.motions.iter().take(SHOWN).map(|m| kv(&m.name, format!("{:.2} s", m.duration))));
    if dict.motions.len() > SHOWN {
        meta.push(note(format!("… and {} more", dict.motions.len() - SHOWN)));
    }
    meta.push(note("Motions are listed, not played: what they hold besides their name and length is not known."));
    meta
}
