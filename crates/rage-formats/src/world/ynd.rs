//! Path nodes of GTA V (`.ynd`, `CPathRegionData`, one file per area of the map) as XML, and back.
//!
//! Root (112 bytes): nodes `0x10`, their count `0x18` (vehicle nodes, which come first, `0x1C`; pedestrian
//! nodes `0x20`), links `0x28` (count `0x30`), junctions `0x38` (count `0x60`), heights of the junctions `0x40`
//! (bytes `0x64`), which node has which junction `0x50` (count and capacity, u16, `0x58`).
//!
//! * Node (40 bytes): area `0x10`, number `0x12`, hash of the street name `0x14`, first link `0x1A`, position
//!   x `0x1C`, y `0x1E` (i16 / 4), z `0x22` (i16 / 32), flags `0x20`, `0x21`, `0x24`, `0x26`, `0x27` and the
//!   low 3 bits of `0x25`, whose upper 5 are the number of links. A node's number is its place in the list, and
//!   the links are in the order of the nodes.
//! * Link (8): area and number of the node it leads to (u16 each), three bytes of flags, its length in metres.
//! * Junction (12): highest z, corner x, y, lowest z (i16), offset of its heights (u16), their columns and rows.
//! * Junction of a node (8): area, node, number of the junction, one more number.
//!
//! What the numbers called flags mean is not interpreted here: the XML has them as they are.

use rage_core::bytes::LeRead;
use rage_resource::builder::{Builder, Segment};
use rage_resource::{Resource, ResourceError};
use roxmltree::Node as Xml;

use super::path_xml::{Coverage, Fields, bad, child, items};
use crate::xml::Writer;

const ROOT: u64 = Resource::ROOT;
const ROOT_SIZE: usize = 0x70;
const NODE: usize = 40;
const LINK: usize = 8;
const JUNCTION: usize = 12;
const REFERENCE: usize = 8;
/// Most links of a node: their count has five bits.
const MAX_LINKS: usize = 31;

#[derive(Debug, Clone, PartialEq)]
struct Link {
    area: u16,
    node: u16,
    flags: [u8; 3],
    length: u8,
}

#[derive(Debug, Clone, PartialEq)]
struct PathNode {
    street: u32,
    /// x and y in quarters of a metre, z in 32nds.
    position: [i16; 3],
    /// The bytes at 0x20, 0x21, 0x24, the low bits of 0x25, 0x26 and 0x27.
    flags: [u8; 6],
    links: Vec<Link>,
}

#[derive(Debug, Clone, PartialEq)]
struct Junction {
    /// Corner x and y in quarters of a metre.
    corner: [i16; 2],
    /// Lowest and highest z, in 32nds of a metre.
    z: [i16; 2],
    columns: u8,
    heights: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq)]
struct Reference {
    area: u16,
    node: u16,
    junction: u16,
    extra: u16,
}

/// All that a file holds, besides where it lies.
#[derive(Debug, Clone, PartialEq)]
pub struct PathNodes {
    area: u16,
    vehicle: Vec<PathNode>,
    pedestrian: Vec<PathNode>,
    junctions: Vec<Junction>,
    references: Vec<Reference>,
}

/// The root's fields that are the same in every file of the game (the checks in [`read`] rely on it).
const FIXED: [(u64, u32); 6] = [(0x24, 0), (0x34, 0), (0x48, 1), (0x4C, 0), (0x5C, 0), (0x68, 0)];

