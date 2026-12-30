//! Frame filters (`.yfd`): which bones an animation moves, and how much, when it plays over another. GTA V
//! (version 4) and Red Dead Redemption 2 (version 5).
//!
//! The file is a dictionary (see [`dictionary`](crate::world::path_xml::Dictionary)). A filter has 64 bytes: 1 at
//! `0x08`, signature `0x0C`, its class `0x10` (4; Red Dead Redemption 2: 14). Then
//!
//! * GTA V: tracks `0x18`, weights `0x28` (floats). A track (8 bytes): kind (always 0), track, bone (u16), which
//!   weight (u32). They are in the order of track and bone. The signature is the CRC-32 of tracks and weights.
//! * Red Dead Redemption 2: name of the source file `0x18` (its length, and that with the zero, u16 `0x20`), tracks
//!   `0x28`. A track (40 bytes): kind, track, bone, weight (float), the names of the bones it is for (`SKEL_*`;
//!   only kind 1 has them, with bone 0xFFFF) `0x08`, zeros. The signature is the CRC-32 of names, weight, bone,
//!   kind and track of all tracks.
//!
//! The game tells filters apart by their signature, so a changed filter gets a new one.

use flate2::Crc;
use rage_core::bytes::LeRead;
use rage_resource::builder::{BlockId, Builder, Segment};
use rage_resource::{Resource, ResourceError};
use roxmltree::Node;

use crate::forms::Form;
use crate::world::path_xml::{Coverage, Dictionary, Fields, bad, items};
use crate::xml::{Writer, escape};

/// The version of Red Dead Redemption 2's files.
const RDR2: u32 = 5;
const FILTER: usize = 0x40;
const TRACK_V: usize = 8;
const TRACK_RDR2: usize = 40;
/// The class of the filters of a game.
const CLASS_V: u32 = 4;
const CLASS_RDR2: u32 = 14;

#[derive(Debug, Clone, PartialEq)]
enum Weight {
    /// GTA V: a place in the filter's list of weights.
    Group(u32),
    /// Red Dead Redemption 2.
    Own(f32),
}

#[derive(Debug, Clone, PartialEq)]
struct Track {
    kind: u8,
    track: u8,
    bone: u16,
    weight: Weight,
    /// Red Dead Redemption 2: the names of the bones, with `*` for any letters.
    bones: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
struct Filter {
    name: u32,
    /// Red Dead Redemption 2: the file it was made from.
    source: Option<String>,
    /// GTA V.
    weights: Vec<f32>,
    tracks: Vec<Track>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FrameFilters {
    filters: Vec<Filter>,
}

fn finite(value: Option<f32>) -> Result<f32, ResourceError> {
    value.filter(|v| v.is_finite()).ok_or_else(|| bad("a weight that is no number"))
}

/// The CRC-32 of the parts one after the other.
fn signature<'a>(parts: impl Iterator<Item = &'a [u8]>) -> u32 {
    let mut crc = Crc::new();
    parts.for_each(|p| crc.update(p));
    crc.sum()
}

impl Track {
    fn read_v(t: &[u8]) -> Self {
        let weight = Weight::Group(t.u32_at(4).unwrap_or(0));
        Self { kind: t[0], track: t[1], bone: t.u16_at(2).unwrap_or(0), weight, bones: None }
    }

    fn read_rdr2(seen: &mut Coverage, t: &[u8]) -> Result<Self, ResourceError> {
        let bones = seen.counted_string(t.u64_at(8).unwrap_or(0), t.u32_at(16).unwrap_or(0))?;
        if t[20..].iter().any(|b| *b != 0) {
            return Err(bad("a track of a filter holds something unknown"));
        }
        let weight = Weight::Own(finite(t.f32_at(4))?);
        Ok(Self { kind: t[0], track: t[1], bone: t.u16_at(2).unwrap_or(0), weight, bones })
    }

