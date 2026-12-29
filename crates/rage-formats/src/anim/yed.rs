//! Expression dictionaries (`.yed`) as XML in which the numbers can be changed. What the programs in them do is in
//! [`expression`](super::expression); here they are listed step by step, with the operands where they are stored.
//!
//! A stream has its name (hash), the length of its two operand parts (u32 each) and of its steps (u16), then the
//! largest number of values on its stack (u16); the first part has the operands of 16 bytes, the second the others,
//! the last a byte for each step. An expression, 0x10 bytes further on in Red Dead Redemption 2: streams `0x20`,
//! tracks `0x30`, springs `0x40` (0xA0 bytes each; GTA V has a copy of each in the streams), variables `0x50`,
//! name `0x60`, signature `0x74`, size of the largest stream `0x78`.
//!
//! The tracks, the steps and where jumps go stay: they are checked against each other by the game with a signature
//! that nobody knows how to calculate (it does not follow from the tracks alone).

use rage_core::bytes::LeRead;
use rage_resource::{Resource, ResourceError};

use crate::sheet::{Attributes, Number, Sheet, Table};
use crate::world::path_xml::bad;

/// Resource version of Red Dead Redemption 2's files.
const RDR2: u32 = 30;
const SPRING: u64 = 0xA0;
const MAX_ITEMS: u64 = 1 << 16;

pub struct Expressions;

/// The operands of a step besides those that have an own function: bytes in the first and in the second part.
type Operands = (u64, u64);

/// The vectors of a spring, 16 bytes each, whose fourth number says nothing.
const SPRING_VECTORS: [&str; 10] = [
    "linearStrength",
    "linearDamping",
    "linearMin",
    "linearMax",
    "angularStrength",
    "angularDamping",
    "angularMin",
    "angularMax",
    "vector8",
    "gravity",
];

/// What the steps without operands do with the values on the stack.
const STEP_NAMES: [(u8, &str); 32] = [
    (0x00, "End"),
    (0x01, "Pop"),
    (0x02, "Duplicate"),
    (0x03, "PushZero"),
    (0x04, "PushOne"),
    (0x0F, "Absolute"),
    (0x10, "Negate"),
    (0x11, "Reciprocal"),
    (0x12, "SquareRoot"),
    (0x1B, "InvertRotation"),
    (0x1C, "Square"),
    (0x1D, "ToRadians"),
    (0x1E, "ToDegrees"),
    (0x1F, "Saturate"),
    (0x21, "FromEuler"),
    (0x22, "ToEuler"),
    (0x2E, "Add"),
    (0x2F, "Subtract"),
    (0x30, "Multiply"),
    (0x31, "Minimum"),
    (0x32, "Maximum"),
    (0x33, "MultiplyRotations"),
    (0x35, "Greater"),
    (0x36, "Less"),
    (0x37, "GreaterOrEqual"),
    (0x38, "LessOrEqual"),
    (0x39, "Clamp"),
    (0x3A, "Interpolate"),
    (0x3B, "MultiplyAdd"),
    (0x3C, "InterpolateRotations"),
    (0x3D, "MakeVector"),
    (0x40, "Rotate"),
];

/// What reading a stream goes through.
struct Stream<'s, 'a> {
    sheet: &'s mut Sheet<'a>,
    res: &'a Resource,
    rdr2: bool,
    /// The next operands of both parts, and where these end.
    next: [u64; 2],
    ends: [u64; 2],
    /// The copies of the springs not come across yet.
    springs: std::ops::Range<u64>,
}

