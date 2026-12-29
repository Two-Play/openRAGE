//! Collision files (`.ybn`) of GTA V and Red Dead Redemption 2 as XML (`openrage xml`), and the check that a GTA V
//! one comes back from it with all it holds.

use crate::*;

use rage_formats::ybn_write::{self, CollisionBound};
use rage_resource::Resource;

/// The collision at `path` (a loose file, else a path in the game) as XML.
pub(crate) fn cmd_collision_xml(
    game_dir: &Path,
    path: &str,
    out: Option<&Path>,
    keys: Option<Arc<GtaVKeys>>,
) -> Result<()> {
    let found = openrage_app::obj::replace::source_or_loose(game_dir, keys, path, false)?;
    let xml = match found.rsc8 {
        Some(_) => {
            let bounds = ybn_write::bounds_xml_rdr2(&found.resource, Resource::ROOT, "RDR2Bounds")?;
            format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n{bounds}")
        }
        None => ybn_write::bounds_xml(&found.resource).with_context(|| format!("writing {path} as XML"))?,
    };
    match out {
        Some(file) => {
            fs::write(file, &xml).with_context(|| format!("writing {}", file.display()))?;
            outln!("Wrote {} ({})", file.display(), human(xml.len() as u64));
        }
        None => outln!("{}", xml.trim_end()),
    }
    Ok(())
}

/// Writes a GTA V collision file, which holds `bounds`, from its own XML: every bound must come back with all it had, the vertices where
/// they were but for rounding.
pub(super) fn check_xml(res: &Resource, bounds: &[CollisionBound]) -> Result<()> {
    let given = ybn_write::bounds_from_xml(&ybn_write::bounds_xml(res)?)?;
    let back = Resource::from_rsc7(&ybn_write::replace_collision_bounds(res, &given, None)?)?;
    for b in ybn_write::bvh_bounds(&back, Resource::ROOT) {
        ybn_write::check_bvh(&back, b).context("the hierarchy written from the XML")?;
    }
    let back = ybn_write::read_bounds(&back)?;
    if bounds.len() != back.len() {
        bail!("{} bounds, {} written from the XML", bounds.len(), back.len());
    }
    for (i, (a, b)) in bounds.iter().zip(&back).enumerate() {
        if let Some(what) = difference(a, b) {
            bail!("bound {i} written from the XML has other {what}");
        }
    }
    Ok(())
}

/// The polygons of a bound in an order of their own; the hierarchy orders them anew.
type Polygons = (Vec<([u32; 3], [bool; 3], u8)>, Vec<(rage_formats::ybn_write::PrimitiveKind, [u32; 4], u32, u8)>);

fn polygons(b: &CollisionBound) -> Polygons {
    let triangles = b.mesh.indices.as_chunks::<3>().0.iter().zip(&b.corner_flags).zip(&b.mesh.materials);
    let mut triangles: Vec<_> = triangles.map(|((t, f), m)| (*t, *f, m.unwrap_or(0))).collect();
    let shapes = b.primitives.iter().map(|p| (p.kind, p.vertices, p.radius.to_bits(), p.material));
    let mut shapes: Vec<_> = shapes.collect();
    triangles.sort_unstable();
    shapes.sort_unstable();
    (triangles, shapes)
}

/// How far a vertex may move: it is written on a grid of 65534 steps across the bound, from a number with seven
/// digits.
fn tolerance(b: &CollisionBound) -> f32 {
    let of = |f: fn(f32, f32) -> f32, k: usize| b.mesh.positions.iter().map(|p| p[k]).reduce(f).unwrap_or(0.0);
    let extent = (0..3).map(|k| of(f32::max, k) - of(f32::min, k)).fold(0.0, f32::max);
    let radius = b.primitives.iter().fold(0.0f32, |m, p| m.max(p.radius));
    let furthest = b.mesh.positions.iter().flatten().fold(0.0f32, |m, v| m.max(v.abs()));
    (extent + 2.0 * radius) / 32767.0 + furthest * 4.0 * f32::EPSILON + 1e-5
}

/// What differs between the bounds, if anything does.
fn difference(a: &CollisionBound, b: &CollisionBound) -> Option<&'static str> {
    // A vertex no polygon has may lie outside the grid.
    let mut used = vec![false; a.mesh.positions.len()];
    let named = a.mesh.indices.iter().chain(a.primitives.iter().flat_map(|p| p.points()));
    named.for_each(|&v| used[v as usize] = true);
    let limit = tolerance(a);
    let near = |p: &[f32; 3], q: &[f32; 3]| p.iter().zip(q).all(|(x, y)| (x - y).abs() <= limit);
    let mut places = a.mesh.positions.iter().zip(&b.mesh.positions).zip(&used);
    let same_places =
        a.mesh.positions.len() == b.mesh.positions.len() && places.all(|((p, q), &used)| !used || near(p, q));
    let checks = [
        ("flags", (a.type_flags, a.include_flags) == (b.type_flags, b.include_flags)),
        ("materials", a.materials == b.materials),
        ("colours", a.vertex_colours == b.vertex_colours && a.material_colours == b.material_colours),
        ("margin, inertia or volume", (a.margin, a.inertia, a.volume) == (b.margin, b.inertia, b.volume)),
        ("polygons", polygons(a) == polygons(b)),
        ("places of its vertices", same_places),
    ];
    checks.into_iter().find(|(_, same)| !same).map(|(what, _)| what)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_difference_of_two_bounds_is_named() {
        let mut a = CollisionBound { margin: 0.005, ..Default::default() };
        a.mesh.positions = vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [9.0; 3]];
        a.mesh.indices = vec![0, 1, 2];
        a.mesh.materials = vec![Some(0)];
        a.corner_flags = vec![[false, true, false]];
        a.materials = vec![Default::default()];
        let changed = |change: fn(&mut CollisionBound)| {
            let mut b = a.clone();
            change(&mut b);
            difference(&a, &b)
        };
        assert_eq!(changed(|_| ()), None);
        // The last vertex belongs to no polygon.
        assert_eq!(changed(|b| b.mesh.positions[3][0] = 0.0), None);
        assert_eq!(changed(|b| b.mesh.positions[1][0] = 1.1), Some("places of its vertices"));
        assert_eq!(changed(|b| b.corner_flags[0][1] = false), Some("polygons"));
        assert_eq!(changed(|b| b.materials[0].flags = 1), Some("materials"));
        assert_eq!(changed(|b| b.vertex_colours = vec![[1; 4]; 4]), Some("colours"));
        assert_eq!(changed(|b| b.include_flags = 1), Some("flags"));
        assert_eq!(changed(|b| b.margin = 0.1), Some("margin, inertia or volume"));
    }
}
