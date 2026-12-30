//! Writing the values of an edited XML into a navigation mesh.

use super::*;

/// The values of the XML, written into a copy of the file's system segment.
struct Patch<'a> {
    old: &'a [u8],
    data: Vec<u8>,
    mesh: &'a Mesh,
}

impl Patch<'_> {
    fn put(&mut self, at: usize, bytes: &[u8]) {
        self.data[at..at + bytes.len()].copy_from_slice(bytes);
    }

    /// Writes the position in the attributes `names`. An unchanged one keeps its steps, whatever the text rounds to.
    fn put_position(&mut self, f: &Fields, names: [&str; 3], at: usize) -> Result<(), ResourceError> {
        let before = self.mesh.position_text(self.old, at);
        for (i, name) in names.into_iter().enumerate() {
            let value: f64 = f.number(name)?;
            if before[i].parse() == Ok(value) {
                continue;
            }
            let (min, size) = (f64::from(self.mesh.min[i]), f64::from(self.mesh.size[i]));
            let step = ((value - min) / size * 65535.0).round();
            if !(0.0..=65535.0).contains(&step) {
                return Err(f.error(name, "lies outside the box of the mesh"));
            }
            self.put(at + i * 2, &(step as u16).to_le_bytes());
        }
        Ok(())
    }

    fn root(&mut self, root: Xml) -> Result<(), ResourceError> {
        let f = Fields(root);
        f.only(&["area", "flags"])?;
        let area = self.old.u32_at(0x140).unwrap_or(0);
        if f.number::<u32>("area")? != area {
            return Err(bad(format!("this is the mesh of another area; the file's is {area}")));
        }
        self.put(0x10, &f.number::<u32>("flags")?.to_le_bytes());
        let areas: Vec<u32> = numbers(child(root, "Areas")?, self.mesh.areas)?;
        for (i, area) in areas.into_iter().enumerate() {
            self.put(0x98 + i * 4, &area.to_le_bytes());
        }
        let vertices = same_count(root, "Vertices", "Vertex", &self.mesh.vertices)?;
        for (node, r) in vertices {
            let f = Fields(node);
            f.only(&["x", "y", "z"])?;
            self.put_position(&f, ["x", "y", "z"], r.start)?;
        }
        self.polygons(root)?;
        for (node, r) in same_count(root, "Points", "Point", &self.mesh.points)? {
            let f = Fields(node);
            f.only(&["x", "y", "z", "angle", "type"])?;
            self.put_position(&f, ["x", "y", "z"], r.start)?;
            self.put(r.start + 6, &[f.number("angle")?, f.number("type")?]);
        }
        for (node, r) in same_count(root, "Portals", "Portal", &self.mesh.portals)? {
            self.portal(&Fields(node), r.start)?;
        }
        let links: Vec<u16> = numbers(child(root, "PortalLinks")?, self.mesh.portal_links.count())?;
        for (link, r) in links.into_iter().zip(self.mesh.portal_links.ranges()) {
            self.put(r.start, &link.to_le_bytes());
        }
        Ok(())
    }

    fn polygons(&mut self, root: Xml) -> Result<(), ResourceError> {
        let mesh = self.mesh;
        let (mut corners, mut edges) = (mesh.corners.ranges(), mesh.edges.ranges());
        for (node, r) in same_count(root, "Polygons", "Polygon", &mesh.polygons)? {
            let f = Fields(node);
            f.only(&["flags"])?;
            let (first, rest) = if mesh.is_rdr2() {
                let [first, rest @ ..] = f.hashes::<5>("flags")?;
                (first, rest.to_vec())
            } else {
                let [first, rest @ ..] = f.hashes::<4>("flags")?;
                (first, rest.to_vec())
            };
            let first =
                u16::try_from(first).map_err(|_| f.error("flags", "starts with a number of more than 16 bits"))?;
            self.put(r.start, &first.to_le_bytes());
            for (i, flags) in rest.into_iter().enumerate() {
                self.put(r.start + 0x24 + i * 4, &flags.to_le_bytes());
            }
            let nodes: Vec<Xml> = items(node, "Corner")?.collect();
            let count = corner_count(&self.old[r]);
            if nodes.len() != count {
                return Err(f.error("the number of corners", &format!("has to stay {count}")));
            }
            for (node, (corner, edge)) in nodes.into_iter().zip(corners.by_ref().zip(edges.by_ref())) {
                self.corner(&Fields(node), corner.start, edge.start)?;
            }
        }
        Ok(())
    }

    fn corner(&mut self, f: &Fields, corner: usize, edge: usize) -> Result<(), ResourceError> {
        f.only(&["vertex", "to", "also"])?;
        let vertex: u16 = f.number("vertex")?;
        if usize::from(vertex) >= self.mesh.vertices.count() {
            return Err(f.error("vertex", "is none of the mesh"));
        }
        self.put(corner, &vertex.to_le_bytes());
        for (at, name) in [(edge, "to"), (edge + 4, "also")] {
            let [area, polygon, flags] = f.list(name)?;
            let link = Link { area, polygon, flags };
            let packed = link.pack(self.mesh.link_bits()).filter(|_| (area as usize) < self.mesh.areas);
            // The game's own links are kept even where they lead nowhere.
            let packed = packed.or_else(|| self.old.u32_at(at).filter(|old| self.mesh.link(*old) == link));
            let packed = packed.ok_or_else(|| f.error(name, "has a number that is too large"))?;
            self.put(at, &packed.to_le_bytes());
        }
        Ok(())
    }

    fn portal(&mut self, f: &Fields, at: usize) -> Result<(), ResourceError> {
        const NAMES: [&str; 11] = ["flags", "type", "angle", "x", "y", "z", "x2", "y2", "z2", "polygons", "areas"];
        let [first, second] = self.mesh.portal_positions();
        // Those of Red Dead Redemption 2 have no flags.
        f.only(&NAMES[usize::from(self.mesh.is_rdr2())..])?;
        self.put(at, &[f.number("type")?, f.number("angle")?]);
        self.put_position(f, ["x", "y", "z"], at + first)?;
        self.put_position(f, ["x2", "y2", "z2"], at + second)?;
        self.put_words(at + second + 6, f.list::<u16, 4>("polygons")?);
        if self.mesh.is_rdr2() {
            self.put_words(at + 22, f.list::<u16, 2>("areas")?);
        } else {
            self.put(at + 2, &f.number::<u16>("flags")?.to_le_bytes());
            self.put(at + 24, &f.hash("areas")?.to_le_bytes());
        }
        Ok(())
    }

    fn put_words<const N: usize>(&mut self, at: usize, words: [u16; N]) {
        for (i, word) in words.into_iter().enumerate() {
            self.put(at + i * 2, &word.to_le_bytes());
        }
    }

    /// Gives the polygons whose corners moved a new box, and checks that they and the moved points are still in
    /// the sectors that list them.
    fn fit_sectors(&mut self) -> Result<(), ResourceError> {
        let mesh = self.mesh;
        let vertices: Vec<usize> = mesh.vertices.ranges().map(|r| r.start).collect();
        let corners: Vec<usize> = mesh.corners.ranges().map(|r| r.start).collect();
        let mut first = 0;
        for (i, r) in mesh.polygons.ranges().enumerate() {
            let own = &corners[first..first + corner_count(&self.old[r.clone()])];
            first += own.len();
            let place = |data: &[u8], corner: usize| {
                let at = vertices[usize::from(data.u16_at(corner).unwrap_or(0))];
                data[at..at + VERTEX].to_vec()
            };
            if own.iter().all(|&c| place(self.old, c) == place(&self.data, c)) {
                continue;
            }
            let old = box_at(self.old, r.start + 0x18);
            let mut new = self.polygon_box(own, &vertices);
            for axis in 0..3 {
                // The game's boxes are up to a step off: only an axis with a change gets a new one.
                let at = axis * 2;
                if own.iter().all(|&c| place(self.old, c)[at..at + 2] == place(&self.data, c)[at..at + 2]) {
                    new[at..at + 2].copy_from_slice(&old[at..at + 2]);
                }
            }
            let near = [old[0] - 1, old[1] + 1, old[2] - 1, old[3] + 1, old[4], old[5]];
            if mesh.leaves.iter().any(|l| overlaps(&l.cell, &new) && !overlaps(&l.cell, &near)) {
                return Err(bad(format!("polygon {i} would reach into a sector of the mesh it was not in before")));
            }
            for (k, v) in new.into_iter().enumerate() {
                self.put(r.start + 0x18 + k * 2, &v.to_le_bytes());
            }
        }
        self.check_points()
    }

    /// The box around the corners at `own`, in the steps of the file: lowest and highest x, y and z.
    fn polygon_box(&self, own: &[usize], vertices: &[usize]) -> [i16; 6] {
        let steps = self.mesh.box_steps();
        let mut out = [i16::MAX, i16::MIN, i16::MAX, i16::MIN, i16::MAX, i16::MIN];
        for &corner in own {
            let at = vertices[usize::from(self.data.u16_at(corner).unwrap_or(0))];
            for (i, v) in self.mesh.position(&self.data, at).into_iter().enumerate() {
                out[i * 2] = out[i * 2].min((v * steps).floor() as i16);
                out[i * 2 + 1] = out[i * 2 + 1].max((v * steps).ceil() as i16);
            }
        }
        out
    }

    fn check_points(&self) -> Result<(), ResourceError> {
        let points: Vec<usize> = self.mesh.points.ranges().map(|r| r.start).collect();
        for leaf in &self.mesh.leaves {
            for i in leaf.points.clone() {
                let at = points[i];
                if self.old[at..at + 6] == self.data[at..at + 6] {
                    continue;
                }
                let [x, y, _] = self.mesh.position(&self.data, at).map(|v| v * self.mesh.box_steps());
                let [x1, x2, y1, y2, ..] = leaf.cell.map(f64::from);
                if !(x1..=x2).contains(&x) || !(y1..=y2).contains(&y) {
                    return Err(bad(format!("point {i} would leave its sector of the mesh")));
                }
            }
        }
        Ok(())
    }
}