/// Reads a file. One that holds anything this module does not know is an error, so that nothing gets lost.
pub fn read(res: &Resource) -> Result<PathNodes, ResourceError> {
    let mut seen = Coverage::new(res);
    seen.take(ROOT, ROOT_SIZE)?;
    seen.pages_info(ROOT)?;
    for (at, value) in FIXED {
        if res.u32(ROOT + at)? != value {
            return Err(bad(format!("unknown value at {at:#x} of the path nodes")));
        }
    }
    let count = |at: u64| res.u32(ROOT + at).map(|n| n as usize);
    let (total, vehicle, pedestrian) = (count(0x18)?, count(0x1C)?, count(0x20)?);
    if vehicle + pedestrian != total {
        return Err(bad("the numbers of nodes do not add up"));
    }
    let nodes = seen.list(res.u64(ROOT + 0x10)?, total, NODE)?;
    let links = seen.list(res.u64(ROOT + 0x28)?, count(0x30)?, LINK)?;
    let area = nodes.u16_at(0x10).unwrap_or(0);
    let mut at = 0;
    let mut all = Vec::with_capacity(total);
    for (i, n) in nodes.as_chunks::<NODE>().0.iter().enumerate() {
        all.push(read_node(n, (area, i), links, &mut at)?);
    }
    if at != links.len() / LINK {
        return Err(bad("links that belong to no node"));
    }
    let pedestrian = all.split_off(vehicle);
    let heights = seen.list(res.u64(ROOT + 0x40)?, count(0x64)?, 1)?;
    let junctions = read_junctions(seen.list(res.u64(ROOT + 0x38)?, count(0x60)?, JUNCTION)?, heights)?;
    let (used, room) = (res.u16(ROOT + 0x58)?, res.u16(ROOT + 0x5A)?);
    if used != room {
        return Err(bad("room for more junctions than there are"));
    }
    // An area without junctions still has an address for this list.
    let references = if used == 0 { &[] } else { seen.list(res.u64(ROOT + 0x50)?, used.into(), REFERENCE)? };
    let word = |r: &[u8; REFERENCE], at: usize| u16::from_le_bytes([r[at], r[at + 1]]);
    let references = references.as_chunks::<REFERENCE>().0.iter().map(|r| Reference {
        area: word(r, 0),
        node: word(r, 2),
        junction: word(r, 4),
        extra: word(r, 6),
    });
    let out = PathNodes { area, vehicle: all, pedestrian, junctions, references: references.collect() };
    seen.finish()?;
    out.check()?;
    Ok(out)
}

/// Node `i` of `area`, its links taken from `links` at `at`.
fn read_node(n: &[u8; NODE], (area, i): (u16, usize), links: &[u8], at: &mut usize) -> Result<PathNode, ResourceError> {
    let word = |at: usize| u16::from_le_bytes([n[at], n[at + 1]]);
    if n[..0x10].iter().any(|&b| b != 0) || word(0x18) != 0 {
        return Err(bad(format!("node {i} holds something unknown")));
    }
    if word(0x10) != area || usize::from(word(0x12)) != i {
        return Err(bad(format!("node {i} is numbered {} of area {}", word(0x12), word(0x10))));
    }
    let count = usize::from(n[0x25] >> 3);
    if count > 0 && usize::from(word(0x1A)) != *at {
        return Err(bad(format!("the links of node {i} are not in order")));
    }
    let own = links.get(*at * LINK..(*at + count) * LINK).ok_or_else(|| bad("a link outside the list"))?;
    *at += count;
    let link = |l: &[u8; LINK]| Link {
        area: u16::from_le_bytes([l[0], l[1]]),
        node: u16::from_le_bytes([l[2], l[3]]),
        flags: [l[4], l[5], l[6]],
        length: l[7],
    };
    Ok(PathNode {
        street: n.u32_at(0x14).unwrap_or(0),
        position: [0x1C, 0x1E, 0x22].map(|at| word(at).cast_signed()),
        flags: [n[0x20], n[0x21], n[0x24], n[0x25] & 7, n[0x26], n[0x27]],
        links: own.as_chunks::<LINK>().0.iter().map(link).collect(),
    })
}

fn read_junctions(list: &[u8], heights: &[u8]) -> Result<Vec<Junction>, ResourceError> {
    let mut at = 0;
    let mut out = Vec::new();
    for j in list.as_chunks::<JUNCTION>().0 {
        let word = |at: usize| u16::from_le_bytes([j[at], j[at + 1]]);
        let size = usize::from(j[10]) * usize::from(j[11]);
        if usize::from(word(8)) != at {
            return Err(bad("the heights of the junctions are not in order"));
        }
        let own = heights.get(at..at + size).ok_or_else(|| bad("heights outside the list"))?;
        at += size;
        let [high, x, y, low] = [0, 2, 4, 6].map(|at| word(at).cast_signed());
        out.push(Junction { corner: [x, y], z: [low, high], columns: j[10], heights: own.to_vec() });
    }
    if at != heights.len() {
        return Err(bad("heights that belong to no junction"));
    }
    Ok(out)
}

