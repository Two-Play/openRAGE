//! Pose matchers: the poses a character's body is compared with to find the animation that goes on from it, as
//! when getting up. GTA V has one a file (`.ypdb`), Red Dead Redemption 2 a dictionary of them (`.ypmd`).
//!
//! A sample is a frame of a clip: hash of the clip dictionary, hash of the clip, time, and where the bones are in
//! it. With the points come their weights, their box and the sum of the weights, which all follow from the points
//! and the weights of the bones, and are checked. The signature is that of the skeleton the bones are of.
//!
//! GTA V, no resource, packed without gaps: 0x21A, 0 (u32 both), 0 (u8), signature, samples (their count first:
//! u32, as for every list here), bones (u16, all of the skeleton), a weight for each, 1/30, 1, signature. A
//! sample: dictionary, clip, time, points (3 floats) of the bones with a weight, their weights, box, sum.
//!
//! Red Dead Redemption 2 (version 11): name `0x30` (lengths `0x38`+8), a map of 11 buckets `0x48`, count `0x58`,
//! 0x0100_0000, hash of the name `0x68`. An entry of the map: hash, matcher, next. A matcher (0x78 bytes): 1 at
//! `0x10`, the root `0x18`, samples `0x20` (addresses), bones `0x30` (tag and weight), name
//! `0x40`, an object that points back `0x60`, 1/30 `0x68`, characters `0x6C`, signature `0x70`. A sample
//! (0x30 bytes): dictionary, clip, time, flags, points `0x20`. The points (0x50 bytes): list of them (4 floats)
//! `0x00`, of their weights `0x10`, box `0x20` (filled up with the largest and the smallest float), sum `0x40`,
//! hash `0x44`. With two characters the points are those of the bones of the first, then of the second.
//!
//! Not known is how the hash comes from the points (the same points have the same one in every file; it is none of
//! the usual ones). So the points of Red Dead Redemption 2 cannot be changed, only samples of the file be taken
//! again, with another clip or time, or be removed.

use std::collections::{HashMap, hash_map};

use rage_core::bytes::LeRead;
use rage_resource::builder::{BlockId, Builder, Segment};
use rage_resource::{Resource, ResourceError};
use roxmltree::Node;

use crate::forms::Form;
use crate::world::path_xml::{Coverage, Fields, bad, items, position};
use crate::xml::{Writer, escape};

const ROOT: u64 = Resource::ROOT;
const ROOT_SIZE: usize = 0x70;
const BUCKETS: u32 = 11;
const MATCHER: usize = 0x78;
const OWNER: usize = 0x30;
const SAMPLE: usize = 0x30;
const POINTS: usize = 0x50;
/// Seconds a frame, as every file has them: a little less than a thirtieth.
const FRAME: u32 = 0x3D08_882F;
/// The first number of GTA V's files.
const MAGIC_V: u32 = 0x21A;

#[derive(Debug, Clone, PartialEq)]
struct Point {
    position: [f32; 3],
    /// Red Dead Redemption 2: the fourth number, 0 in all files but one.
    extra: u32,
}

#[derive(Debug, Clone, PartialEq)]
struct Sample {
    dictionary: u32,
    clip: u32,
    time: f32,
    /// Red Dead Redemption 2: 7, or 6 in a few.
    flags: u32,
    /// Red Dead Redemption 2: the hash of the points.
    hash: u32,
    points: Vec<Point>,
}

#[derive(Debug, Clone, PartialEq)]
struct Bone {
    tag: u32,
    weight: f32,
}

/// A pose matcher.
#[derive(Debug, Clone, PartialEq)]
struct Matcher {
    signature: u32,
    /// How many bodies a sample has the points of.
    characters: u32,
    bones: Vec<Bone>,
    samples: Vec<Sample>,
}

/// What a sample stores besides its points.
#[derive(Debug, Clone, PartialEq)]
struct Bounds {
    low: [f32; 3],
    high: [f32; 3],
    /// The sum of the weights.
    sum: f32,
}

impl Bounds {
    fn of(points: &[Point], weights: &[f32]) -> Self {
        let edge = |pick: fn(f32, f32) -> f32, start: f32| {
            [0, 1, 2].map(|i| points.iter().map(|p| p.position[i]).fold(start, pick))
        };
        let (low, high) = (edge(f32::min, f32::MAX), edge(f32::max, f32::MIN));
        Self { low, high, sum: weights.iter().sum() }
    }
}

fn floats(bytes: &[u8]) -> Vec<f32> {
    bytes.as_chunks().0.iter().map(|b| f32::from_le_bytes(*b)).collect()
}

