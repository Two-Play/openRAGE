//! Records of ways walked, ridden or driven (`.ywr`): the points of a route. GTA V and Red Dead Redemption 2 have
//! the same layout.
//!
//! Root (48 bytes): points `0x18`, their count (u32) `0x20`. A point (20 bytes): position `0x00`, flags (u16)
//! `0x0C`, the direction `0x0E` (u8, 255 is a full turn), and three numbers whose meaning is not certain and
//! which the XML has as they are: `0x0F` looks like the speed (64, 128 and 192 are the most common), `0x10` and
//! `0x11` (equal in most points) like the room to both sides; `0x12` (u16) is zero in all but a few.

use rage_core::bytes::LeRead;
use rage_resource::builder::{Builder, Segment};
use rage_resource::{Resource, ResourceError};
use roxmltree::Node;

use super::path_xml::{Coverage, Fields, bad, items, position};
use crate::forms::Form;
use crate::xml::Writer;

const ROOT: u64 = Resource::ROOT;
const ROOT_SIZE: usize = 0x30;
const POINT: usize = 20;
/// Steps of the direction per degree.
const PER_DEGREE: f32 = 255.0 / 360.0;

#[derive(Debug, Clone, PartialEq)]
struct Point {
    position: [f32; 3],
    flags: u16,
    heading: u8,
    speed: u8,
    sides: [u8; 2],
    extra: u16,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Waypoints {
    points: Vec<Point>,
}

impl Point {
    fn read(p: &[u8; POINT]) -> Result<Self, ResourceError> {
        Ok(Self {
            position: position(p, 0)?,
            flags: p.u16_at(12).unwrap_or(0),
            heading: p[14],
            speed: p[15],
            sides: [p[16], p[17]],
            extra: p.u16_at(18).unwrap_or(0),
        })
    }

    fn bytes(&self) -> Vec<u8> {
        let mut out: Vec<u8> = self.position.iter().flat_map(|v| v.to_le_bytes()).collect();
        out.extend(self.flags.to_le_bytes());
        out.extend([self.heading, self.speed, self.sides[0], self.sides[1]]);
        out.extend(self.extra.to_le_bytes());
        out
    }

    fn write(&self, w: &mut Writer) {
        let Self { position: [x, y, z], flags, speed, sides: [a, b], extra, .. } = self;
        let heading = f32::from(self.heading) / PER_DEGREE;
        w.empty(
            1,
            &format!(
                "Point x=\"{x}\" y=\"{y}\" z=\"{z}\" heading=\"{heading:.1}\" speed=\"{speed}\" flags=\"{flags}\" \
                 sides=\"{a} {b}\" extra=\"{extra}\""
            ),
        );
    }

    fn parse(node: Node) -> Result<Self, ResourceError> {
        let f = Fields(node);
        f.only(&["x", "y", "z", "heading", "speed", "flags", "sides", "extra"])?;
        let [heading] = f.steps("heading", PER_DEGREE)?;
        Ok(Self {
            position: f.position()?,
            flags: f.number("flags")?,
            heading,
            speed: f.number("speed")?,
            sides: f.bytes("sides")?,
            extra: f.number("extra")?,
        })
    }
}

impl Form for Waypoints {
    const ELEMENT: &'static str = "Waypoints";

    fn read(res: &Resource) -> Result<Self, ResourceError> {
        let mut seen = Coverage::new(res);
        let root = seen.take(ROOT, ROOT_SIZE)?;
        seen.pages_info(ROOT)?;
        if root[0x10..0x18].iter().chain(&root[0x24..]).any(|b| *b != 0) {
            return Err(bad("unknown values in the root of the waypoint record"));
        }
        let points = seen.list(res.u64(ROOT + 0x18)?, res.u32(ROOT + 0x20)? as usize, POINT)?;
        seen.finish()?;
        Ok(Self { points: points.as_chunks().0.iter().map(Point::read).collect::<Result<_, _>>()? })
    }

    fn write(&self, w: &mut Writer) {
        w.open(0, Self::ELEMENT);
        self.points.iter().for_each(|p| p.write(w));
        w.close(0, Self::ELEMENT);
    }

    fn parse(root: Node) -> Result<Self, ResourceError> {
        Ok(Self { points: items(root, "Point")?.map(Point::parse).collect::<Result<_, _>>()? })
    }

    fn build(&self, template: &Resource) -> Result<Builder, ResourceError> {
        let count = u32::try_from(self.points.len()).map_err(|_| bad("too many points"))?;
        let mut root = template.bytes(ROOT, ROOT_SIZE)?.to_vec();
        root[0x10..].fill(0);
        root[0x20..0x24].copy_from_slice(&count.to_le_bytes());
        let mut b = Builder::new();
        let root = b.add(Segment::System, root);
        if count > 0 {
            let points = b.add(Segment::System, self.points.iter().flat_map(Point::bytes).collect());
            b.pointer(root, 0x18, points, 0);
        }
        b.add_pages_info(root, 0x08);
        Ok(b)
    }

    fn count(&self) -> usize {
        self.points.len()
    }

    fn variants(&self) -> Vec<Self> {
        let Some(last) = self.points.last() else { return Vec::new() };
        let mut moved = self.clone();
        moved.points[0].position[0] += 1.0;
        moved.points[0].heading ^= 1;
        let mut added = self.clone();
        added.points.insert(0, last.clone());
        let mut removed = self.clone();
        removed.points.pop();
        vec![moved, added, removed]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::Kind;
    use crate::forms::tests::{both, gta5, rdr2};

    fn point(i: u16) -> Point {
        Point {
            position: [-12.25, f32::from(i), 0.1],
            flags: i,
            heading: i as u8,
            speed: 64,
            sides: [95, i as u8],
            extra: 49020,
        }
    }

    #[test]
    fn routes_go_to_xml_and_back_in_both_games() {
        for count in [0, 1, 256, 5000] {
            let route = Waypoints { points: (0..count).map(point).collect() };
            let [v, r] = both(&route, ROOT_SIZE);
            assert!(Waypoints::read(&v).unwrap() == route && Waypoints::read(&r).unwrap() == route);
            assert_eq!(Kind::Waypoints.check(&v, gta5).unwrap(), usize::from(count));
            assert_eq!(Kind::Waypoints.check(&r, rdr2).unwrap(), usize::from(count));
        }
    }

    #[test]
    fn what_is_not_understood_is_refused() {
        let [_, good] = both(&Waypoints { points: vec![point(7)] }, ROOT_SIZE);
        for at in [0x10, 0x24, 0x2F, 0x30 + 20] {
            let mut res = good.clone();
            res.system[at] = 1;
            assert!(Waypoints::read(&res).is_err(), "{at:#x}");
        }
        let (xml, _) = Kind::Waypoints.to_xml(&good).unwrap();
        for (old, new) in [("heading=\"9.9\"", "heading=\"400\""), ("sides=\"95 7\"", "sides=\"95\"")] {
            assert!(xml.contains(old), "{xml}");
            assert!(Kind::Waypoints.from_xml(&good, &xml.replace(old, new)).is_err(), "{new}");
        }
    }
}