impl PathNodes {
    /// Whether the numbers lead somewhere. Links to other areas cannot be checked: they are in other files.
    fn check(&self) -> Result<(), ResourceError> {
        let total = self.len();
        if total > usize::from(u16::MAX) {
            return Err(bad(format!("{total} nodes; an area has at most {}", u16::MAX)));
        }
        for (i, n) in self.vehicle.iter().chain(&self.pedestrian).enumerate() {
            if n.links.len() > MAX_LINKS {
                return Err(bad(format!("node {i} has {} links; the most is {MAX_LINKS}", n.links.len())));
            }
            if let Some(l) = n.links.iter().find(|l| l.area == self.area && usize::from(l.node) >= total) {
                return Err(bad(format!("node {i} has a link to node {}, which does not exist", l.node)));
            }
        }
        let missing = |r: &&Reference| {
            usize::from(r.junction) >= self.junctions.len() || r.area == self.area && usize::from(r.node) >= total
        };
        if let Some(r) = self.references.iter().find(missing) {
            return Err(bad(format!("junction {} of node {} does not exist", r.junction, r.node)));
        }
        Ok(())
    }

    /// How many nodes there are.
    pub fn len(&self) -> usize {
        self.vehicle.len() + self.pedestrian.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn to_xml(&self) -> String {
        let mut w = Writer::with_limit(usize::MAX);
        w.open(0, &format!("PathNodes area=\"{}\"", self.area));
        for (name, nodes) in [("VehicleNodes", &self.vehicle), ("PedestrianNodes", &self.pedestrian)] {
            w.open(1, name);
            nodes.iter().for_each(|n| n.write(&mut w));
            w.close(1, name);
        }
        w.open(1, "Junctions");
        for j in &self.junctions {
            let [x, y] = j.corner.map(|v| f32::from(v) / 4.0);
            let [low, high] = j.z.map(|v| f32::from(v) / 32.0);
            w.open(2, &format!("Junction x=\"{x}\" y=\"{y}\" lowest=\"{low}\" highest=\"{high}\""));
            for row in j.heights.chunks(usize::from(j.columns).max(1)) {
                let row: Vec<String> = row.iter().map(u8::to_string).collect();
                w.text(3, "Heights", &row.join(" "));
            }
            w.close(2, "Junction");
        }
        w.close(1, "Junctions");
        w.open(1, "JunctionNodes");
        for r in &self.references {
            let Reference { area, node, junction, extra } = r;
            w.empty(2, &format!("Item area=\"{area}\" node=\"{node}\" junction=\"{junction}\" extra=\"{extra}\""));
        }
        w.close(1, "JunctionNodes");
        w.close(0, "PathNodes");
        w.finish().0
    }

    /// Reads the XML of [`Self::to_xml`].
    pub fn from_xml(text: &str) -> Result<Self, ResourceError> {
        let doc = roxmltree::Document::parse(text).map_err(|e| bad(format!("XML: {e}")))?;
        let root = doc.root_element();
        if root.tag_name().name() != "PathNodes" {
            return Err(bad("not path nodes: the root element has to be <PathNodes>"));
        }
        let nodes = |name| items(child(root, name)?, "Node")?.map(PathNode::parse).collect::<Result<Vec<_>, _>>();
        let out = Self {
            area: Fields(root).number("area")?,
            vehicle: nodes("VehicleNodes")?,
            pedestrian: nodes("PedestrianNodes")?,
            junctions: items(child(root, "Junctions")?, "Junction")?.map(Junction::parse).collect::<Result<_, _>>()?,
            references: items(child(root, "JunctionNodes")?, "Item")?
                .map(|n| {
                    let f = Fields(n);
                    f.only(&["area", "node", "junction", "extra"])?;
                    Ok(Reference {
                        area: f.number("area")?,
                        node: f.number("node")?,
                        junction: f.number("junction")?,
                        extra: f.number("extra")?,
                    })
                })
                .collect::<Result<_, ResourceError>>()?,
        };
        out.check()?;
        Ok(out)
    }

    /// The file with these nodes, laid out anew; `template` gives the resource version and the class of the root.
    pub fn build(&self, template: &Resource) -> Result<Vec<u8>, ResourceError> {
        self.check()?;
        let mut root = template.bytes(ROOT, ROOT_SIZE)?.to_vec();
        let (nodes, links) = self.node_bytes()?;
        let (junctions, heights) = self.junction_bytes()?;
        let references: Vec<u8> = self
            .references
            .iter()
            .flat_map(|r| [r.area, r.node, r.junction, r.extra])
            .flat_map(u16::to_le_bytes)
            .collect();
        let counts = [
            (0x18, nodes.len() / NODE),
            (0x1C, self.vehicle.len()),
            (0x20, self.pedestrian.len()),
            (0x30, links.len() / LINK),
            (0x58, self.references.len() | self.references.len() << 16),
            (0x60, self.junctions.len()),
            (0x64, heights.len()),
        ];
        if self.references.len() > usize::from(u16::MAX) {
            return Err(bad("too many junctions"));
        }
        for (at, n) in counts {
            root[at..at + 4].copy_from_slice(&(n as u32).to_le_bytes());
        }
        let lists = [(0x10, nodes), (0x28, links), (0x38, junctions), (0x40, heights), (0x50, references)];
        for (at, _) in &lists {
            root[*at..at + 8].fill(0);
        }
        let mut b = Builder::new();
        let root = b.add(Segment::System, root);
        b.add_pages_info(root, 0x08);
        for (at, mut bytes) in lists {
            if bytes.is_empty() && at != 0x50 {
                continue;
            }
            // The game's files have an address here even without junctions.
            bytes.resize(bytes.len().max(REFERENCE), 0);
            let block = b.add(Segment::System, bytes);
            b.pointer(root, at, block, 0);
        }
        b.build(template.version)
    }

    fn node_bytes(&self) -> Result<(Vec<u8>, Vec<u8>), ResourceError> {
        let (mut nodes, mut links) = (Vec::new(), Vec::<u8>::new());
        for (i, n) in self.vehicle.iter().chain(&self.pedestrian).enumerate() {
            let first = u16::try_from(links.len() / LINK).map_err(|_| bad("too many links for one area"))?;
            let mut out = [0u8; NODE];
            let mut put = |at: usize, bytes: &[u8]| out[at..at + bytes.len()].copy_from_slice(bytes);
            put(0x10, &self.area.to_le_bytes());
            put(0x12, &(i as u16).to_le_bytes());
            put(0x14, &n.street.to_le_bytes());
            put(0x1A, &first.to_le_bytes());
            for (at, v) in [0x1C, 0x1E, 0x22].into_iter().zip(n.position) {
                put(at, &v.to_le_bytes());
            }
            let [a, b, c, low, d, e] = n.flags;
            put(0x20, &[a, b]);
            put(0x24, &[c, (n.links.len() as u8) << 3 | low, d, e]);
            nodes.extend(out);
            for l in &n.links {
                links.extend(l.area.to_le_bytes());
                links.extend(l.node.to_le_bytes());
                links.extend(l.flags);
                links.push(l.length);
            }
        }
        Ok((nodes, links))
    }

    fn junction_bytes(&self) -> Result<(Vec<u8>, Vec<u8>), ResourceError> {
        let (mut junctions, mut heights) = (Vec::new(), Vec::<u8>::new());
        for j in &self.junctions {
            let first = u16::try_from(heights.len()).map_err(|_| bad("too many heights of junctions"))?;
            let ([x, y], [low, high]) = (j.corner, j.z);
            junctions.extend([high, x, y, low].into_iter().flat_map(i16::to_le_bytes));
            junctions.extend(first.to_le_bytes());
            let rows = j.heights.len().checked_div(j.columns.into()).unwrap_or(0);
            junctions.extend([j.columns, u8::try_from(rows).map_err(|_| bad("a junction with too many rows"))?]);
            heights.extend(&j.heights);
        }
        Ok((junctions, heights))
    }
}

impl PathNode {
    fn write(&self, w: &mut Writer) {
        let [x, y] = [self.position[0], self.position[1]].map(|v| f32::from(v) / 4.0);
        let z = f32::from(self.position[2]) / 32.0;
        let flags = self.flags.map(|f| f.to_string()).join(" ");
        let tag = format!("Node x=\"{x}\" y=\"{y}\" z=\"{z}\" street=\"0x{:08X}\" flags=\"{flags}\"", self.street);
        if self.links.is_empty() {
            return w.empty(2, &tag);
        }
        w.open(2, &tag);
        for l in &self.links {
            let flags = l.flags.map(|f| f.to_string()).join(" ");
            let Link { area, node, length, .. } = l;
            w.empty(3, &format!("Link area=\"{area}\" node=\"{node}\" flags=\"{flags}\" length=\"{length}\""));
        }
        w.close(2, "Node");
    }

