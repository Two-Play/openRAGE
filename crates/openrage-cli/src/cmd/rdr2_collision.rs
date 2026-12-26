//! The rewrite check of Red Dead Redemption 2 collision files: `rpf8 --collisions --rebuild`.

use openrage_app::obj::rdr2::verify_collision;
use rage_formats::ybn_write::{self, CollisionMesh};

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

/// What a layer is, to compare it before and after: its flags, and its triangles' materials (sorted).
fn layer_key(l: &ybn_write::Layer) -> (u64, u64, Vec<[u8; 8]>) {
    let table = |m: Option<u8>| l.materials.get(usize::from(m.unwrap_or(0))).copied().unwrap_or_default();
    let mut mats: Vec<[u8; 8]> = l.mesh.materials.iter().map(|&m| table(m).to_bytes()).collect();
    mats.sort_unstable();
    (l.type_flags, l.include_flags, mats)
}

/// Writes a composite anew from its own layers (flags, materials, triangles) and checks they come back.
fn check_layers(res: &rage_resource::Resource) -> Result<(), String> {
    let text = |e: rage_resource::ResourceError| e.to_string();
    // Files with primitives, moved bounds or a lone bound as root have no layers to write.
    let Ok(layers) = ybn_write::read_layers_rdr2(res) else { return Ok(()) };
    let written = ybn_write::replace_collision_layers_rdr2(res, &layers, None).map_err(text)?;
    verify_collision(&written).map_err(|e| format!("{e:#}"))?;
    let back = ybn_write::read_layers_rdr2(&written).map_err(text)?;
    let keys = |ls: &[ybn_write::Layer]| {
        let mut k: Vec<_> = ls.iter().map(layer_key).collect();
        k.sort_unstable();
        k
    };
    if keys(&layers) != keys(&back) {
        return Err("the layers written are not the layers read".into());
    }
    Ok(())
}

/// Checks the hierarchies of the file's own bounds, then writes the file anew from its own triangles.
pub(crate) fn rewrite_check(res: &rage_resource::Resource) -> Result<Rewrite, String> {
    let text = |e: rage_resource::ResourceError| e.to_string();
    for b in ybn_write::bvh_bounds_rdr2(res) {
        ybn_write::check_bvh_rdr2(res, b).map_err(text)?;
    }
    let (d, stats) = rage_formats::ybn::parse_rdr2(res).map_err(text)?;
    if nothing_to_rewrite(res, &stats) {
        return Ok(Rewrite::Skipped);
    }
    let written = ybn_write::replace_collision_rdr2(res, &own_triangles(&d), None).map_err(text)?;
    let back = verify_collision(&written).map_err(|e| format!("{e:#}"))?;
    if back.triangles != stats.triangles {
        return Err(format!("{} triangles written, {} read back", stats.triangles, back.triangles));
    }
    check_layers(res)?;
    Ok(Rewrite::Same)
}
