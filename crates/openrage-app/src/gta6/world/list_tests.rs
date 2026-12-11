//! Lists of instances, how far things are seen, and which files are read.

use super::*;

const LISTS: &str = r#"<CMapData>
 <name>hash_00000077</name>
 <streamingExtentsMin x="-90" y="-40" z="-10" />
 <streamingExtentsMax x="60" y="50" z="10" />
 <entitiesExtentsMin x="0" y="0" z="0" />
 <entitiesExtentsMax x="10" y="10" z="10" />
 <entities>
  <Item type="CEntityDef">
   <position x="1" y="2" z="3" />
   <archetypeName>hash_00000001</archetypeName>
   <parentIndex value="1" />
   <lodDist value="-1" />
   <childLodDist value="0" />
   <lodLevel value="0" />
   <hash_84799847 value="-1" />
  </Item>
 </entities>
 <instancedData>
  <PropInstanceList itemType="rage__fwPropInstanceListDef">
   <Item>
    <position x="5" y="5" z="5" />
    <archetypeName>hash_00000002</archetypeName>
    <parentIndex value="-1" />
    <lodDist value="250" />
    <childLodDist value="0" />
    <lodLevel value="1" />
    <hash_84799847 value="0" />
    <InstanceList itemType="x">
     <Item>
      <InstMat>
       1, 0, 0, 7
       0, 1, 0, 8
       0, 0, 1, 9
      </InstMat>
      <Tint value="0" />
     </Item>
    </InstanceList>
   </Item>
   <Item>
    <position x="6" y="6" z="6" />
    <archetypeName>hash_00000003</archetypeName>
    <lodLevel value="5" />
    <hash_84799847 value="0" />
    <InstanceList folded="0" count="2" />
   </Item>
  </PropInstanceList>
 </instancedData>
</CMapData>"#;

fn folded() -> Vec<Vec<u8>> {
    let mut bytes = Vec::new();
    for x in [20.0f32, 30.0] {
        let rows: Rows = [0.0, 1.0, 0.0, x, -1.0, 0.0, 0.0, 2.0, 0.0, 0.0, 1.0, 3.0];
        rows.iter().for_each(|f| bytes.extend(f.to_le_bytes()));
        bytes.extend([0u8; 16]);
    }
    vec![bytes]
}

#[test]
fn lists_of_instances_count_on_from_the_objects() {
    let map = read_map_with(LISTS, &folded());
    let [object, list, alone] = &map.entries[..] else { panic!("three entries") };
    // Named by place: the object's parent is the first list, in the same file.
    assert_eq!((object.level, object.parent, object.object.far), (0, Some((0x77, 1)), 0.0));
    assert_eq!((list.level, list.parent, list.object.far), (1, None, 250.0));
    assert_eq!(list.object.instances, [[1.0, 0.0, 0.0, 7.0, 0.0, 1.0, 0.0, 8.0, 0.0, 0.0, 1.0, 9.0]]);
    assert!(list.is_listed() && !alone.is_listed());
    assert_eq!(alone.object.instances.len(), 2);
    assert_eq!(alone.object.instances[1][3], 30.0);
    // The game's box is 90 m wider at most.
    assert_eq!(map.margin, 90.0);
    assert!(map.is_streamed());
}

#[test]
fn instances_that_are_only_counted_without_their_bytes_are_none() {
    let map = read_map(LISTS);
    assert!(map.entries[2].object.instances.is_empty());
}

#[test]
fn an_instance_stands_where_its_rows_say() {
    let object =
        Object { model: 1, instances: folded().remove(0).chunks(64).map(rows_of).collect(), ..Object::default() };
    let mut places = Vec::new();
    object.places(&mut places);
    // The x axis points along y: turned a quarter, as the rows say.
    assert_eq!(places[0][..4], [0.0, 1.0, 0.0, 0.0]);
    assert_eq!(places[0][4..8], [-1.0, 0.0, 0.0, 0.0]);
    assert_eq!(places.iter().map(|m| [m[12], m[13], m[14]]).collect::<Vec<_>>(), [[20.0, 2.0, 3.0], [30.0, 2.0, 3.0]]);
}

