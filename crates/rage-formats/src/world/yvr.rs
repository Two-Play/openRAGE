//! Records of vehicles (`.yvr`): where a vehicle was, how fast and with which pedals, some times a second. GTA V
//! and Red Dead Redemption 2 have the same layout.
//!
//! Root (32 bytes): points `0x10`, their count and capacity (u16) `0x18`. A point (32 bytes): time in
//! milliseconds `0x00`, velocity `0x04` (3 × i16, 32767 is 120 m/s), the vehicle's right `0x0A` and forward
//! `0x0D` (3 × i8 / 127), steering `0x10` (i8), accelerator `0x11` and brake `0x12` (i8, percent), handbrake
//! `0x13`, position `0x14`.

use rage_core::bytes::LeRead;
use rage_resource::builder::{Builder, Segment};
use rage_resource::{Resource, ResourceError};
use roxmltree::Node;

use super::path_xml::{Coverage, Fields, bad, items};
use crate::forms::Form;
use crate::xml::Writer;

const ROOT: u64 = Resource::ROOT;
const ROOT_SIZE: usize = 0x20;
const POINT: usize = 32;
/// Steps of the velocity per metre a second.
const PER_SPEED: f32 = 32767.0 / 120.0;

#[derive(Debug, Clone, PartialEq)]
struct Point {
    time: u32,
    velocity: [i16; 3],
    right: [i8; 3],
    forward: [i8; 3],
    steering: i8,
    accelerator: i8,
    brake: i8,
    handbrake: u8,
    position: [f32; 3],
}

#[derive(Debug, Clone, PartialEq)]
pub struct VehicleRecord {
    points: Vec<Point>,
}

impl Point {
    fn read(p: &[u8; POINT]) -> Result<Self, ResourceError> {
        let signed = |at: usize| p[at].cast_signed();
        Ok(Self {
            time: p.u32_at(0).unwrap_or(0),
            velocity: [4, 6, 8].map(|at| i16::from_le_bytes([p[at], p[at + 1]])),
            right: [10, 11, 12].map(signed),
            forward: [13, 14, 15].map(signed),
            steering: signed(16),
            accelerator: signed(17),
            brake: signed(18),
            handbrake: p[19],
            position: super::path_xml::position(p, 20)?,
        })
    }

    fn bytes(&self) -> [u8; POINT] {
        let mut out = [0; POINT];
        out[..4].copy_from_slice(&self.time.to_le_bytes());
        for (i, v) in self.velocity.iter().enumerate() {
            out[4 + i * 2..][..2].copy_from_slice(&v.to_le_bytes());
        }
        let signed = [&self.right[..], &self.forward, &[self.steering, self.accelerator, self.brake]].concat();
        for (slot, v) in out[10..19].iter_mut().zip(signed) {
            *slot = v.cast_unsigned();
        }
        out[19] = self.handbrake;
        for (i, v) in self.position.iter().enumerate() {
            out[20 + i * 4..][..4].copy_from_slice(&v.to_le_bytes());
        }
        out
    }

    fn write(&self, w: &mut Writer) {
        let [x, y, z] = self.position;
        let velocity = self.velocity.map(|v| format!("{:.3}", f32::from(v) / PER_SPEED)).join(" ");
        let [right, forward] =
            [self.right, self.forward].map(|d| d.map(|v| format!("{:.3}", f32::from(v) / 127.0)).join(" "));
        let Self { time, steering, accelerator, brake, handbrake, .. } = self;
        w.empty(
            1,
            &format!(
                "Point time=\"{time}\" x=\"{x}\" y=\"{y}\" z=\"{z}\" velocity=\"{velocity}\" right=\"{right}\" \
                 forward=\"{forward}\" steering=\"{steering}\" accelerator=\"{accelerator}\" brake=\"{brake}\" \
                 handbrake=\"{handbrake}\""
            ),
        );
    }

    fn parse(node: Node) -> Result<Self, ResourceError> {
        let f = Fields(node);
        f.only(&[
            "time",
            "x",
            "y",
            "z",
            "velocity",
            "right",
            "forward",
            "steering",
            "accelerator",
            "brake",
            "handbrake",
        ])?;
        Ok(Self {
            time: f.number("time")?,
            velocity: f.steps("velocity", PER_SPEED)?,
            right: f.steps("right", 127.0)?,
            forward: f.steps("forward", 127.0)?,
            steering: f.number("steering")?,
            accelerator: f.number("accelerator")?,
            brake: f.number("brake")?,
            handbrake: f.number("handbrake")?,
            position: f.position()?,
        })
    }
}