    fn write(&self, w: &mut Writer) {
        let Self { kind, track, bone, .. } = self;
        let mut tag = format!("Track track=\"{track}\" bone=\"0x{bone:04X}\"");
        match self.weight {
            Weight::Group(group) => tag += &format!(" group=\"{group}\""),
            Weight::Own(weight) => tag += &format!(" weight=\"{weight}\""),
        }
        if *kind != 0 {
            tag += &format!(" kind=\"{kind}\"");
        }
        if let Some(bones) = &self.bones {
            tag += &format!(" bones=\"{}\"", escape(bones));
        }
        w.empty(2, &tag);
    }

    fn parse(node: Node) -> Result<Self, ResourceError> {
        let f = Fields(node);
        f.only(&["track", "bone", "group", "weight", "kind", "bones"])?;
        let weight = match (f.has("group"), f.has("weight")) {
            (true, false) => Weight::Group(f.number("group")?),
            (false, true) => Weight::Own(f.float("weight")?),
            _ => return Err(f.error("group or weight", "is needed, one of them")),
        };
        Ok(Self {
            kind: if f.has("kind") { f.number("kind")? } else { 0 },
            track: f.number("track")?,
            bone: u16::try_from(f.hash("bone")?).map_err(|_| f.error("bone", "is at most 0xFFFF"))?,
            weight,
            bones: if f.has("bones") { Some(f.text("bones")?.to_owned()) } else { None },
        })
    }

    /// Kind, track and bone.
    fn head(&self) -> [u8; 4] {
        let [low, high] = self.bone.to_le_bytes();
        [self.kind, self.track, low, high]
    }
}

impl Filter {
    fn read(seen: &mut Coverage, (name, at): (u32, u64), version: u32) -> Result<Self, ResourceError> {
        let head = seen.take(at, FILTER)?;
        let word = |at: usize| head.u32_at(at).unwrap_or(0);
        let class = if version == RDR2 { CLASS_RDR2 } else { CLASS_V };
        if (word(0x08), word(0x10), word(0x14)) != (1, class, 0) || head[0x38..].iter().any(|b| *b != 0) {
            return Err(bad("a filter holds something unknown"));
        }
        let filter = if version == RDR2 { Self::read_rdr2(seen, name, head)? } else { Self::read_v(seen, name, head)? };
        if filter.signature() != word(0x0C) {
            return Err(bad("a filter whose signature does not fit what is in it"));
        }
        Ok(filter)
    }

    fn read_v(seen: &mut Coverage, name: u32, head: &[u8]) -> Result<Self, ResourceError> {
        let tracks = seen.array(head, 0x18, TRACK_V)?;
        let weights = seen.array(head, 0x28, 4)?;
        let filter = Self {
            name,
            source: None,
            weights: (0..weights.len() / 4).map(|i| finite(weights.f32_at(i * 4))).collect::<Result<_, _>>()?,
            tracks: tracks.as_chunks::<TRACK_V>().0.iter().map(|t| Track::read_v(t)).collect(),
        };
        if filter.sorted().map(|t| t.head()).ne(filter.tracks.iter().map(Track::head)) {
            return Err(bad("the tracks of a filter are not in order"));
        }
        Ok(filter)
    }

    fn read_rdr2(seen: &mut Coverage, name: u32, head: &[u8]) -> Result<Self, ResourceError> {
        let source = seen.counted_string(head.u64_at(0x18).unwrap_or(0), head.u32_at(0x20).unwrap_or(0))?;
        if head.u32_at(0x24) != Some(0) || source.is_none() {
            return Err(bad("a filter without the name of its source"));
        }
        let tracks = seen.array(head, 0x28, TRACK_RDR2)?;
        let tracks = tracks.as_chunks::<TRACK_RDR2>().0.iter().map(|t| Track::read_rdr2(seen, t));
        Ok(Self { name, source, weights: Vec::new(), tracks: tracks.collect::<Result<_, _>>()? })
    }

