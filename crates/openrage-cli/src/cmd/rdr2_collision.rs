//! `replace-model` for Red Dead Redemption 2 collision files (`.ybn`), and the rewrite check of
//! `rpf8 --collisions --rebuild`.

use crate::*;

use rage_formats::ybn_write::{self, CollisionMesh};

use super::edit::ReplaceOptions;
use super::rdr2_model::read_template;

/// Refuses what the Red Dead Redemption 2 collision writer cannot do.
fn check_options(o: &ReplaceOptions) -> Result<()> {
    if !o.lods.is_empty() || o.collision.is_some() || o.drawable.is_some() {
        bail!("--lod, --collision and --drawable do not apply to a collision file (.ybn)");
    }
    if o.mods {
        bail!(
            "--mods is not available for Red Dead Redemption 2 yet: write the file with --out and put it in lml/replace"
        );
    }
    Ok(())
}

/// The OBJ as a collision. Collision materials have no names for Red Dead Redemption 2 yet: an OBJ material named
/// by a number (`12`) gets that material type, others the original's first.
fn collision_of_obj(meshes: &[openrage_app::obj::ObjMesh]) -> CollisionMesh {
    let mut out = CollisionMesh::default();
    for m in meshes {
        let base = out.positions.len() as u32;
        out.positions.extend_from_slice(&m.positions);
        out.indices.extend(m.indices.iter().map(|i| i + base));
        let material = m.material.trim().parse::<u8>().ok();
        out.materials.extend(std::iter::repeat_n(material, m.indices.len() / 3));
    }
    out
}

/// A written collision, read back: its bounds checked as the game's own are.
fn verify_written(res: &rage_resource::Resource) -> Result<rage_formats::ybn::Stats> {
    for b in ybn_write::bvh_bounds_rdr2(res) {
        ybn_write::check_bvh_rdr2(res, b).context("the written collision")?;
    }
    let (_, stats) = rage_formats::ybn::parse_rdr2(res).context("the written collision does not read back")?;
    Ok(stats)
}

/// The donor: a loose RSC8 file, else a path in the game.
fn read_donor(game_dir: &Path, donor: &str, keys: Option<Arc<GtaVKeys>>) -> Result<rage_resource::Resource> {
    let loose = Path::new(donor);
    let node = if loose.is_file() {
        Node::PlainFile(loose.to_path_buf())
    } else {
        rage_mods::resolve(game_dir, donor, keys)?.0
    };
    let res = read_template(node, donor)?.1;
    if !ybn_write::can_donate_rdr2(&res) {
        bail!("{donor} has no triangle mesh collision to copy the structure from");
    }
    Ok(res)
}

/// The collision of the OBJ file.
fn read_collision(obj: &Path) -> Result<CollisionMesh> {
    let text = fs::read_to_string(obj).with_context(|| format!("reading {}", obj.display()))?;
    let meshes = openrage_app::obj::read(&text).with_context(|| format!("reading {}", obj.display()))?;
    Ok(collision_of_obj(&meshes))
}

/// The written resource as a file like `file`, read back and checked, then saved to `out`.
fn save(file: &[u8], written: &rage_resource::Resource, out: &Path) -> Result<()> {
    let bytes = rage_rpf::rpf8::resource_file_with_pages(file, written).context("building the resource file")?;
    let back = rage_rpf::rpf8::parse_resource_file(&bytes).context("the written file does not read back")?;
    let stats = verify_written(&back)?;
    outln!("collision: {} triangles, {} vertices", stats.triangles, stats.vertices);
    fs::write(out, &bytes).with_context(|| format!("writing {}", out.display()))?;
    outln!("Saved {} ({})", out.display(), human(bytes.len() as u64));
    Ok(())
}

/// Whether the replacement is a collision XML (layers with flags and named materials) rather than an OBJ.
fn is_xml(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("xml"))
}

/// The layers of a collision XML file.
fn read_layers(xml: &Path) -> Result<Vec<ybn_write::Layer>> {
    let text = fs::read_to_string(xml).with_context(|| format!("reading {}", xml.display()))?;
    ybn_write::layers_from_xml(&text).with_context(|| format!("reading {}", xml.display()))
}

/// What each written layer is, one line each.
fn show_layers(res: &rage_resource::Resource) {
    use ybn_write::{FlagSet, flag_names};
    for (i, (type_flags, include)) in ybn_write::layer_flags_rdr2(res).into_iter().enumerate() {
        outln!(
            "layer {i}: {} | collides with {}",
            flag_names(type_flags, FlagSet::Type),
            flag_names(include, FlagSet::Include)
        );
    }
}

/// The template with its collision replaced by the one in `obj` (layers if it is an xml, else a model).
fn write_collision(
    template: &rage_resource::Resource,
    obj: &Path,
    donor: Option<&rage_resource::Resource>,
) -> Result<rage_resource::Resource> {
    Ok(if is_xml(obj) {
        ybn_write::replace_collision_layers_rdr2(template, &read_layers(obj)?, donor)?
    } else {
        ybn_write::replace_collision_rdr2(template, &read_collision(obj)?, donor)?
    })
}