fn float_bytes(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn finite(value: Option<f32>) -> Result<f32, ResourceError> {
    value.filter(|v| v.is_finite()).ok_or_else(|| bad("a time or weight that is no number"))
}

impl Point {
    fn write(&self, w: &mut Writer) {
        let [x, y, z] = self.position;
        let extra = if self.extra == 0 { String::new() } else { format!(" extra=\"{}\"", self.extra) };
        w.empty(3, &format!("Point x=\"{x}\" y=\"{y}\" z=\"{z}\"{extra}"));
    }

    fn parse(node: Node) -> Result<Self, ResourceError> {
        let f = Fields(node);
        f.only(&["x", "y", "z", "extra"])?;
        Ok(Self { position: f.position()?, extra: if f.has("extra") { f.number("extra")? } else { 0 } })
    }
}

impl Sample {
    fn write(&self, w: &mut Writer) {
        let Self { dictionary, clip, time, flags, hash, .. } = self;
        let mut tag = format!("Sample dictionary=\"0x{dictionary:08X}\" clip=\"0x{clip:08X}\" time=\"{time}\"");
        if (*flags, *hash) != (0, 0) {
            tag += &format!(" flags=\"{flags}\" hash=\"0x{hash:08X}\"");
        }
        w.open(2, &tag);
        self.points.iter().for_each(|p| p.write(w));
        w.close(2, "Sample");
    }

    fn parse(node: Node) -> Result<Self, ResourceError> {
        let f = Fields(node);
        f.only(&["dictionary", "clip", "time", "flags", "hash"])?;
        Ok(Self {
            dictionary: f.hash("dictionary")?,
            clip: f.hash("clip")?,
            time: f.float("time")?,
            flags: if f.has("flags") { f.number("flags")? } else { 0 },
            hash: if f.has("hash") { f.hash("hash")? } else { 0 },
            points: items(node, "Point")?.map(Point::parse).collect::<Result<_, _>>()?,
        })
    }
}

impl Matcher {
    /// The weights of a sample's points: GTA V has none of the bones without a weight.
    fn weights(&self, all: bool) -> Vec<f32> {
        let one: Vec<f32> = self.bones.iter().map(|b| b.weight).filter(|w| all || *w != 0.0).collect();
        one.repeat(self.characters as usize)
    }

    /// Refuses samples without a point for every weight.
    fn check(&self, all: bool) -> Result<Vec<f32>, ResourceError> {
        if !(1..=16).contains(&self.characters) {
            return Err(bad("a pose matcher is for 1 to 16 characters"));
        }
        let weights = self.weights(all);
        match self.samples.iter().position(|s| s.points.len() != weights.len()) {
            Some(i) => Err(bad(format!(
                "sample {i} has {} points; it needs {}, one for every bone with a weight",
                self.samples[i].points.len(),
                weights.len()
            ))),
            None => Ok(weights),
        }
    }

    /// The elements inside of the matcher's own.
    fn write(&self, w: &mut Writer) {
        for Bone { tag, weight } in &self.bones {
            w.empty(2, &format!("Bone tag=\"0x{tag:04X}\" weight=\"{weight}\""));
        }
        self.samples.iter().for_each(|s| s.write(w));
    }

    /// The matcher in the element `node`, whose attributes besides `more` are its own.
    fn parse(node: Node, more: &[&str]) -> Result<Self, ResourceError> {
        let f = Fields(node);
        f.only(&[&["signature", "characters"], more].concat())?;
        let characters = if f.has("characters") { f.number("characters")? } else { 1 };
        let mut out = Self { signature: f.hash("signature")?, characters, bones: Vec::new(), samples: Vec::new() };
        for child in node.children().filter(Node::is_element) {
            match child.tag_name().name() {
                "Bone" => {
                    let f = Fields(child);
                    f.only(&["tag", "weight"])?;
                    out.bones.push(Bone { tag: f.hash("tag")?, weight: f.float("weight")? });
                }
                "Sample" => out.samples.push(Sample::parse(child)?),
                other => return Err(bad(format!("<{other}> in a pose matcher, where only <Bone> and <Sample> go"))),
            }
        }
        Ok(out)
    }

    /// A sample changed (its `points` too), one more and one less.
    fn variants(&self, points: bool) -> Vec<Self> {
        let Some(last) = self.samples.last() else { return Vec::new() };
        let mut moved = self.clone();
        moved.samples[0].time += 1.0;
        if let Some(point) = moved.samples[0].points.first_mut().filter(|_| points) {
            point.position[1] += 1.0;
        }
        let mut added = self.clone();
        added.samples.push(Sample { clip: !last.clip, ..last.clone() });
        let mut removed = self.clone();
        removed.samples.remove(0);
        vec![moved, added, removed]
    }
}

/// Reads GTA V's file from its start to its end.
struct Reader<'a, 'r> {
    seen: &'a mut Coverage<'r>,
    at: u64,
}

impl<'r> Reader<'_, 'r> {
    fn bytes(&mut self, len: usize) -> Result<&'r [u8], ResourceError> {
        let bytes = self.seen.take(self.at, len)?;
        self.at += len as u64;
        Ok(bytes)
    }

    fn word(&mut self) -> Result<u32, ResourceError> {
        Ok(self.bytes(4)?.u32_at(0).unwrap_or(0))
    }

    /// A count and that many items of `size` bytes.
    fn list(&mut self, size: usize) -> Result<&'r [u8], ResourceError> {
        let count = self.word()? as usize;
        self.bytes(count.checked_mul(size).ok_or_else(|| bad("a list too long"))?)
    }

    /// A sample, with the weights and bounds stored with it.
    fn sample(&mut self) -> Result<(Sample, Vec<f32>, Bounds), ResourceError> {
        let (dictionary, clip) = (self.word()?, self.word()?);
        let time = finite(self.bytes(4)?.f32_at(0))?;
        let points = self.list(12)?.as_chunks::<12>().0.iter();
        let points = points.map(|p| Ok(Point { position: position(p, 0)?, extra: 0 }));
        let sample =
            Sample { dictionary, clip, time, flags: 0, hash: 0, points: points.collect::<Result<_, ResourceError>>()? };
        let weights = floats(self.list(4)?);
        let b = self.bytes(28)?;
        let bounds = Bounds { low: position(b, 0)?, high: position(b, 12)?, sum: finite(b.f32_at(24))? };
        Ok((sample, weights, bounds))
    }
}

