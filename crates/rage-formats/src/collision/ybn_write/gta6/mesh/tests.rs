use super::super::tests::{collision, strip, two};
use super::*;
use crate::bn6::{parse_parts, part_name};
use crate::ybn::MATERIAL_BASE;

/// The triangles of bound `i` as an export has them.
fn exported(res: &Resource, i: usize) -> Vec<Triangle> {
    let (parts, _) = parse_parts(&res.system).unwrap();
    let (_, d) = parts.into_iter().find(|(name, _)| *name == part_name(i)).unwrap();
    let mut out = Vec::new();
    for m in &d.meshes {
        let material = Some((d.shaders[usize::from(m.shader)].name_hash - MATERIAL_BASE) as u16);
        for t in m.indices.as_chunks::<3>().0 {
            out.push(Triangle { corners: t.map(|v| m.positions[v as usize]), material });
        }
    }
    out
}

fn mesh(res: &Resource, i: usize) -> (Layer, Groups) {
    items(&to_xml(res).unwrap()).unwrap().0.remove(i).mesh.unwrap()
}

/// The full material and the group of each triangle whose corners lie in `x` (from, to).
fn values(res: &Resource, i: usize, x: (f32, f32)) -> Vec<(BoundMaterial, u16)> {
    let (layer, groups) = mesh(res, i);
    let m = &layer.mesh;
    let inside = |t: &[u32; 3]| t.iter().all(|&v| (x.0 - 0.01..x.1 + 0.01).contains(&m.positions[v as usize][0]));
    let triangles = m.indices.as_chunks::<3>().0.iter().enumerate().filter(|(_, t)| inside(t));
    triangles.map(|(k, _)| (layer.materials[usize::from(m.materials[k].unwrap())], groups.of[k])).collect()
}

fn refused(result: Result<Replaced, ResourceError>, why: &str) {
    let Err(e) = result else { panic!("not refused") };
    assert!(e.to_string().contains(why), "{e}");
}

#[test]
fn an_export_that_did_not_change_changes_nothing() {
    for res in [two(false), two(true), collision(&[strip(6, 0.0)], false, false)] {
        let bounds = mesh_bounds(&res).unwrap();
        let all: BTreeMap<_, _> = bounds.iter().map(|&i| (i, exported(&res, i))).collect();
        let count: usize = all.values().map(Vec::len).sum();
        let done = with_triangles(&res, &all).unwrap();
        assert!(done.file.is_none());
        assert_eq!((done.kept, done.new, done.gone), (count, 0, 0));
    }
}

#[test]
fn a_moved_corner_changes_only_its_bound() {
    let res = two(true);
    let mut new = exported(&res, 0);
    let count = new.len();
    new[3].corners[1][2] += 0.5;
    let moved = new[3];
    let done = with_triangles(&res, &BTreeMap::from([(0, new)])).unwrap();
    assert_eq!((done.kept, done.new, done.gone), (count - 1, 1, 1));
    let file = done.file.unwrap();
    assert_eq!(mesh(&file, 1), mesh(&res, 1));
    assert_eq!(mesh(&file, 0).0.primitives.len(), 1, "the capsule stays");
    assert_eq!(values(&file, 0, (0.0, 6.0)).len(), count);
    let there = exported(&file, 0);
    assert!(there.iter().any(|t| same_corners(&t.corners, &moved.corners, 0.001) && t.material == moved.material));
}

#[test]
fn a_new_triangle_takes_what_the_nearest_one_has() {
    let res = two(false);
    let mut new = exported(&res, 0);
    let corners = [[20.0, 0.0, 0.0], [21.0, 0.0, 0.0], [21.0, 1.0, 0.0]];
    new.push(Triangle { corners, material: Some(0x1084) });
    let file = with_triangles(&res, &BTreeMap::from([(0, new)])).unwrap().file.unwrap();
    let (layer, groups) = mesh(&res, 0);
    let first_half = values(&file, 0, (20.0, 21.0));
    // Of the last two triangles of that material the first has its middle farther along x.
    let last = layer.mesh.materials.iter().rposition(|m| *m == Some(0)).unwrap() - 1;
    assert_eq!(first_half, [(layer.materials[0], groups.of[last])]);
}

#[test]
fn a_material_of_another_bound_keeps_its_values_and_an_unknown_one_is_made() {
    let mut other = strip(3, 10.0);
    other.0.materials[0] = BoundMaterial { hash: 0x2000, room: 9, ..BoundMaterial::default() };
    let res = collision(&[strip(6, 0.0), other], true, false);
    let mut new = exported(&res, 0);
    new[0].material = Some(0x2000);
    new[1].material = Some(0x3000);
    new[2].material = None;
    let done = with_triangles(&res, &BTreeMap::from([(0, new)])).unwrap();
    assert_eq!((done.new, done.gone), (2, 2), "one without a material is the one that is there");
    let materials = mesh(&done.file.unwrap(), 0).0.materials;
    assert_eq!(materials.len(), 4);
    assert!(materials.iter().any(|m| m.hash == 0x2000 && m.room == 9));
    assert!(materials.iter().any(|m| *m == BoundMaterial { hash: 0x3000, ..BoundMaterial::default() }));
}

#[test]
fn a_bound_that_is_moved_takes_triangles_where_they_are_seen() {
    let mut res = two(true);
    let transforms = Composite::read(&res).unwrap().transforms;
    let at = (transforms - super::super::SYS) as usize + 64 + 48;
    res.system[at..at + 4].copy_from_slice(&100f32.to_le_bytes());
    let mut new = exported(&res, 1);
    assert!(new.iter().flat_map(|t| t.corners).all(|c| c[0] >= 100.0));
    assert!(with_triangles(&res, &BTreeMap::from([(1, new.clone())])).unwrap().file.is_none());
    let old = mesh(&res, 1);
    new.truncate(4);
    let (layer, _) = mesh(&with_triangles(&res, &BTreeMap::from([(1, new)])).unwrap().file.unwrap(), 1);
    assert_eq!(layer.mesh.indices.len(), 12);
    assert!(layer.mesh.positions.len() < old.0.mesh.positions.len());
    assert!(layer.mesh.positions.iter().all(|p| p[0] < 10.0), "in the place of the bound");
}

#[test]
fn what_cannot_be_written_is_refused() {
    let res = two(false);
    let some = exported(&res, 0);
    refused(with_triangles(&res, &BTreeMap::from([(7, some.clone())])), "no bound 7");
    let mut broken = strip(6, 0.0);
    broken.1.of.clear();
    let old = Old::new(&broken, &math::IDENTITY).unwrap();
    let all: Vec<_> = old.triangles.iter().map(|&corners| Triangle { corners, material: None }).collect();
    assert!(replaced(&broken, &math::IDENTITY, &all, &[]).unwrap().0.is_none(), "nothing changed");
    let Err(e) = replaced(&broken, &math::IDENTITY, &all[1..], &[]) else { panic!("not refused") };
    assert!(e.to_string().contains("group"), "{e}");
}