    /// The tracks in the order GTA V has them.
    fn sorted(&self) -> impl Iterator<Item = &Track> {
        let mut tracks: Vec<&Track> = self.tracks.iter().collect();
        tracks.sort_by_key(|t| (t.track, t.bone));
        tracks.into_iter()
    }

    fn signature(&self) -> u32 {
        if self.source.is_none() {
            let (tracks, weights) = self.bytes_v();
            return signature([&tracks[..], &weights].into_iter());
        }
        let parts: Vec<Vec<u8>> = self
            .tracks
            .iter()
            .map(|t| {
                let [kind, track, low, high] = t.head();
                let bones = t.bones.as_deref().unwrap_or_default();
                [bones.as_bytes(), &t.weight_bytes(), &[low, high, kind, track]].concat()
            })
            .collect();
        signature(parts.iter().map(Vec::as_slice))
    }

    /// The tracks and weights of GTA V.
    fn bytes_v(&self) -> (Vec<u8>, Vec<u8>) {
        let tracks = self.sorted().flat_map(|t| t.head().into_iter().chain(t.weight_bytes())).collect();
        (tracks, self.weights.iter().flat_map(|w| w.to_le_bytes()).collect())
    }

    /// Refuses what the game with these files cannot take.
    fn check(&self, version: u32) -> Result<(), ResourceError> {
        let rdr2 = version == RDR2;
        let error = |why: &str| Err(bad(format!("filter 0x{:08X} {why}", self.name)));
        if self.source.is_some() != rdr2 || rdr2 && !self.weights.is_empty() {
            return error("is one of the other game: a source goes with Red Dead Redemption 2, weights with GTA V");
        }
        let fits = |t: &Track| match t.weight {
            Weight::Group(g) => !rdr2 && (g as usize) < self.weights.len() && t.bones.is_none(),
            Weight::Own(_) => rdr2,
        };
        if !self.tracks.iter().all(fits) {
            return error("has a track whose weight does not exist, or is one of the other game");
        }
        let heads: Vec<_> = self.sorted().map(|t| (t.track, t.bone)).collect();
        if !rdr2 && heads.windows(2).any(|w| w[0] == w[1]) {
            return error("has a bone twice");
        }
        Ok(())
    }

    fn build_tracks_rdr2(&self, b: &mut Builder, head: BlockId) -> Result<(), ResourceError> {
        let mut tracks = Vec::with_capacity(self.tracks.len() * TRACK_RDR2);
        for t in &self.tracks {
            tracks.extend(t.head());
            tracks.extend(t.weight_bytes());
            tracks.resize(tracks.len() + TRACK_RDR2 - 8, 0);
        }
        let Some(tracks) = b.add_array(head, 0x28, tracks, TRACK_RDR2)? else { return Ok(()) };
        let mut named = self.tracks.iter().enumerate().filter_map(|(i, t)| Some((i, t.bones.as_ref()?)));
        named.try_for_each(|(i, bones)| b.add_counted_string(tracks, i * TRACK_RDR2 + 8, bones).map(|_| ()))
    }

    fn build(&self, b: &mut Builder, class: &[u8]) -> Result<BlockId, ResourceError> {
        let mut head = [class, &1u32.to_le_bytes(), &self.signature().to_le_bytes()].concat();
        let rdr2 = self.source.is_some();
        head.extend((if rdr2 { CLASS_RDR2 } else { CLASS_V }).to_le_bytes());
        head.resize(FILTER, 0);
        let head = b.add(Segment::System, head);
        if let Some(source) = &self.source {
            b.add_counted_string(head, 0x18, source)?;
            self.build_tracks_rdr2(b, head)?;
        } else {
            let (tracks, weights) = self.bytes_v();
            b.add_array(head, 0x18, tracks, TRACK_V)?;
            b.add_array(head, 0x28, weights, 4)?;
        }
        Ok(head)
    }