fn box_at(data: &[u8], at: usize) -> [i16; 6] {
    std::array::from_fn(|i| data.u16_at(at + i * 2).unwrap_or(0).cast_signed())
}

/// Whether two boxes touch, seen from above: the sectors divide the map only that way.
fn overlaps(a: &[i16; 6], b: &[i16; 6]) -> bool {
    a[0] <= b[1] && b[0] <= a[1] && a[2] <= b[3] && b[2] <= a[3]
}

/// The elements of a list with the place of each; there have to be as many as before.
fn same_count<'a, 'i: 'a, 'm>(
    root: Xml<'a, 'i>,
    list: &str,
    name: &str,
    places: &'m Places,
) -> Result<impl Iterator<Item = (Xml<'a, 'i>, Range<usize>)> + use<'a, 'i, 'm>, ResourceError> {
    let nodes: Vec<Xml> = items(child(root, list)?, name)?.collect();
    if nodes.len() != places.count() {
        return Err(bad(format!(
            "<{list}> has {} instead of {}: values can be changed, but nothing added or removed",
            nodes.len(),
            places.count()
        )));
    }
    Ok(nodes.into_iter().zip(places.ranges()))
}

/// The `count` numbers in the text of an element.
fn numbers<T: std::str::FromStr>(node: Xml, count: usize) -> Result<Vec<T>, ResourceError> {
    let name = node.tag_name().name();
    let words = node.text().unwrap_or_default().split_whitespace();
    let out: Option<Vec<T>> = words.map(|w| w.parse().ok()).collect();
    out.filter(|v| v.len() == count).ok_or_else(|| bad(format!("<{name}> needs {count} whole numbers")))
}