impl<'a> Stream<'_, 'a> {
    /// The address of the next `len` bytes of a part.
    fn take(&mut self, part: usize, len: u64) -> Result<u64, ResourceError> {
        let at = self.next[part];
        let end = at.checked_add(len).filter(|end| *end <= self.ends[part]);
        self.next[part] = end.ok_or_else(|| bad("the operands of an expression end too early"))?;
        Ok(at)
    }

    fn step(&mut self, code: u8) -> Result<(), ResourceError> {
        match code {
            0x05 => {
                let at = self.take(1, 4)?;
                self.op("Push", code).float("value", at)?;
            }
            0x0B => {
                let at = self.take(0, 16)?;
                self.op("Push", code).numbers("value", Number::F32, at, 4)?;
            }
            0x06..=0x0A | 0x20 | 0x23 | 0x26..=0x2A => self.track(code)?,
            0x42 | 0x43 => self.variable(code)?,
            0x2B..=0x2D => self.jump(code)?,
            _ if self.rdr2 => self.step_rdr2(code)?,
            0x0E => self.spring(code)?,
            0x3E => self.look_at(code)?,
            0x44 | 0x45 => self.blend(code)?,
            _ => self.unknown(code, (0, 0))?,
        }
        Ok(())
    }

    fn step_rdr2(&mut self, code: u8) -> Result<(), ResourceError> {
        match code {
            0x67 => self.variable(code),
            0x70 => self.jump(code),
            0x50 => self.registers(code),
            0x52 => {
                let at = self.take(1, 4)?;
                let register = self.res.u32(at)?;
                self.op("Store", code).fixed("register", register);
                Ok(())
            }
            _ => {
                let (first, second) = super::expression::rdr2_operands(code)
                    .ok_or_else(|| bad(format!("an expression has the unknown step 0x{code:02X}")))?;
                self.unknown(code, (first as u64, second as u64))
            }
        }
    }

    fn op(&mut self, name: &'static str, code: u8) -> Attributes<'_, 'a> {
        let mut attributes = self.sheet.item(name);
        attributes.fixed("code", format!("0x{code:02X}"));
        attributes
    }

    fn unknown(&mut self, code: u8, (first, second): Operands) -> Result<(), ResourceError> {
        let mut words = Vec::new();
        for (part, len) in [(0, first), (1, second)] {
            let at = self.take(part, len)?;
            words.extend(self.res.bytes(at, len as usize)?.as_chunks().0.iter().map(|w| u32::from_le_bytes(*w)));
        }
        let mut op = self.op("Op", code);
        if let Some((_, name)) = STEP_NAMES.iter().find(|s| s.0 == code) {
            op.fixed("does", name);
        }
        if !words.is_empty() {
            op.fixed("operands", words.iter().map(|w| format!("0x{w:08X}")).collect::<Vec<_>>().join(" "));
        }
        Ok(())
    }

    fn track(&mut self, code: u8) -> Result<(), ResourceError> {
        let at = self.take(1, 8)?;
        let b = self.res.bytes(at, 8)?;
        self.op("Track", code)
            .fixed("index", b.u16_at(0).unwrap_or(0))
            .fixed("bone", format!("0x{:04X}", b.u16_at(2).unwrap_or(0)))
            .fixed("track", b[4])
            .fixed("format", b[5])
            .fixed("component", b[6])
            .fixed("defaults", b[7]);
        Ok(())
    }

    fn variable(&mut self, code: u8) -> Result<(), ResourceError> {
        let at = self.take(1, 8)?;
        let (name, index) = (self.res.u32(at)?, self.res.u32(at + 4)?);
        self.op("Variable", code).fixed("name", format!("0x{name:08X}")).fixed("index", index);
        Ok(())
    }

    fn jump(&mut self, code: u8) -> Result<(), ResourceError> {
        let at = self.take(1, 12)?;
        let over = self.res.u32(at + 8)?;
        self.op("Jump", code).fixed("over", over);
        Ok(())
    }

    fn spring(&mut self, code: u8) -> Result<(), ResourceError> {
        let at = self.take(0, SPRING + 16)?;
        let copy = self.springs.next().ok_or_else(|| bad("a spring that is not in the list of springs"))?;
        self.springs = copy + SPRING..self.springs.end;
        let words = self.res.bytes(at + SPRING - 4, 20)?;
        let mut op = self.op("Spring", code);
        for (i, name) in SPRING_VECTORS.into_iter().enumerate() {
            let vector = i as u64 * 16;
            op.twins(name, Number::F32, [at + vector, copy + vector], 3)?;
        }
        let word = |i: usize| words.u32_at(i * 4).unwrap_or(0);
        op.fixed("bone", format!("0x{:04X}", word(0))).fixed("tracks", format!("{} {}", word(1), word(2)));
        Ok(())
    }

    fn look_at(&mut self, code: u8) -> Result<(), ResourceError> {
        let at = self.take(0, 32)?;
        let axes = [16, 20, 24, 28].map(|i| self.res.u32(at + i));
        let [look, up, third, fourth] = axes;
        self.op("LookAt", code)
            .numbers("offset", Number::F32, at, 4)?
            .fixed("axes", format!("{} {} {} {}", look?, up?, third?, fourth?));
        Ok(())
    }

    /// Sources four at a time, one in each lane of every vector.
    fn blend(&mut self, code: u8) -> Result<(), ResourceError> {
        let head = self.res.bytes(self.next[0], 16)?;
        let word = |i: usize| u64::from(head.u32_at(i * 4).unwrap_or(0));
        let (length, count, segments) = (word(0), word(1), word(2).max(1));
        let vectors = count.div_ceil(4) * (6 + 9 * (segments - 1));
        if count > 4096 || segments > 16 || length != 16 + (count * 4).next_multiple_of(16) + vectors * 16 {
            return Err(bad("a blend of an expression has another size than its sources take"));
        }
        let at = self.take(0, length)?;
        let sources = self.res.bytes(at + 16, count as usize * 4)?;
        let sources: Vec<String> = sources
            .as_chunks::<4>()
            .0
            .iter()
            .map(|s| format!("{}:{}", s.u16_at(0).unwrap_or(0), s.u16_at(2).unwrap_or(0) / 4))
            .collect();
        self.op("Blend", code).fixed("sources", sources.join(" ")).fixed("segments", segments);
        let first = at + length - vectors * 16;
        self.rows((0..vectors).map(|i| ("Values", first + i * 16)))
    }

    fn registers(&mut self, code: u8) -> Result<(), ResourceError> {
        let head = self.res.bytes(self.next[0], 16)?;
        let (length, groups) = (u64::from(head.u32_at(0).unwrap_or(0)), u64::from(head.u32_at(4).unwrap_or(0)));
        if groups > 1024 || length != 32 + 48 * groups + 16 * groups.div_ceil(2) {
            return Err(bad("a sum of registers in an expression has another size than its groups take"));
        }
        let at = self.take(0, length)?;
        let registers = self.res.bytes(at + 32 + 48 * groups, groups as usize * 8)?;
        let registers: Vec<String> =
            registers.as_chunks().0.iter().map(|r| u16::from_le_bytes(*r).to_string()).collect();
        self.op("Registers", code).fixed("registers", registers.join(" ")).numbers(
            "offset",
            Number::F32,
            at + 16,
            4,
        )?;
        self.rows((0..groups * 3).map(|i| (["X", "Y", "Z"][i as usize % 3], at + 32 + i * 16)))
    }

    /// Vectors in the element added last.
    fn rows(&mut self, rows: impl Iterator<Item = (&'static str, u64)>) -> Result<(), ResourceError> {
        self.sheet.inside(|sheet| {
            for (name, at) in rows {
                sheet.item(name).numbers("value", Number::F32, at, 4)?;
            }
            Ok(())
        })
    }
}