    fn write(&self, w: &mut Writer) {
        let source = self.source.as_ref().map(|s| format!(" source=\"{}\"", escape(s))).unwrap_or_default();
        w.open(1, &format!("Filter name=\"0x{:08X}\"{source}", self.name));
        for weight in &self.weights {
            w.empty(2, &format!("Weight value=\"{weight}\""));
        }
        self.tracks.iter().for_each(|t| t.write(w));
        w.close(1, "Filter");
    }

    fn parse(node: Node) -> Result<Self, ResourceError> {
        let f = Fields(node);
        f.only(&["name", "source"])?;
        let source = if f.has("source") { Some(f.text("source")?.to_owned()) } else { None };
        let mut filter = Self { name: f.hash("name")?, source, weights: Vec::new(), tracks: Vec::new() };
        for child in node.children().filter(Node::is_element) {
            match child.tag_name().name() {
                "Weight" => {
                    let f = Fields(child);
                    f.only(&["value"])?;
                    filter.weights.push(f.float("value")?);
                }
                "Track" => filter.tracks.push(Track::parse(child)?),
                other => return Err(bad(format!("<{other}> in <Filter>, where only <Weight> and <Track> go"))),
            }
        }
        Ok(filter)
    }
}

impl Track {
    fn weight_bytes(&self) -> [u8; 4] {
        match self.weight {
            Weight::Group(group) => group.to_le_bytes(),
            Weight::Own(weight) => weight.to_le_bytes(),
        }
    }
}

impl Form for FrameFilters {
    const ELEMENT: &'static str = "FrameFilters";

    fn read(res: &Resource) -> Result<Self, ResourceError> {
        let mut seen = Coverage::new(res);
        let entries = Dictionary::read(&mut seen)?;
        let filters = entries.into_iter().map(|e| Filter::read(&mut seen, e, res.version));
        let form = Self { filters: filters.collect::<Result<_, _>>()? };
        seen.finish()?;
        Ok(form)
    }

    fn write(&self, w: &mut Writer) {
        w.open(0, Self::ELEMENT);
        self.filters.iter().for_each(|f| f.write(w));
        w.close(0, Self::ELEMENT);
    }

    fn parse(root: Node) -> Result<Self, ResourceError> {
        Ok(Self { filters: items(root, "Filter")?.map(Filter::parse).collect::<Result<_, _>>()? })
    }

    fn build(&self, template: &Resource) -> Result<Builder, ResourceError> {
        self.filters.iter().try_for_each(|f| f.check(template.version))?;
        // The class of the filters, in GTA V an address that differs between its editions.
        let first = Dictionary::read(&mut Coverage::new(template))?.first().map(|e| e.1);
        let class = first.ok_or_else(|| bad("a file without filters is no template"))?;
        let class = template.bytes(class, 8)?;
        let (mut b, root) = Dictionary::start(template)?;
        let mut entries = Vec::new();
        for filter in &self.filters {
            entries.push((filter.name, filter.build(&mut b, class)?));
        }
        Dictionary::finish(&mut b, root, entries)?;
        Ok(b)
    }

    fn count(&self) -> usize {
        self.filters.iter().map(|f| f.tracks.len()).sum()
    }