pub(crate) fn replace_rdr2_collision(
    game_dir: &Path,
    node: Node,
    (vpath, obj): (&str, &Path),
    o: &ReplaceOptions,
    keys: Option<Arc<GtaVKeys>>,
) -> Result<()> {
    check_options(o)?;
    let donor = o.donor.map(|d| read_donor(game_dir, d, keys)).transpose()?;
    let Some(out) = o.out else { bail!("--out is needed") };
    let (file, template) = read_template(node, vpath)?;
    let written = write_collision(&template, obj, donor.as_ref())?;
    save(&file, &written, out)?;
    show_layers(&written);
    Ok(())
}

/// What the rewrite check made of a collision file.
pub(crate) enum Rewrite {
    /// Written anew from its own triangles, and read back the same.
    Same,
    /// Nothing to write from: no triangle mesh, primitives, or too many triangles or vertices.
    Skipped,
}

/// The triangles of a collision as the writer takes them (material types per triangle).
fn own_triangles(d: &rage_formats::drawable::Drawable) -> CollisionMesh {
    let mut out = CollisionMesh::default();
    for m in &d.meshes {
        let base = out.positions.len() as u32;
        out.positions.extend_from_slice(&m.positions);
        out.indices.extend(m.indices.iter().map(|i| i + base));
        let material = d.shaders[m.shader as usize].name_hash.wrapping_sub(rage_formats::ybn::MATERIAL_BASE);
        out.materials.extend(std::iter::repeat_n(u8::try_from(material).ok(), m.indices.len() / 3));
    }
    out
}

/// Whether there is nothing the writer could write the file anew from.
fn nothing_to_rewrite(res: &rage_resource::Resource, stats: &rage_formats::ybn::Stats) -> bool {
    let too_big = stats.triangles.max(stats.vertices) > ybn_write::MAX_TRIANGLES;
    stats.primitives > 0 || stats.triangles == 0 || too_big || !ybn_write::can_donate_rdr2(res)
}

/// A polygon of a layer as it is compared: its type, material and radius, then where its vertices are.
type Shape = ((u8, [u8; 8], u32), Vec<[f32; 3]>);

/// What a layer is besides where its polygons are: flags, margin, and each polygon's type, material and radius.
type LayerKey = (u64, u64, u32, Vec<(u8, [u8; 8], u32)>);

fn shapes(l: &ybn_write::Layer) -> Vec<Shape> {
    let table = |m: u8| l.materials.get(usize::from(m)).copied().unwrap_or_default().to_bytes();
    let at = |v: &u32| l.mesh.positions[*v as usize];
    let triangles = l.mesh.indices.as_chunks::<3>().0.iter().zip(&l.mesh.materials);
    let mut out: Vec<Shape> =
        triangles.map(|(t, m)| ((0, table(m.unwrap_or(0)), 0), t.iter().map(at).collect())).collect();
    out.extend(
        l.primitives
            .iter()
            .map(|p| ((p.kind as u8, table(p.material), p.radius.to_bits()), p.points().iter().map(at).collect())),
    );
    out.sort_by(|a, b| a.0.cmp(&b.0).then(a.1[0][0].total_cmp(&b.1[0][0])));
    out
}

fn layer_key(l: &ybn_write::Layer, shapes: &[Shape]) -> LayerKey {
    (l.type_flags, l.include_flags, l.margin.to_bits(), shapes.iter().map(|s| s.0).collect())
}

/// How far apart two polygons of as many vertices are, coordinate by coordinate.
fn apart(a: &[[f32; 3]], b: &[[f32; 3]]) -> f32 {
    a.iter().flatten().zip(b.iter().flatten()).fold(0.0, |d, (x, y)| d.max((x - y).abs()))
}

/// The polygons of `b` in the same place as `x`, the nearest first.
fn near(x: &Shape, b: &[Shape], tolerance: f32) -> Vec<usize> {
    // The first of `b` with the same key that is not too far left.
    let from = b.partition_point(|y| y.0.cmp(&x.0).then(y.1[0][0].total_cmp(&(x.1[0][0] - tolerance))).is_lt());
    let mut found: Vec<(f32, usize)> = (from..b.len())
        .take_while(|&j| b[j].0 == x.0 && b[j].1[0][0] <= x.1[0][0] + tolerance)
        .map(|j| (apart(&x.1, &b[j].1), j))
        .filter(|c| c.0 <= tolerance)
        .collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.into_iter().map(|c| c.1).collect()
}

/// Gives `i` one of its `candidates`, moving others to another of theirs where that frees one.
fn assign(i: usize, candidates: &[Vec<usize>], owner: &mut [Option<usize>], seen: &mut [bool]) -> bool {
    if let Some(&free) = candidates[i].iter().find(|&&j| owner[j].is_none()) {
        owner[free] = Some(i);
        return true;
    }
    for &j in &candidates[i] {
        if std::mem::replace(&mut seen[j], true) {
            continue;
        }
        if owner[j].is_some_and(|other| assign(other, candidates, owner, seen)) {
            owner[j] = Some(i);
            return true;
        }
    }
    false
}