/// The address and count of a list.
fn list(res: &Resource, at: u64) -> Result<(u64, u64), ResourceError> {
    Ok((res.u64(at)?, u64::from(res.u16(at + 8)?)))
}

/// Shows a stream; gives the number of its steps.
fn stream<'a>(
    res: &'a Resource,
    sheet: &mut Sheet<'a>,
    at: u64,
    springs: std::ops::Range<u64>,
) -> Result<(usize, u64), ResourceError> {
    let head = res.bytes(at, 16)?;
    let word = |at: usize| u64::from(head.u32_at(at).unwrap_or(0));
    let steps_at = at + 16 + word(4) + word(8);
    let steps = res.bytes(steps_at, usize::from(res.u16(at + 12)?))?;
    sheet.item("Stream").fixed("name", format!("0x{:08X}", word(0)));
    let first = at + 16;
    let next = [first, first + word(4)];
    let ends = [next[1], steps_at];
    sheet.inside(|sheet| {
        let mut stream = Stream { sheet, res, rdr2: res.version == RDR2, next, ends, springs };
        steps.iter().try_for_each(|code| stream.step(*code))?;
        let left = [0, 1].map(|part| stream.ends[part] - stream.next[part]);
        // Red Dead Redemption 2 can have some of the first part left, which no step reads.
        if left[1] != 0 || left[0] != 0 && !stream.rdr2 {
            return Err(bad("a stream of an expression has operands no step reads"));
        }
        Ok((steps.len(), stream.springs.start))
    })
}