    fn variants(&self) -> Vec<Self> {
        let Some(i) = self.filters.iter().position(|f| !f.tracks.is_empty()) else { return Vec::new() };
        let mut changed = self.clone();
        let filter = &mut changed.filters[i];
        match filter.weights.first_mut() {
            Some(weight) => *weight += 0.25,
            None => filter.tracks[0].weight = Weight::Own(0.123),
        }
        let mut added = self.clone();
        let name = (0..).find(|n| self.filters.iter().all(|f| f.name != *n)).unwrap_or(0);
        added.filters.insert(0, Filter { name, ..self.filters[i].clone() });
        added.filters[i + 1].tracks.pop();
        let mut removed = self.clone();
        removed.filters.remove(i);
        vec![changed, added, removed]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::Kind;
    use crate::forms::tests::{gta5, laid_out, rdr2};

    fn template(version: u32, class: u32) -> Resource {
        let mut b = Builder::new();
        let mut root = vec![0; 0x40];
        root[0x18] = 1;
        let root = b.add(Segment::System, root);
        b.add_pages_info(root, 8);
        let mut filter = vec![0xAB; 8];
        filter.extend([1, 0, class, 0].map(u32::to_le_bytes).concat());
        filter.resize(FILTER, 0);
        let filter = b.add(Segment::System, filter);
        if version == RDR2 {
            b.add_counted_string(filter, 0x18, "pack:/old.iff").unwrap();
        }
        Dictionary::finish(&mut b, root, vec![(7, filter)]).unwrap();
        b.build_one_page(version).unwrap()
    }

    const V: &str = "<FrameFilters>\n <Filter name=\"0x00000001\">\n  <Weight value=\"0.5\" />\n  <Weight value=\"1\" />\n  \
                     <Track track=\"0\" bone=\"0x8CBD\" group=\"1\" />\n  <Track track=\"1\" bone=\"0x0FF9\" group=\"0\" />\n \
                     </Filter>\n</FrameFilters>";
    const R: &str = "<FrameFilters>\n <Filter name=\"0x00000001\" source=\"pack:/a.iff\">\n  \
                     <Track track=\"1\" bone=\"0xFFFF\" weight=\"0.5\" kind=\"1\" bones=\"SKEL_*\" />\n  \
                     <Track track=\"0\" bone=\"0x0FF9\" weight=\"1\" />\n </Filter>\n</FrameFilters>";

    #[test]
    fn filters_of_both_games_go_to_xml_and_back() {
        for (version, class, layout, xml) in [(4, CLASS_V, gta5 as crate::forms::Layout, V), (5, CLASS_RDR2, rdr2, R)] {
            let old = template(version, class);
            let new = laid_out(Kind::FrameFilters.from_xml(&old, xml).unwrap(), layout, &old);
            let (text, count) = Kind::FrameFilters.to_xml(&new).unwrap();
            assert!(text.contains(xml.trim()), "{text}");
            assert_eq!(count, 2);
            assert_eq!(Kind::FrameFilters.check(&new, layout).unwrap(), 2);
            // The class of the filters is the one of the file.
            let first = Dictionary::read(&mut Coverage::new(&new)).unwrap()[0].1;
            assert_eq!(new.bytes(first, 8).unwrap(), [0xAB; 8]);
        }
    }

    #[test]
    fn signatures_are_those_of_the_games() {
        let parse = |xml: &str| -> Filter {
            let doc = roxmltree::Document::parse(xml).unwrap();
            Filter::parse(doc.root_element()).unwrap()
        };
        let empty = parse("<Filter name=\"1\" source=\"a\"/>");
        assert_eq!(empty.signature(), 0);
        let one = parse("<Filter name=\"1\" source=\"a\"><Track track=\"1\" bone=\"0xD722\" weight=\"1\"/></Filter>");
        assert_eq!(one.signature(), 0xAD19_9070);
    }

    #[test]
    fn filters_the_game_cannot_take_are_refused() {
        let (v, r) = (template(4, CLASS_V), template(5, CLASS_RDR2));
        let refused = |res: &Resource, xml: &str| Kind::FrameFilters.from_xml(res, xml).is_err();
        assert!(refused(&v, R) && refused(&r, V), "the other game's");
        assert!(refused(&v, &V.replace("group=\"1\"", "group=\"2\"")), "a weight that does not exist");
        assert!(refused(&v, &V.replace("track=\"1\" bone=\"0x0FF9\"", "track=\"0\" bone=\"0x8CBD\"")), "a bone twice");
        assert!(refused(&v, &V.replace("group=\"1\"", "")) && refused(&v, &V.replace("Weight", "Wait")));
        let twice = V.replace("</FrameFilters>", "<Filter name=\"1\"/></FrameFilters>");
        assert!(refused(&v, &twice), "a name twice");
    }
}