impl Form for VehicleRecord {
    const ELEMENT: &'static str = "VehicleRecord";

    fn read(res: &Resource) -> Result<Self, ResourceError> {
        let mut seen = Coverage::new(res);
        seen.take(ROOT, ROOT_SIZE)?;
        seen.pages_info(ROOT)?;
        let (count, room) = (res.u16(ROOT + 0x18)?, res.u16(ROOT + 0x1A)?);
        if count != room || res.u32(ROOT + 0x1C)? != 0 {
            return Err(bad("unknown values in the root of the vehicle record"));
        }
        let points = seen.list(res.u64(ROOT + 0x10)?, count.into(), POINT)?;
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
        let count = u16::try_from(self.points.len()).map_err(|_| bad("a record has at most 65535 points"))?;
        let mut root = template.bytes(ROOT, ROOT_SIZE)?.to_vec();
        root[0x10..].fill(0);
        root[0x18..0x1C].copy_from_slice(&[count.to_le_bytes(), count.to_le_bytes()].concat());
        let mut b = Builder::new();
        let root = b.add(Segment::System, root);
        if count > 0 {
            let points = b.add(Segment::System, self.points.iter().flat_map(Point::bytes).collect());
            b.pointer(root, 0x10, points, 0);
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
        moved.points[0].position[2] += 1.0;
        moved.points[0].velocity[0] ^= 1;
        let mut added = self.clone();
        added.points.push(Point { time: last.time.wrapping_add(100), ..last.clone() });
        let mut removed = self.clone();
        removed.points.remove(0);
        vec![moved, added, removed, Self { points: Vec::new() }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::Kind;
    use crate::forms::tests::{both, gta5, rdr2};

    fn point(i: i16) -> Point {
        Point {
            time: i as u32 * 160,
            velocity: [i, -i, i16::MIN],
            right: [127, -128, 0],
            forward: [i as i8, 1, -1],
            steering: -9,
            accelerator: -100,
            brake: 100,
            handbrake: 255,
            position: [1.5, -2000.123, f32::from(i)],
        }
    }

    #[test]
    fn records_go_to_xml_and_back_in_both_games() {
        for count in [0, 1, 300, 3000] {
            let record = VehicleRecord { points: (0..count).map(point).collect() };
            let [v, r] = both(&record, ROOT_SIZE);
            assert!(VehicleRecord::read(&v).unwrap() == record && VehicleRecord::read(&r).unwrap() == record);
            assert_eq!(Kind::VehicleRecord.check(&v, gta5).unwrap(), count as usize);
            assert_eq!(Kind::VehicleRecord.check(&r, rdr2).unwrap(), count as usize);
        }
    }

    #[test]
    fn every_step_of_the_scaled_numbers_survives() {
        let point = |v: i16| Point { velocity: [v; 3], right: [v as i8; 3], ..point(1) };
        let record = VehicleRecord { points: (i16::MIN..i16::MAX).map(point).collect() };
        let [_, r] = both(&record, ROOT_SIZE);
        let (xml, _) = Kind::VehicleRecord.to_xml(&r).unwrap();
        assert!(Kind::VehicleRecord.from_xml(&r, &xml).unwrap().is_none());
    }

    #[test]
    fn what_is_not_understood_is_refused() {
        let [_, good] = both(&VehicleRecord { points: vec![point(1)] }, ROOT_SIZE);
        // Room for more points; an unknown number; a position that is no number.
        for (at, value) in [(0x1A, 2), (0x1C, 1), (0x20 + 0x17, 0x7F)] {
            let mut res = good.clone();
            res.system[at] = value;
            if at > 0x20 {
                res.system[at - 1] = 0x80;
            }
            assert!(VehicleRecord::read(&res).is_err(), "{at:#x}");
        }
        let (xml, _) = Kind::VehicleRecord.to_xml(&good).unwrap();
        for (old, new) in [
            ("brake=\"100\"", "brake=\"200\""),
            ("x=\"1.5\"", "x=\"inf\""),
            ("steering", "stering"),
            ("right=\"1.000", "right=\"2"),
            (" time=\"160\"", ""),
            ("<Point", "<Dot"),
        ] {
            assert!(xml.contains(old), "{old} {xml}");
            assert!(Kind::VehicleRecord.from_xml(&good, &xml.replacen(old, new, 1)).is_err(), "{new}");
        }
    }
}