fn expression<'a>(res: &'a Resource, sheet: &mut Sheet<'a>, name: u32, at: u64) -> Result<usize, ResourceError> {
    let fields = if res.version == RDR2 { at + 0x10 } else { at };
    let source = res.string(res.u64(fields + 0x60)?)?;
    sheet
        .item("Expression")
        .fixed("name", format!("0x{name:08X}"))
        .fixed("source", source)
        .fixed("signature", format!("0x{:08X}", res.u32(fields + 0x74)?));
    sheet.inside(|sheet| {
        uses(sheet, res, fields + 0x30)?;
        let (springs, count) = list(res, fields + 0x40)?;
        if res.version == RDR2 {
            (0..count).try_for_each(|i| spring_rdr2(sheet, res, springs + i * SPRING))?;
        }
        let mut springs = springs..springs + count * SPRING;
        let (streams, count) = list(res, fields + 0x20)?;
        let mut steps = 0;
        for i in 0..count {
            let (more, left) = stream(res, sheet, res.u64(streams + i * 8)?, springs.clone())?;
            steps += more;
            springs.start = left;
        }
        if res.version != RDR2 && !springs.is_empty() {
            return Err(bad("an expression has springs no step uses"));
        }
        Ok(steps)
    })
}

/// The tracks an expression reads or writes, by the list at `at`.
fn uses(sheet: &mut Sheet, res: &Resource, at: u64) -> Result<(), ResourceError> {
    let (tracks, count) = list(res, at)?;
    for track in res
        .bytes(tracks, count as usize * 4)
        .or_else(|e| if count == 0 { Ok(&[][..]) } else { Err(e) })?
        .as_chunks::<4>()
        .0
    {
        sheet
            .item("Uses")
            .fixed("bone", format!("0x{:04X}", track.u16_at(0).unwrap_or(0)))
            .fixed("track", track[2])
            .fixed("format", track[3] & 0x7F)
            .fixed("flag", track[3] >> 7);
    }
    Ok(())
}

/// A spring of Red Dead Redemption 2, which is in the list only.
fn spring_rdr2(sheet: &mut Sheet, res: &Resource, at: u64) -> Result<(), ResourceError> {
    let bone = res.u32(at + SPRING - 4)?;
    let mut item = sheet.item("Spring");
    for (i, name) in SPRING_VECTORS.into_iter().enumerate() {
        item.numbers(name, Number::F32, at + i as u64 * 16, 3)?;
    }
    item.fixed("bone", format!("0x{bone:04X}"));
    Ok(())
}

/// The name and address of every expression.
fn expressions(res: &Resource) -> Result<Vec<(u32, u64)>, ResourceError> {
    let root = Resource::ROOT;
    if res.version == RDR2 {
        return crate::world::path_xml::map_entries(res, res.u64(root + 0x48)?, res.u16(root + 0x50)?);
    }
    let ((names, count), (addresses, others)) = (list(res, root + 0x20)?, list(res, root + 0x30)?);
    if count != others {
        return Err(bad("the expressions and their names differ in number"));
    }
    (0..count.min(MAX_ITEMS)).map(|i| Ok((res.u32(names + i * 4)?, res.u64(addresses + i * 8)?))).collect()
}

impl Table for Expressions {
    const ELEMENT: &'static str = "Expressions";

    fn describe<'a>(res: &'a Resource, sheet: &mut Sheet<'a>) -> Result<usize, ResourceError> {
        sheet.item(Self::ELEMENT);
        sheet.inside(|sheet| expressions(res)?.into_iter().map(|(name, at)| expression(res, sheet, name, at)).sum())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::{Change, Kind, plain};

    const STREAM: usize = 0x400;