/// GTA V's file (`.ypdb`).
#[derive(Debug, Clone, PartialEq)]
pub struct PoseMatcher(Matcher);

impl PoseMatcher {
    fn parts(&self) -> Result<Vec<u8>, ResourceError> {
        let m = &self.0;
        let weights = m.check(false)?;
        if m.characters != 1
            || m.samples.iter().any(|s| (s.flags, s.hash) != (0, 0) || s.points.iter().any(|p| p.extra != 0))
        {
            return Err(bad("characters, flags, hash and extra are of Red Dead Redemption 2 only"));
        }
        let count = |n: usize| (n as u32).to_le_bytes();
        let mut out =
            [&MAGIC_V.to_le_bytes()[..], &[0; 5], &m.signature.to_le_bytes(), &count(m.samples.len())].concat();
        for s in &m.samples {
            out.extend([s.dictionary.to_le_bytes(), s.clip.to_le_bytes(), s.time.to_le_bytes()].concat());
            out.extend(count(s.points.len()));
            s.points.iter().for_each(|p| out.extend(float_bytes(&p.position)));
            out.extend(count(weights.len()));
            out.extend(float_bytes(&weights));
            let bounds = Bounds::of(&s.points, &weights);
            out.extend(float_bytes(&[&bounds.low[..], &bounds.high, &[bounds.sum]].concat()));
        }
        out.extend(count(m.bones.len()));
        for bone in &m.bones {
            let tag = u16::try_from(bone.tag).map_err(|_| bad("the tag of a bone is at most 0xFFFF"))?;
            out.extend(tag.to_le_bytes());
        }
        out.extend(count(m.bones.len()));
        out.extend(float_bytes(&m.bones.iter().map(|b| b.weight).collect::<Vec<_>>()));
        out.extend([FRAME.to_le_bytes(), 1u32.to_le_bytes(), m.signature.to_le_bytes()].concat());
        Ok(out)
    }
}

impl Form for PoseMatcher {
    const ELEMENT: &'static str = "PoseMatcher";