    fn parse(node: Xml) -> Result<Self, ResourceError> {
        let f = Fields(node);
        f.only(&["x", "y", "z", "street", "flags"])?;
        let links = items(node, "Link")?.map(|n| {
            let f = Fields(n);
            f.only(&["area", "node", "flags", "length"])?;
            Ok(Link {
                area: f.number("area")?,
                node: f.number("node")?,
                flags: f.bytes("flags")?,
                length: f.number("length")?,
            })
        });
        let flags: [u8; 6] = f.bytes("flags")?;
        if flags[3] > 7 {
            return Err(bad("the fourth of a node's flags is at most 7"));
        }
        Ok(Self {
            street: f.hash("street")?,
            position: [f.fixed("x", 4.0)?, f.fixed("y", 4.0)?, f.fixed("z", 32.0)?],
            flags,
            links: links.collect::<Result<_, ResourceError>>()?,
        })
    }
}

impl Junction {
    fn parse(node: Xml) -> Result<Self, ResourceError> {
        let f = Fields(node);
        f.only(&["x", "y", "lowest", "highest"])?;
        let rows = items(node, "Heights")?
            .map(|row| {
                let text = row.text().unwrap_or_default().split_whitespace();
                text.map(|t| t.parse::<u8>().map_err(|_| bad(format!("{t:?} is no height from 0 to 255")))).collect()
            })
            .collect::<Result<Vec<Vec<u8>>, _>>()?;
        let columns = rows.first().map_or(0, Vec::len);
        if rows.iter().any(|r| r.len() != columns) || rows.len() > 255 {
            return Err(bad("the rows of a junction's heights have to be of the same length, at most 255 rows"));
        }
        Ok(Self {
            corner: [f.fixed("x", 4.0)?, f.fixed("y", 4.0)?],
            z: [f.fixed("lowest", 32.0)?, f.fixed("highest", 32.0)?],
            columns: u8::try_from(columns).map_err(|_| bad("a junction with more than 255 columns"))?,
            heights: rows.concat(),
        })
    }
}

/// The file `original` with the nodes of `xml`: byte for byte the same when nothing was changed.
pub fn from_xml(original: &Resource, xml: &str) -> Result<Option<Vec<u8>>, ResourceError> {
    let new = PathNodes::from_xml(xml)?;
    if new == read(original)? {
        return Ok(None);
    }
    let file = new.build(original)?;
    if read(&Resource::from_rsc7(&file)?)? != new {
        return Err(bad("the changed file does not read back as written"));
    }
    Ok(Some(file))
}

/// Checks the writer on a file, in memory: its XML must give the same nodes, the file laid out anew must read
/// back the same, and a node moved by one step must be the only difference. Returns the number of nodes.
pub fn check(res: &Resource) -> Result<usize, ResourceError> {
    let nodes = read(res)?;
    if PathNodes::from_xml(&nodes.to_xml())? != nodes {
        return Err(bad("the XML does not hold everything"));
    }
    if read(&Resource::from_rsc7(&nodes.build(res)?)?)? != nodes {
        return Err(bad("the file laid out anew reads back differently"));
    }
    let mut moved = nodes.clone();
    if let Some(n) = moved.vehicle.first_mut().or(moved.pedestrian.first_mut()) {
        n.position[2] ^= 1;
        let file = from_xml(res, &moved.to_xml())?.ok_or_else(|| bad("a moved node went unnoticed"))?;
        if read(&Resource::from_rsc7(&file)?)? != moved {
            return Err(bad("a moved node reads back differently"));
        }
    }
    Ok(nodes.len())
}

#[cfg(test)]
mod tests;