/// The system segment of `res` with the values of `xml`.
fn patched(res: &Resource, mesh: &Mesh, xml: &str) -> Result<Vec<u8>, ResourceError> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| bad(format!("XML: {e}")))?;
    let root = doc.root_element();
    if root.tag_name().name() != "NavMesh" {
        return Err(bad("not a navigation mesh: the root element has to be <NavMesh>"));
    }
    let mut patch = Patch { old: &res.system, data: res.system.clone(), mesh };
    patch.root(root)?;
    patch.fit_sectors()?;
    Ok(patch.data)
}

/// `res` with the values of `xml`; `None` when they are the same. Every list stays where it is.
pub fn edited(res: &Resource, xml: &str) -> Result<Option<Resource>, ResourceError> {
    let mesh = Mesh::read(res)?;
    let system = patched(res, &mesh, xml)?;
    if system == res.system {
        return Ok(None);
    }
    let new = Resource { version: res.version, system, graphics: res.graphics.clone() };
    // Its own XML must change nothing in what was written.
    let back = Mesh::read(&new)?;
    if patched(&new, &back, &back.to_xml(&new)?)? != new.system {
        return Err(bad("the changed mesh does not read back as written"));
    }
    Ok(Some(new))
}

/// Checks the writer on a file, in memory: its own XML must change no byte, and other flags of the first polygon
/// only those. Returns the number of polygons.
pub fn check(res: &Resource) -> Result<usize, ResourceError> {
    let mesh = Mesh::read(res)?;
    let xml = mesh.to_xml(res)?;
    if patched(res, &mesh, &xml)? != res.system {
        return Err(bad("the unchanged XML changes something"));
    }
    if let Some(first) = mesh.polygons.ranges().next() {
        let flags = res.system.u16_at(first.start).unwrap_or(0);
        let (old, new) = (format!("<Polygon flags=\"0x{flags:X} "), format!("<Polygon flags=\"0x{:X} ", flags ^ 4));
        let mut want = res.system.clone();
        want[first.start] ^= 4;
        if patched(res, &mesh, &xml.replacen(&old, &new, 1))? != want {
            return Err(bad("other flags of a polygon change something else"));
        }
    }
    check_moved_vertex(res, &mesh)?;
    Ok(mesh.polygons.count())
}

/// The first vertex one step higher or lower must be the only change besides the boxes of polygons.
fn check_moved_vertex(res: &Resource, mesh: &Mesh) -> Result<(), ResourceError> {
    let Some(first) = mesh.vertices.ranges().next().filter(|_| mesh.size[2] > 0.0) else { return Ok(()) };
    let mut moved = Resource { version: res.version, system: res.system.clone(), graphics: Vec::new() };
    moved.system[first.start + 4] ^= 1;
    let mut written = patched(res, mesh, &mesh.to_xml(&moved)?)?;
    for p in mesh.polygons.ranges() {
        let heights = p.start + 0x20..p.start + 0x24;
        written[heights.clone()].copy_from_slice(&moved.system[heights]);
    }
    if written != moved.system {
        return Err(bad("a moved vertex changes something else"));
    }
    Ok(())
}