    fn read(res: &Resource) -> Result<Self, ResourceError> {
        let mut seen = Coverage::new(res);
        let mut r = Reader { seen: &mut seen, at: ROOT };
        if r.word()? != MAGIC_V || r.bytes(5)? != [0; 5] {
            return Err(bad("not a pose matcher of GTA V"));
        }
        let signature = r.word()?;
        let samples = (0..r.word()?).map(|_| r.sample()).collect::<Result<Vec<_>, _>>()?;
        let tags = r.list(2)?.as_chunks().0;
        let weights = floats(r.list(4)?);
        let end = r.bytes(12)?;
        let known = end.u32_at(0) == Some(FRAME) && end.u32_at(4) == Some(1) && end.u32_at(8) == Some(signature);
        if !known || tags.len() != weights.len() || r.at - ROOT != res.system.len() as u64 {
            return Err(bad("the end of the pose matcher is not known"));
        }
        let bones = tags
            .iter()
            .zip(weights)
            .map(|(t, w)| Ok(Bone { tag: u16::from_le_bytes(*t).into(), weight: finite(Some(w))? }));
        let bones = bones.collect::<Result<_, ResourceError>>()?;
        let mut out = Matcher { signature, characters: 1, bones, samples: Vec::new() };
        let expected = out.weights(false);
        for (sample, weights, bounds) in samples {
            check_stored(&sample, &expected, &weights, &bounds)?;
            out.samples.push(sample);
        }
        out.check(false)?;
        seen.finish()?;
        Ok(Self(out))
    }

    fn write(&self, w: &mut Writer) {
        w.open(0, &format!("{} signature=\"0x{:08X}\"", Self::ELEMENT, self.0.signature));
        self.0.write(w);
        w.close(0, Self::ELEMENT);
    }

    fn parse(root: Node) -> Result<Self, ResourceError> {
        Matcher::parse(root, &[]).map(Self)
    }

    fn build(&self, _: &Resource) -> Result<Builder, ResourceError> {
        let mut b = Builder::new();
        b.add(Segment::System, self.parts()?);
        Ok(b)
    }

    fn count(&self) -> usize {
        self.0.samples.len()
    }

    fn variants(&self) -> Vec<Self> {
        self.0.variants(true).into_iter().map(Self).collect()
    }
}

/// What a sample has stored must be what is written for it.
fn check_stored(sample: &Sample, expected: &[f32], weights: &[f32], bounds: &Bounds) -> Result<(), ResourceError> {
    if weights != expected || Bounds::of(&sample.points, weights) != *bounds {
        return Err(bad("the weights or bounds of a sample do not fit its points"));
    }
    Ok(())
}

/// A matcher of a dictionary.
#[derive(Debug, Clone, PartialEq)]
struct Entry {
    /// The hash it is found by.
    name: u32,
    /// The file it was made from (`pack:/….pmdb`).
    source: String,
    matcher: Matcher,
}

/// Red Dead Redemption 2's file (`.ypmd`).
#[derive(Debug, Clone, PartialEq)]
pub struct PoseMatchers {
    /// In the order of the map.
    entries: Vec<Entry>,
}

/// Whether `bytes` hold the numbers (32 bits) of `known` where it has some, and zeros where it has not. What is
/// `elsewhere` is read by another part.
fn only_known(bytes: &[u8], known: &[(usize, u32)], elsewhere: &[std::ops::Range<usize>]) -> bool {
    (0..bytes.len()).step_by(4).filter(|at| !elsewhere.iter().any(|r| r.contains(at))).all(|at| {
        let wanted = known.iter().find(|k| k.0 == at).map_or(0, |k| k.1);
        bytes.u32_at(at) == Some(wanted)
    })
}

/// An object that only points back to `owner`, at `0x10`.
fn read_back(seen: &mut Coverage, at: Option<u64>, owner: u64) -> Result<(), ResourceError> {
    let b = seen.take(at.unwrap_or(0), OWNER)?;
    if b.u64_at(0x10) == Some(owner) && only_known(b, &[], std::slice::from_ref(&(0x10..0x18))) {
        return Ok(());
    }
    Err(bad("a pose matcher holds something unknown"))
}

/// Points, their weights, what else is stored of them and their hash.
type Points = (Vec<Point>, Vec<f32>, Bounds, u32);

fn read_points(seen: &mut Coverage, at: u64) -> Result<Points, ResourceError> {
    let head = seen.take(at, POINTS)?;
    let filler = [(0x2C, f32::MAX.to_bits()), (0x3C, f32::MIN.to_bits())];
    if !only_known(head, &filler, &[0..0x0C, 0x10..0x1C, 0x20..0x2C, 0x30..0x3C, 0x40..0x48]) {
        return Err(bad("the points of a sample hold something unknown"));
    }
    let points = seen.array(head, 0, 16)?.as_chunks::<16>().0.iter();
    let points = points.map(|p| Ok(Point { position: position(p, 0)?, extra: p.u32_at(12).unwrap_or(0) }));
    let points = points.collect::<Result<_, ResourceError>>()?;
    let weights = floats(seen.array(head, 0x10, 4)?);
    let bounds = Bounds { low: position(head, 0x20)?, high: position(head, 0x30)?, sum: finite(head.f32_at(0x40))? };
    Ok((points, weights, bounds, head.u32_at(0x44).unwrap_or(0)))
}

