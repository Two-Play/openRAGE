use super::*;

fn node(position: [i16; 3], links: &[(u16, u16)]) -> PathNode {
    let link = |&(area, node): &(u16, u16)| Link { area, node, flags: [1, 2, 3], length: 9 };
    PathNode { street: 0xABCD, position, flags: [1, 2, 3, 4, 5, 6], links: links.iter().map(link).collect() }
}

/// Two vehicle nodes linked with each other and with another area, a pedestrian node and one junction.
fn made_up() -> PathNodes {
    PathNodes {
        area: 7,
        vehicle: vec![node([-5, 10, 33], &[(7, 1), (8, 400)]), node([6, -7, 8], &[(7, 0)])],
        pedestrian: vec![node([1, 2, 3], &[])],
        junctions: vec![Junction { corner: [-8, 9], z: [-32, 64], columns: 3, heights: vec![0, 1, 2, 3, 4, 255] }],
        references: vec![Reference { area: 7, node: 1, junction: 0, extra: 0 }],
    }
}

/// A resource with the class and the fixed fields of the root, for [`PathNodes::build`].
fn template() -> Resource {
    let mut root = vec![0u8; ROOT_SIZE];
    root[0x48] = 1;
    let mut b = Builder::new();
    let root = b.add(Segment::System, root);
    b.add_pages_info(root, 0x08);
    Resource::from_rsc7(&b.build(1).unwrap()).unwrap()
}

fn file(nodes: &PathNodes) -> Resource {
    Resource::from_rsc7(&nodes.build(&template()).unwrap()).unwrap()
}

#[test]
fn a_written_file_reads_back() {
    let nodes = made_up();
    let res = file(&nodes);
    assert_eq!(read(&res).unwrap(), nodes);
    // The reader that draws the map finds them too.
    assert_eq!(crate::paths::parse_ynd(&res).unwrap().1.nodes, 3);
}

#[test]
fn xml_holds_everything() {
    let nodes = made_up();
    let xml = nodes.to_xml();
    assert!(
        xml.contains("<Node x=\"-1.25\" y=\"2.5\" z=\"1.03125\" street=\"0x0000ABCD\" flags=\"1 2 3 4 5 6\">"),
        "{xml}"
    );
    assert_eq!(PathNodes::from_xml(&xml).unwrap(), nodes);
}

#[test]
fn unchanged_xml_writes_nothing_and_a_change_only_itself() {
    let res = file(&made_up());
    let xml = read(&res).unwrap().to_xml();
    assert_eq!(from_xml(&res, &xml).unwrap(), None);
    let changed = from_xml(&res, &xml.replace("z=\"1.03125\"", "z=\"2\"")).unwrap().unwrap();
    let mut want = made_up();
    want.vehicle[0].position[2] = 64;
    assert_eq!(read(&Resource::from_rsc7(&changed).unwrap()).unwrap(), want);
}

#[test]
fn what_leads_nowhere_is_refused() {
    let error = |f: &dyn Fn(&mut PathNodes)| {
        let mut n = made_up();
        f(&mut n);
        PathNodes::from_xml(&n.to_xml()).unwrap_err().to_string()
    };
    assert!(error(&|n| n.vehicle[1].links[0].node = 3).contains("link to node 3"));
    assert!(error(&|n| n.references[0].junction = 1).contains("junction 1"));
    assert!(error(&|n| n.vehicle[0].links = node([0; 3], &[(8, 1); 32]).links).contains("32 links"));
    let xml = made_up().to_xml();
    let error = |from: &str, to: &str| PathNodes::from_xml(&xml.replace(from, to)).unwrap_err().to_string();
    assert!(error("x=\"-1.25\"", "x=\"9000\"").contains("outside the map"));
    assert!(
        error("length=\"9\"", "length=\"256\"").contains("does not fit")
            || error("length=\"9\"", "length=\"256\"").contains("fits")
    );
    assert!(error("street=", "road=").contains("not known"));
    assert!(error("<Heights>3 4 255</Heights>", "<Heights>3 4</Heights>").contains("same length"));
}

#[test]
fn a_file_with_something_unknown_is_refused() {
    let mut res = file(&made_up());
    res.system[0x6C] = 1;
    assert!(read(&res).is_ok(), "the root's last bytes are kept from the original");
    let last = res.system.len() - 1;
    res.system[last] = 1;
    assert!(read(&res).unwrap_err().to_string().contains("unknown"));
}