    fn floats(values: &[f32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    fn words(values: &[u32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    fn spring() -> Vec<u8> {
        let mut out = floats(&[1.5; 40]);
        out[SPRING as usize - 4..].copy_from_slice(&0x1234u32.to_le_bytes());
        out
    }

    /// A file with one expression of one stream.
    fn file(version: u32, [first, second, steps]: [Vec<u8>; 3]) -> Resource {
        let mut system = vec![0; 0x1000];
        let mut put = |at: usize, bytes: &[u8]| system[at..at + bytes.len()].copy_from_slice(bytes);
        let address = |at: usize| (Resource::ROOT + at as u64).to_le_bytes();
        let fields = if version == RDR2 {
            // Buckets with one entry: name, expression, no next one.
            put(0x48, &address(0x80));
            put(0x50, &[1]);
            put(0x80, &address(0x90));
            put(0x90, &7u64.to_le_bytes());
            put(0x98, &address(0x100));
            0x110
        } else {
            for (at, to) in [(0x20, 0x80), (0x30, 0x90), (0x90, 0x100)] {
                put(at, &address(to));
            }
            put(0x28, &[1]);
            put(0x38, &[1]);
            put(0x80, &[7]);
            0x100
        };
        for (at, to) in [(0x20, 0x200), (0x30, 0x210), (0x40, 0x300), (0x60, 0x220)] {
            put(fields + at, &address(to));
        }
        for at in [0x28, 0x38, 0x48] {
            put(fields + at, &[1]);
        }
        put(0x200, &address(STREAM));
        put(0x210, &[0x34, 0x12, 2, 0x81]);
        put(0x220, b"pack:/x.expr");
        put(0x300, &spring());
        let head = [words(&[9, first.len() as u32, second.len() as u32]), vec![steps.len() as u8, 0, 4, 0]].concat();
        put(STREAM, &[head, first, second, steps].concat());
        Resource { version, system, graphics: Vec::new() }
    }

    fn gta5() -> Resource {
        let blend = [words(&[128, 4, 1, 0, 1, 2, 3, 4]), floats(&[0.25; 24])].concat();
        let first = [spring(), words(&[3, 4, 0, 0]), blend, floats(&[0.0, 0.0, 1.0, 0.0]), words(&[0, 1, 2, 3])];
        let second = [floats(&[0.5]), vec![3, 0, 0x34, 0x12, 24, 2, 1, 0], words(&[0, 0, 1]), words(&[8, 2])];
        file(25, [first.concat(), second.concat(), vec![0x05, 0x06, 0x2B, 0x43, 0x0E, 0x44, 0x3E, 0x30, 0x00]])
    }

    fn rdr2() -> Resource {
        let sum = [words(&[96, 1, 0, 0]), floats(&[0.5; 16]), vec![1, 0, 2, 0, 3, 0, 4, 0], vec![0; 8]].concat();
        let second = [words(&[5]), words(&[0, 0, 1])].concat();
        file(RDR2, [sum, second, vec![0x52, 0x50, 0x70, 0x5D, 0x00]])
    }

    /// The bytes that differ after `from` became `to` in the XML.
    fn differ(res: &Resource, from: &str, to: &str) -> usize {
        let (xml, _) = Kind::Expressions.to_xml(res).unwrap();
        assert!(xml.contains(from), "{from}\n{xml}");
        let Some(Change::Numbers(new)) = Kind::Expressions.from_xml(res, &xml.replacen(from, to, 1)).unwrap() else {
            panic!("no change")
        };
        new.system.iter().zip(&res.system).filter(|(a, b)| a != b).count()
    }

    #[test]
    fn expressions_of_both_games_show_their_steps_and_take_numbers() {
        let (gta5, rdr2) = (gta5(), rdr2());
        assert_eq!(Kind::Expressions.check(&gta5, plain).unwrap(), 9);
        assert_eq!(Kind::Expressions.check(&rdr2, plain).unwrap(), 5);
        assert_eq!(differ(&gta5, "<Push code=\"0x05\" value=\"0.5\"", "<Push code=\"0x05\" value=\"0.75\""), 1);
        assert_eq!(differ(&rdr2, "<X value=\"0.5 ", "<X value=\"0.75 "), 1);
        // GTA V has a spring twice, and both change.
        assert_eq!(differ(&gta5, "linearStrength=\"1.5 ", "linearStrength=\"1.75 "), 2);
        assert_eq!(differ(&rdr2, "linearStrength=\"1.5 ", "linearStrength=\"1.75 "), 1);
    }

    #[test]
    fn steps_and_what_they_read_stay() {
        let res = gta5();
        let (xml, _) = Kind::Expressions.to_xml(&res).unwrap();
        for (from, to) in [
            ("over=\"1\"", "over=\"2\""),
            ("bone=\"0x1234\"", "bone=\"0x1235\""),
            ("<Op code=\"0x30\" does=\"Multiply\" />", ""),
        ] {
            assert!(xml.contains(from), "{from}\n{xml}");
            assert!(Kind::Expressions.from_xml(&res, &xml.replacen(from, to, 1)).is_err(), "{to}");
        }
    }

    #[test]
    fn streams_with_unknown_steps_or_operands_left_are_refused() {
        let error = |parts| Kind::Expressions.to_xml(&file(RDR2, parts)).err().unwrap().to_string();
        assert!(error([vec![], vec![0; 4], vec![0x74, 0]]).contains("unknown step 0x74"));
        assert!(error([vec![], vec![0; 4], vec![0]]).contains("no step reads"));
        assert!(error([vec![], vec![], vec![0x05, 0]]).contains("end too early"));
    }
}