impl Entry {
    fn read(seen: &mut Coverage, name: u32, at: u64) -> Result<Self, ResourceError> {
        let head = seen.take(at, MATCHER)?;
        let known = [(0x10, 1), (0x68, FRAME)];
        if !only_known(head, &known, &[0x18..0x2C, 0x30..0x3C, 0x40..0x4C, 0x60..0x68, 0x6C..0x74]) {
            return Err(bad("a pose matcher holds something unknown"));
        }
        if head.u64_at(0x18) != Some(ROOT) {
            return Err(bad("a pose matcher of another dictionary"));
        }
        read_back(seen, head.u64_at(0x60), at)?;
        let source = seen.counted_string(head.u64_at(0x40).unwrap_or(0), head.u32_at(0x48).unwrap_or(0))?;
        let source = source.ok_or_else(|| bad("a pose matcher without a name"))?;
        let bones = seen.array(head, 0x30, 8)?.as_chunks::<8>().0.iter();
        let bones = bones.map(|b| Ok(Bone { tag: b.u32_at(0).unwrap_or(0), weight: finite(b.f32_at(4))? }));
        let [characters, signature] = [0x6C, 0x70].map(|at| head.u32_at(at).unwrap_or(0));
        let bones = bones.collect::<Result<_, ResourceError>>()?;
        let mut matcher = Matcher { signature, characters, bones, samples: Vec::new() };
        // Checks the number of characters.
        let expected = matcher.check(true)?;
        let mut shared = HashMap::new();
        for sample in seen.array(head, 0x20, 8)?.as_chunks().0 {
            matcher.samples.push(Self::sample(seen, u64::from_le_bytes(*sample), &expected, &mut shared)?);
        }
        matcher.check(true)?;
        Ok(Self { name, source, matcher })
    }

    /// `shared` has the points read so far by their address: samples of the same pose have the same ones.
    fn sample(
        seen: &mut Coverage,
        at: u64,
        expected: &[f32],
        shared: &mut HashMap<u64, Points>,
    ) -> Result<Sample, ResourceError> {
        let head = seen.take(at, SAMPLE)?;
        if !only_known(head, &[], &[0..0x10, 0x20..0x28]) {
            return Err(bad("a sample of a pose matcher holds something unknown"));
        }
        let [dictionary, clip, flags] = [0, 4, 12].map(|at| head.u32_at(at).unwrap_or(0));
        let place = head.u64_at(0x20).unwrap_or(0);
        let (points, weights, bounds, hash) = match shared.entry(place) {
            hash_map::Entry::Occupied(known) => known.get().clone(),
            hash_map::Entry::Vacant(new) => new.insert(read_points(seen, place)?).clone(),
        };
        let sample = Sample { dictionary, clip, time: finite(head.f32_at(8))?, flags, hash, points };
        check_stored(&sample, expected, &weights, &bounds)?;
        Ok(sample)
    }