/// Whether each polygon of `a` has one of `b` of its own in the same place (both sorted by [`shapes`]).
/// Small polygons lie within the tolerance of their neighbours too, so the pairs are found all together.
fn same_places(a: &[Shape], b: &[Shape], tolerance: f32) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let candidates: Vec<Vec<usize>> = a.iter().map(|x| near(x, b, tolerance)).collect();
    let (mut owner, mut seen) = (vec![None; b.len()], vec![false; b.len()]);
    (0..a.len()).all(|i| {
        seen.fill(false);
        assign(i, &candidates, &mut owner, &mut seen)
    })
}

/// How far a vertex may move: writing quantizes it anew, to 65534 steps across the bound.
fn tolerance(l: &ybn_write::Layer) -> f32 {
    let extent = (0..3).map(|k| {
        let (lo, hi) = l.mesh.positions.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p[k]), hi.max(p[k])));
        hi - lo
    });
    let largest = l.mesh.positions.iter().flatten().fold(0.0f32, |m, v| m.max(v.abs()));
    let radius = l.primitives.iter().fold(0.0f32, |m, p| m.max(p.radius));
    (extent.fold(0.0, f32::max) + 2.0 * radius) / 32767.0 + largest * 4.0 * f32::EPSILON + 1e-5
}

/// Whether two sets of layers are the same, in any order.
fn same_layers(a: &[ybn_write::Layer], b: &[ybn_write::Layer]) -> bool {
    let mut rest: Vec<(LayerKey, Vec<Shape>)> = b
        .iter()
        .map(|l| {
            let s = shapes(l);
            (layer_key(l, &s), s)
        })
        .collect();
    a.len() == b.len()
        && a.iter().all(|l| {
            let s = shapes(l);
            let key = layer_key(l, &s);
            let found = rest.iter().position(|(k, t)| *k == key && same_places(&s, t, tolerance(l)));
            found.map(|i| rest.swap_remove(i)).is_some()
        })
}

/// Writes the file's collision as XML, reads that back and writes it into the file: the layers (flags, materials,
/// polygons) come back.
fn check_xml(res: &rage_resource::Resource) -> Result<(), String> {
    let text = |e: rage_resource::ResourceError| e.to_string();
    let xml = ybn_write::bounds_xml_rdr2(res, rage_resource::Resource::ROOT, "RDR2Bounds").map_err(text)?;
    let layers = ybn_write::layers_from_xml(&xml).map_err(text)?;
    let written = ybn_write::replace_collision_layers_rdr2(res, &layers, None).map_err(text)?;
    verify_written(&written).map_err(|e| format!("{e:#}"))?;
    let original = ybn_write::read_layers_rdr2(res).map_err(text)?;
    let back = ybn_write::read_layers_rdr2(&written).map_err(text)?;
    if !same_layers(&original, &back) {
        return Err("the layers written from the XML are not the layers of the file".into());
    }
    Ok(())
}

/// The collision of a Red Dead Redemption 2 `.ybn` (a loose file, else a path in the game) as XML.
pub(crate) fn cmd_collision_xml(
    game_dir: &Path,
    path: &str,
    out: Option<&Path>,
    keys: Option<Arc<GtaVKeys>>,
) -> Result<()> {
    let loose = Path::new(path);
    let node = if loose.is_file() {
        Node::PlainFile(loose.to_path_buf())
    } else {
        rage_mods::resolve(game_dir, path, keys)?.0
    };
    if !matches!(node, Node::Rpf8File(..) | Node::PlainFile(_)) {
        bail!("{path}: only Red Dead Redemption 2 collisions can be written as XML");
    }
    let res = read_template(node, path)?.1;
    let bounds = ybn_write::bounds_xml_rdr2(&res, rage_resource::Resource::ROOT, "RDR2Bounds")?;
    let xml = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n{bounds}");
    match out {
        Some(file) => {
            fs::write(file, &xml).with_context(|| format!("writing {}", file.display()))?;
            outln!("Wrote {} ({})", file.display(), human(xml.len() as u64));
        }
        None => outln!("{}", xml.trim_end()),
    }
    Ok(())
}

/// Checks the hierarchies of the file's own bounds, then writes the file anew from its own triangles.
pub(crate) fn rewrite_check(res: &rage_resource::Resource) -> Result<Rewrite, String> {
    let text = |e: rage_resource::ResourceError| e.to_string();
    for b in ybn_write::bvh_bounds_rdr2(res) {
        ybn_write::check_bvh_rdr2(res, b).map_err(text)?;
    }
    check_xml(res)?;
    let (d, stats) = rage_formats::ybn::parse_rdr2(res).map_err(text)?;
    if nothing_to_rewrite(res, &stats) {
        return Ok(Rewrite::Skipped);
    }
    let written = ybn_write::replace_collision_rdr2(res, &own_triangles(&d), None).map_err(text)?;
    let back = verify_written(&written).map_err(|e| format!("{e:#}"))?;
    if back.triangles != stats.triangles {
        return Err(format!("{} triangles written, {} read back", stats.triangles, back.triangles));
    }
    Ok(Rewrite::Same)
}