fn rows_of(bytes: &[u8]) -> Rows {
    std::array::from_fn(|k| f32::from_le_bytes(bytes[k * 4..k * 4 + 4].try_into().unwrap()))
}

fn kinds() -> Map {
    Map { far: HashMap::from([(1, 40.0)]), assets: HashMap::from([(3, 33)]), ..Map::default() }
}

#[test]
fn what_the_file_does_not_say_the_kind_does() {
    let map = kinds();
    let object = |model, far| Object { model, far, ..Object::default() };
    assert_eq!(map.settled(object(1, 0.0)).far, 40.0);
    assert_eq!(map.settled(object(1, 90.0)).far, 90.0);
    assert_eq!(map.settled(object(2, 0.0)).far, 0.0);
    assert_eq!(map.settled(object(3, 0.0)).model, 33);
}

#[test]
fn a_file_gives_its_nodes_and_how_far_their_objects_are_seen() {
    let (file, nodes, seen) = file_part(&kinds(), "a.rpf/b.#map".into(), read_map_with(LISTS, &folded()));
    let file = file.expect("read when near");
    assert_eq!((file.path.as_str(), file.margin), ("a.rpf/b.#map", 90.0));
    // Only the list that stands for objects is a node; its places stay in the file.
    let [node] = &nodes[..] else { panic!("one node") };
    assert_eq!((node.key, node.level, node.listed, node.object.far), ((0x77, 1), 1, true, 250.0));
    assert!(node.object.instances.is_empty());
    assert_eq!(seen, [((0x77, 1), 40.0)]);
    let mut nodes = nodes;
    settle_reach(&mut nodes, seen);
    assert_eq!(nodes[0].reach, 40.0);
}

fn listed_lod() -> Lod {
    let mut list = Node { key: (1, 0), parent: None, level: 1, reach: 40.0, listed: true, object: Object::default() };
    list.object.model = 2;
    list.object.far = 250.0;
    let children = [1, 2].into_iter().map(|m| (m, (String::new(), 0))).collect();
    Lod::new(Path::new(""), Arc::new(Map { nodes: vec![list], children, ..Map::default() }), HashMap::new())
}

fn drawn(lod: &Lod, eye: f32, close: &Close) -> Vec<(u32, usize)> {
    let cut = lod.cut(&[eye, 0.0, 0.0], 1.0, &|_| true, &|_| false, std::iter::once(close));
    let mut drawn: Vec<(u32, usize)> = cut.draw.iter().map(|(m, places)| (*m, places.len())).collect();
    drawn.sort_unstable();
    drawn
}

#[test]
fn a_list_is_drawn_in_its_places_once_its_file_is_read() {
    let lod = listed_lod();
    let child = Object { model: 1, far: 40.0, ..Object::default() };
    let unread = Close { objects: vec![(Some(0), child.clone())], ..Close::default() };
    let read = Close { objects: vec![(Some(0), child)], lists: vec![(0, vec![[0.0; 12]; 3])] };
    // From afar the list in its three places; near, the object it stands for.
    assert_eq!(drawn(&lod, 100.0, &read), [(2, 3)]);
    assert_eq!(drawn(&lod, 10.0, &read), [(1, 1)]);
    // Beyond how far it says it is seen, nothing.
    assert!(drawn(&lod, 300.0, &read).is_empty());
    // Its places not read yet: nothing from afar.
    assert!(drawn(&lod, 100.0, &unread).is_empty());
}

#[test]
fn an_object_alone_is_seen_as_far_as_it_says() {
    let lod = listed_lod();
    let object = |far| Object { model: 1, far, ..Object::default() };
    let close = |far| Close { objects: vec![(None, object(far))], ..Close::default() };
    assert_eq!(drawn(&lod, 500.0, &close(600.0)), [(1, 1)]);
    assert!(drawn(&lod, 500.0, &close(0.0)).is_empty());
    assert_eq!(drawn(&lod, 150.0, &close(0.0)), [(1, 1)]);
    assert!(drawn(&lod, 150.0, &close(100.0)).is_empty());
}

