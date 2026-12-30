use super::super::layers::PrimitiveKind;
use super::*;

const TWO_LAYERS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<RDR2Bounds type="Composite" version="2">
 <BoxMin x="0" y="0" z="0" />
 <BoxMax x="12" y="2" z="2" />
 <Bounds>
  <Item type="GeometryBVH" version="2">
   <BoxMin x="9.995" y="-0.005" z="-0.005" />
   <BoxMax x="12.005" y="2.005" z="0.005" />
   <TypeFlags>CF_MAP_TYPE_MOVER, CF_MAP_TYPE_HORSE, CF_COVER_TYPE, CF_MAP_TYPE_VEHICLE</TypeFlags>
   <IncludeFlags>CF_CAMERA_TEST, 0x1</IncludeFlags>
   <Materials>
    <Item>
     <Name>ROCK</Name>
     <RoomID value="4" />
     <Flags>FLAG_NOT_COVER</Flags>
    </Item>
    <Item>
     <Name>WOOD_SOLID_MEDIUM</Name>
     <PedDens value="3" />
     <Unk value="1024" />
    </Item>
   </Materials>
   <Vertices>
-1, -1, 0
1, -1, 0
1, 1, 0
-1, 1, 0
   </Vertices>
   <Polygons>
Tri 0 0 1 2
Tri 1 0 2 3
   </Polygons>
  </Item>
  <Item type="GeometryBVH" version="2">
   <BoxMin x="0" y="0" z="0" />
   <BoxMax x="1" y="1" z="1" />
   <TypeFlags>CF_MAP_TYPE_CAMERA</TypeFlags>
   <IncludeFlags>CF_CAMERA_TEST</IncludeFlags>
   <Vertices>
-0.5, -0.5, 0
0.5, -0.5, 0
0.5, 0.5, 0
   </Vertices>
   <Polygons>
Tri 0 0 1 2
   </Polygons>
  </Item>
 </Bounds>
</RDR2Bounds>"#;

#[test]
fn the_layers_of_a_composite_are_read() {
    let layers = layers_from_xml(TWO_LAYERS).unwrap();
    assert_eq!(layers.len(), 2);
    let first = &layers[0];
    assert_eq!((first.type_flags, first.include_flags), (0x3C, 0x40_0001));
    assert_eq!(first.mesh.indices, vec![0, 1, 2, 0, 2, 3]);
    assert_eq!(first.mesh.materials, vec![Some(0), Some(1)]);
    assert_eq!(first.materials.len(), 2);
    assert_eq!((first.materials[0].hash, first.materials[0].room, first.materials[0].flags), (0x744B, 4, 0x10));
    assert_eq!(
        (first.materials[1].hash, first.materials[1].ped_density, first.materials[1].unknown),
        (0x7E5E, 3, 1024)
    );
    assert_eq!((layers[1].type_flags, layers[1].include_flags), (1 << 35, 0x40_0000));
    assert!(layers[1].materials.is_empty());
}

#[test]
fn vertices_are_moved_from_the_centre_of_the_box() {
    let layers = layers_from_xml(TWO_LAYERS).unwrap();
    assert_eq!(layers[0].mesh.positions[0], [10.0, 0.0, 0.0]);
    assert_eq!(layers[0].mesh.positions[2], [12.0, 2.0, 0.0]);
    assert_eq!(layers[1].mesh.positions[0], [0.0, 0.0, 0.5]);
}

#[test]
fn a_vertex_word_that_is_not_a_number_is_an_error() {
    let xml = TWO_LAYERS.replace("-1, -1, 0\n1, -1, 0", "-1, abc, -1, -1\n1, -1, 0");
    let err = layers_from_xml(&xml).err().unwrap().to_string();
    assert!(err.contains("vertex 0"), "{err}");
}

#[test]
fn primitives_are_read_with_their_vertices_and_radius() {
    let xml = TWO_LAYERS.replace("Tri 1 0 2 3", "Box 1 0 1 2 3\nSph 0 1 0.5\nCap 0 0 2 0.25\nCyl 1 1 3 2");
    let p = &layers_from_xml(&xml).unwrap()[0].primitives;
    let kinds: Vec<_> = p.iter().map(|p| (p.kind, p.points().to_vec(), p.radius, p.material)).collect();
    assert_eq!(
        kinds,
        [
            (PrimitiveKind::Box, vec![0, 1, 2, 3], 0.0, 1),
            (PrimitiveKind::Sphere, vec![1], 0.5, 0),
            (PrimitiveKind::Capsule, vec![0, 2], 0.25, 0),
            (PrimitiveKind::Cylinder, vec![1, 3], 2.0, 1),
        ]
    );
}

#[test]
fn a_number_names_a_material_by_its_hash() {
    let xml = TWO_LAYERS.replace("<Name>ROCK</Name>", "<Name>29771</Name>");
    assert_eq!(layers_from_xml(&xml).unwrap()[0].materials[0].hash, 29771);
}

#[test]
fn what_cannot_be_written_is_refused() {
    let err = |xml: &str| layers_from_xml(xml).err().unwrap().to_string();
    assert!(err(&TWO_LAYERS.replace("Tri 1 0 2 3", "Box 1 0 2 3")).contains("words"));
    assert!(err(&TWO_LAYERS.replace("Tri 1 0 2 3", "Plane 1 0 2 3")).contains("Plane"));
    assert!(err(&TWO_LAYERS.replace("Tri 1 0 2 3", "Tri 1 0 2 9")).contains("polygon 1"));
    assert!(err(&TWO_LAYERS.replace("Tri 1 0 2 3", "Tri 5 0 2 3")).contains("material"));
    assert!(err(&TWO_LAYERS.replace("CF_MAP_TYPE_CAMERA", "CF_MAP_TYPE_WHATEVER")).contains("CF_MAP_TYPE_WHATEVER"));
    assert!(
        err(&TWO_LAYERS
            .replace("GeometryBVH\" version=\"2\">\n   <BoxMin x=\"0\"", "Box\" version=\"2\">\n   <BoxMin x=\"0\""))
        .contains("Box")
    );
    assert!(err(&TWO_LAYERS.replace("RoomID value=\"4\"", "RoomID value=\"40\"")).contains("RoomID"));
    assert!(err("<Other/>").contains("RDR2Bounds"));
    assert!(err("<RDR2Bounds type=\"Composite\"><Bounds/></RDR2Bounds>").contains("no bounds"));
    assert!(err("not xml").contains("XML"));
    assert!(err(&TWO_LAYERS.replace("Tri 1 0 2 3", "Sph 0 0 -5")).contains("negative radius"));
}

#[test]
fn a_single_bound_is_one_layer() {
    let one =
        TWO_LAYERS.split("<Item type=\"GeometryBVH\" version=\"2\">").nth(2).unwrap().split("</Item>").next().unwrap();
    let xml = format!("<RDR2Bounds type=\"GeometryBVH\"{}</RDR2Bounds>", one.replacen("   <BoxMin", ">\n<BoxMin", 1));
    assert_eq!(layers_from_xml(&xml).unwrap().len(), 1);
}