    fn build(&self, b: &mut Builder, root: BlockId) -> Result<BlockId, ResourceError> {
        let m = &self.matcher;
        let weights = m.check(true)?;
        let mut head = vec![0; MATCHER];
        for (at, value) in [(0x10, 1), (0x68, FRAME), (0x6C, m.characters), (0x70, m.signature)] {
            head[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        let head = b.add(Segment::System, head);
        b.pointer(head, 0x18, root, 0);
        let owner = b.add(Segment::System, vec![0; OWNER]);
        b.pointer(head, 0x60, owner, 0);
        b.pointer(owner, 0x10, head, 0);
        let bones = m.bones.iter().flat_map(|x| [x.tag.to_le_bytes(), x.weight.to_le_bytes()].concat());
        b.add_array(head, 0x30, bones.collect(), 8)?;
        b.add_counted_string(head, 0x40, &self.source)?;
        if let Some(list) = b.add_array(head, 0x20, vec![0; m.samples.len() * 8], 8)? {
            for (i, sample) in m.samples.iter().enumerate() {
                let sample = build_sample(b, sample, &weights)?;
                b.pointer(list, i * 8, sample, 0);
            }
        }
        Ok(head)
    }

    fn write(&self, w: &mut Writer) {
        let m = &self.matcher;
        w.open(
            1,
            &format!(
                "Matcher name=\"0x{:08X}\" source=\"{}\" characters=\"{}\" signature=\"0x{:08X}\"",
                self.name,
                escape(&self.source),
                m.characters,
                m.signature
            ),
        );
        m.write(w);
        w.close(1, "Matcher");
    }

    fn parse(node: Node) -> Result<Self, ResourceError> {
        let f = Fields(node);
        let matcher = Matcher::parse(node, &["name", "source"])?;
        Ok(Self { name: f.hash("name")?, source: f.text("source")?.to_owned(), matcher })
    }
}

fn build_sample(b: &mut Builder, sample: &Sample, weights: &[f32]) -> Result<BlockId, ResourceError> {
    let words = [sample.dictionary, sample.clip, sample.time.to_bits(), sample.flags];
    let mut head: Vec<u8> = words.iter().flat_map(|v| v.to_le_bytes()).collect();
    head.resize(SAMPLE, 0);
    let head = b.add(Segment::System, head);
    let Bounds { low, high, sum } = Bounds::of(&sample.points, weights);
    let mut points = vec![0; 0x20];
    points.extend(float_bytes(&[&low[..], &[f32::MAX], &high, &[f32::MIN, sum]].concat()));
    points.extend(sample.hash.to_le_bytes());
    points.resize(POINTS, 0);
    let points = b.add(Segment::System, points);
    b.pointer(head, 0x20, points, 0);
    let list = sample.points.iter().flat_map(|p| [&float_bytes(&p.position)[..], &p.extra.to_le_bytes()].concat());
    b.add_array(points, 0, list.collect(), 16)?;
    b.add_array(points, 0x10, float_bytes(weights), 4)?;
    Ok(head)
}

impl PoseMatchers {
    /// The matchers in the order the map gives them.
    fn new(mut entries: Vec<Entry>) -> Self {
        entries.sort_by_key(|e| e.name % BUCKETS);
        Self { entries }
    }

    fn samples(&self) -> impl Iterator<Item = &Sample> {
        self.entries.iter().flat_map(|e| &e.matcher.samples)
    }

    /// Refuses points that are not in `original`: their hash would be wrong.
    fn check_points(&self, original: &Self) -> Result<(), ResourceError> {
        let known: std::collections::HashMap<u32, &[Point]> =
            original.samples().map(|s| (s.hash, s.points.as_slice())).collect();
        match self.samples().find(|s| known.get(&s.hash) != Some(&s.points.as_slice())) {
            Some(s) => Err(bad(format!(
                "the sample of clip 0x{:08X} has points that are not in the file: they go with a hash nobody knows \
                 how to calculate, so points and hash can only be taken over from another sample",
                s.clip
            ))),
            None => Ok(()),
        }
    }
}

impl Form for PoseMatchers {
    const ELEMENT: &'static str = "PoseMatchers";

    fn read(res: &Resource) -> Result<Self, ResourceError> {
        let mut seen = Coverage::new(res);
        let root = seen.take(ROOT, ROOT_SIZE)?;
        seen.pages_info(ROOT)?;
        let known = [(0x50, BUCKETS), (0x5C, 0x0100_0000)];
        if !only_known(root, &known, &[0..0x10, 0x38..0x44, 0x48..0x50, 0x58..0x5C, 0x68..0x6C]) {
            return Err(bad("unknown values in the root of the pose matchers"));
        }
        seen.counted_string(root.u64_at(0x38).unwrap_or(0), root.u32_at(0x40).unwrap_or(0))?;
        let buckets = seen.list(root.u64_at(0x48).unwrap_or(0), BUCKETS as usize, 8)?;
        let mut entries = Vec::new();
        for (bucket, first) in (0..).zip(buckets.as_chunks().0) {
            let mut next = u64::from_le_bytes(*first);
            while next != 0 {
                let entry = seen.take(next, 24)?;
                let name = entry.u64_at(0).unwrap_or(0);
                let name = u32::try_from(name).ok().filter(|n| n % BUCKETS == bucket);
                let name = name.ok_or_else(|| bad("a name in the wrong place of the map"))?;
                entries.push(Entry::read(&mut seen, name, entry.u64_at(8).unwrap_or(0))?);
                next = entry.u64_at(16).unwrap_or(0);
            }
        }
        if root.u32_at(0x58) != Some(entries.len() as u32) {
            return Err(bad("the map holds another number of pose matchers than it says"));
        }
        seen.finish()?;
        Ok(Self { entries })
    }

    fn write(&self, w: &mut Writer) {
        w.open(0, Self::ELEMENT);
        self.entries.iter().for_each(|e| e.write(w));
        w.close(0, Self::ELEMENT);
    }

    fn parse(root: Node) -> Result<Self, ResourceError> {
        Ok(Self::new(items(root, "Matcher")?.map(Entry::parse).collect::<Result<_, _>>()?))
    }

    fn build(&self, template: &Resource) -> Result<Builder, ResourceError> {
        self.check_points(&Self::read(template)?)?;
        let head = template.bytes(ROOT, ROOT_SIZE)?;
        let name =
            Coverage::new(template).counted_string(head.u64_at(0x38).unwrap_or(0), head.u32_at(0x40).unwrap_or(0))?;
        let mut root = head.to_vec();
        root[0x58..0x5C].copy_from_slice(&(self.entries.len() as u32).to_le_bytes());
        let mut b = Builder::new();
        let root = b.add(Segment::System, root);
        b.add_pages_info(root, 0x08);
        if let Some(name) = name {
            b.add_counted_string(root, 0x38, &name)?;
        }
        let buckets = b.add(Segment::System, vec![0; BUCKETS as usize * 8]);
        b.pointer(root, 0x48, buckets, 0);
        // Where the address of the next entry of each bucket goes.
        let mut ends: Vec<_> = (0..BUCKETS as usize).map(|i| (buckets, i * 8)).collect();
        let mut names = std::collections::HashSet::new();
        for e in &self.entries {
            if !names.insert(e.name) {
                return Err(bad(format!("the name 0x{:08X} is there twice", e.name)));
            }
            let matcher = e.build(&mut b, root)?;
            let entry = b.add(Segment::System, [&u64::from(e.name).to_le_bytes()[..], &[0; 16]].concat());
            b.pointer(entry, 8, matcher, 0);
            let end = &mut ends[(e.name % BUCKETS) as usize];
            b.pointer(end.0, end.1, entry, 0);
            *end = (entry, 16);
        }
        Ok(b)
    }

    fn count(&self) -> usize {
        self.samples().count()
    }

    fn variants(&self) -> Vec<Self> {
        let Some(last) = self.entries.last() else { return Vec::new() };
        let with = |matcher| {
            let mut new = self.clone();
            if let Some(entry) = new.entries.last_mut() {
                entry.matcher = matcher;
            }
            new
        };
        let mut out: Vec<Self> = last.matcher.variants(false).into_iter().map(with).collect();
        let more = Entry { name: last.name ^ 1, ..last.clone() };
        out.push(Self::new([&self.entries[..], &[more]].concat()));
        out.push(Self::new(self.entries[1..].to_vec()));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::{Kind, plain, tests::rdr2};

    fn matcher(characters: u32, hash: u32) -> Matcher {
        let bone = |(i, weight): (u32, &f32)| Bone { tag: 0xFF00 + i, weight: *weight };
        let bones: Vec<_> = (0..).zip(&[1.0, 0.0, 0.2]).map(bone).collect();
        let count = if hash == 0 { 2 } else { 3 * characters };
        let sample = |i: u32| Sample {
            dictionary: 0x1234,
            clip: i,
            time: i as f32 / 3.0,
            flags: if hash == 0 { 0 } else { 7 },
            hash: hash * (i + 1),
            points: (0..count).map(|p| Point { position: [p as f32, -0.1 * i as f32, 1e-9], extra: 0 }).collect(),
        };
        Matcher { signature: 0xDEAD_BEEF, characters, bones, samples: (0..5).map(sample).collect() }
    }

    fn file_v() -> Resource {
        Resource { version: 0, system: PoseMatcher(matcher(1, 0)).parts().unwrap(), graphics: Vec::new() }
    }

    fn entries() -> Vec<Entry> {
        let entry = |(name, characters)| Entry {
            name,
            source: format!("pack:/{name}.pmdb"),
            matcher: matcher(characters, name * 100),
        };
        [(5, 1), (16, 2), (3, 1)].map(entry).to_vec()
    }

    /// A file with [`entries`], laid out over one without any.
    fn file_rdr2() -> Resource {
        let mut root = vec![0; ROOT_SIZE];
        root[0x50] = BUCKETS as u8;
        root[0x5F] = 1;
        root[0x68..0x6C].copy_from_slice(&7u32.to_le_bytes());
        let mut b = Builder::new();
        let root = b.add(Segment::System, root);
        b.add_pages_info(root, 8);
        b.add_counted_string(root, 0x38, "male").unwrap();
        let buckets = b.add(Segment::System, vec![0; 88]);
        b.pointer(root, 0x48, buckets, 0);
        let mut res = b.build_one_page(11).unwrap();
        assert!(PoseMatchers::read(&res).unwrap().entries.is_empty());
        // Entries one by one, so that all points come from the file before.
        for e in entries() {
            let mut b = Builder::new();
            let root = b.add(Segment::System, res.system[..ROOT_SIZE].to_vec());
            b.data_mut(root)[0x58] = 1;
            b.add_pages_info(root, 8);
            b.add_counted_string(root, 0x38, "male").unwrap();
            let buckets = b.add(Segment::System, vec![0; 88]);
            b.pointer(root, 0x48, buckets, 0);
            let built = e.build(&mut b, root).unwrap();
            let entry = b.add(Segment::System, [&u64::from(e.name).to_le_bytes()[..], &[0; 16]].concat());
            b.pointer(entry, 8, built, 0);
            b.pointer(buckets, (e.name % BUCKETS) as usize * 8, entry, 0);
            res = b.build_one_page(11).unwrap();
        }
        res
    }

    #[test]
    fn gta5_files_go_to_xml_and_back() {
        let res = file_v();
        assert_eq!(PoseMatcher::read(&res).unwrap().0, matcher(1, 0));
        assert_eq!(Kind::PoseMatcher.check(&res, plain).unwrap(), 5);
        // What a build gives is the file itself.
        let same = PoseMatcher::read(&res).unwrap().build(&res).unwrap();
        assert_eq!(plain(same, &res).unwrap().system, res.system);
    }

    #[test]
    fn gta5_points_follow_the_weights_of_the_bones() {
        let res = file_v();
        let (xml, _) = Kind::PoseMatcher.to_xml(&res).unwrap();
        for (old, new) in [
            ("tag=\"0xFF01\" weight=\"0\"", "tag=\"0xFF01\" weight=\"1\""),
            ("tag=\"0xFF01\"", "tag=\"0x1FF01\""),
            (" time=\"0\"", " time=\"0\" flags=\"7\""),
            (" signature", " characters=\"2\" signature"),
        ] {
            assert!(xml.contains(old), "{xml}");
            assert!(Kind::PoseMatcher.from_xml(&res, &xml.replacen(old, new, 1)).is_err(), "{new}");
        }
        for (at, value) in [(0, 0), (4, 1), (res.system.len() - 5, 1), (0x2C, 9)] {
            let mut other = res.clone();
            other.system[at] = value;
            assert!(PoseMatcher::read(&other).is_err(), "{at:#x}");
        }
        let longer = Resource { system: [&res.system[..], &[0]].concat(), ..res };
        assert!(PoseMatcher::read(&longer).is_err());
    }

    #[test]
    fn rdr2_files_go_to_xml_and_back() {
        let res = file_rdr2();
        assert_eq!(PoseMatchers::read(&res).unwrap().entries, entries()[2..]);
        assert_eq!(Kind::PoseMatchers.check(&res, rdr2).unwrap(), 5);
        let form = PoseMatchers::read(&res).unwrap();
        // Two in the same bucket stay in their order.
        let two = [3, 14].map(|name| Entry { name, ..form.entries[0].clone() });
        let new = rdr2(PoseMatchers::new(two.to_vec()).build(&res).unwrap(), &res).unwrap();
        assert_eq!(PoseMatchers::read(&new).unwrap().entries, two);
        assert_eq!(new.u32(ROOT + 0x68).unwrap(), 7);
        let twice = PoseMatchers::new([form.entries.clone(), form.entries].concat());
        assert!(twice.build(&res).is_err());
    }

    #[test]
    fn rdr2_points_cannot_be_changed() {
        let res = file_rdr2();
        let (xml, _) = Kind::PoseMatchers.to_xml(&res).unwrap();
        for (old, new) in [("x=\"1\"", "x=\"2\""), ("hash=\"0x0000012C\"", "hash=\"0x0000012D\"")] {
            assert!(xml.contains(old), "{xml}");
            assert!(Kind::PoseMatchers.from_xml(&res, &xml.replacen(old, new, 1)).is_err(), "{new}");
        }
        assert!(Kind::PoseMatchers.from_xml(&res, &xml.replacen("time=\"0\"", "time=\"9\"", 1)).unwrap().is_some());
        assert!(PoseMatchers::read(&Resource { system: vec![0; 0x100], ..res }).is_err());
    }
}