#[test]
fn a_file_is_read_as_far_as_the_game_wants_it_but_not_from_kilometres() {
    let file = |margin| MapFile { path: String::new(), lo: [0.0; 3], hi: [10.0; 3], margin };
    let files = vec![file(50.0), file(400.0), file(5000.0), file(0.0)];
    let lod = Lod::new(Path::new(""), Arc::new(Map { files, ..Map::default() }), HashMap::new());
    let near = |x: f32| {
        let mut near: Vec<u32> = lod.near(&[x, 5.0, 5.0], 1.0).into_iter().collect();
        near.sort_unstable();
        near
    };
    assert_eq!(near(40.0), [0, 1, 2, 3]);
    assert_eq!(near(150.0), [1, 2, 3]);
    assert_eq!(near(300.0), [1, 2]);
    assert!(near(700.0).is_empty());
}

#[test]
fn a_list_too_far_to_be_seen_does_not_hold_back_what_it_is_part_of() {
    // A coarse model stands for an object and for a list seen 50 m far.
    let coarse = Node { key: (1, 0), parent: None, level: 2, reach: 500.0, listed: false, object: Object::default() };
    let mut list =
        Node { key: (1, 1), parent: Some((1, 0)), level: 1, reach: 0.0, listed: true, object: Object::default() };
    let mut fine =
        Node { key: (1, 2), parent: Some((1, 0)), level: 1, reach: 0.0, listed: false, object: Object::default() };
    (list.object.model, list.object.far, fine.object.model) = (2, 50.0, 3);
    let mut nodes = vec![coarse, list, fine];
    nodes[0].object.model = 1;
    let children = [1, 2, 3].into_iter().map(|m| (m, (String::new(), 0))).collect();
    let lod = Lod::new(Path::new(""), Arc::new(Map { nodes, children, ..Map::default() }), HashMap::new());
    // From 100 m the list is not read and not seen: the fine model alone takes the coarse one's place.
    assert_eq!(drawn(&lod, 100.0, &Close::default()), [(3, 1)]);
    // From 20 m its places are still to be read: the coarse model stays.
    assert_eq!(drawn(&lod, 20.0, &Close::default()), [(1, 1)]);
    let read = Close { lists: vec![(1, vec![[0.0; 12]; 4])], ..Close::default() };
    assert_eq!(drawn(&lod, 20.0, &read), [(2, 4), (3, 1)]);
}

#[test]
fn a_model_with_none_above_it_is_seen_as_far_as_it_says() {
    let node = |level, far| {
        let mut n = Node { key: (1, 0), parent: None, level, reach: 10.0, listed: false, object: Object::default() };
        (n.object.model, n.object.far) = (1, far);
        let children = [(1, (String::new(), 0))].into_iter().collect();
        Lod::new(Path::new(""), Arc::new(Map { nodes: vec![n], children, ..Map::default() }), HashMap::new())
    };
    let seen = |lod: &Lod, eye| !drawn(lod, eye, &Close::default()).is_empty();
    assert!(seen(&node(2, 900.0), 800.0) && !seen(&node(2, 900.0), 1000.0));
    // The far levels from everywhere, and a level that does not say, too.
    assert!(seen(&node(3, 900.0), 50000.0) && seen(&node(2, 0.0), 50000.0));
}

#[test]
fn what_is_drawn_says_its_level() {
    let lod = listed_lod();
    let child = Object { model: 1, far: 40.0, ..Object::default() };
    let read = Close { objects: vec![(Some(0), child)], lists: vec![(0, vec![[0.0; 12]; 3])] };
    let levels = |eye: f32| lod.cut(&[eye, 0.0, 0.0], 1.0, &|_| true, &|_| false, std::iter::once(&read)).levels;
    // From afar the list of level 1, near the close object in its place.
    assert_eq!(levels(100.0), HashMap::from([(2, 1)]));
    assert_eq!(levels(10.0), HashMap::from([(1, 0)]));
}
