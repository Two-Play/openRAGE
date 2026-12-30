//! Move networks (`.mrf`) of GTA V and Red Dead Redemption 2 as XML in which the numbers can be changed. A network says how the clips of a
//! task are blended: state machines with states, whose content is a tree of clips, blends and filters.
//!
//! The file is no resource: `MoVE`, version 2, size less the header (32 bytes) at `0x14`; the triggers and the flags
//! (each a count, then name and bit), then the first node. All links are relative to where they are stored.
//!
//! * Node: type (u16), index (u16), name; [`NODES`] says what follows for those with flags.
//! * State machine and state: first node `0x08`, whether there are events for entering and leaving `0x10`, numbers
//!   of states `0x12` and transitions `0x13`, the names of the events `0x14`, transitions `0x1C`. A state machine
//!   has its states behind (name, node), one inside a tree the node to fall back to before them; a state has four
//!   lists `0x20` (address, count): inputs (12), events (8), outputs (12) and operations.
//! * Transition: flags with its size (14 bits from bit 4) and number of conditions (4 from bit 20), synchronised
//!   tags, duration, names of the parameters for it and for the progress, target; conditions; filter.
//! * Operation: 8 bytes, then steps up to one of type 0.
//!
//! Red Dead Redemption 2 has version 11, see [`rdr2`].

use rage_core::bytes::LeRead;
use rage_resource::{Resource, ResourceError};

use crate::sheet::{Attributes, Number, Sheet, Table};
use crate::world::path_xml::{Coverage, bad};

mod rdr2;

const ROOT: u64 = Resource::ROOT;
const HEADER: usize = 32;
/// GTA V's version.
const VERSION: u32 = 2;
const VERSION_RDR2: u32 = 11;
const STATE_MACHINE: u16 = 1;
/// A state machine inside the tree of a state.
const INNER_MACHINE: u16 = 3;
const STATE: u16 = 27;
const CLIP: u16 = 15;
/// Most nodes a tree can have under one node.
const MAX_CHILDREN: u64 = 63;

/// What a node has behind its flags: how many nodes are under it, and the values, each with two bits of the flags
/// that say whether it is there (1) or a parameter has it (2).
#[derive(Debug, Clone, Copy)]
struct Shape {
    code: u16,
    name: &'static str,
    children: Children,
    values: &'static [(u32, Value)],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Children {
    /// No flags either.
    Nothing,
    Some(u64),
    /// As many as the upper six bits of the flags say, each with a byte about its weight and filter.
    Many,
}

/// A value of a node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Value {
    Float(&'static str),
    Flag(&'static str),
    /// Dictionary and name.
    Names(&'static str),
}

const FILTER: Value = Value::Names("filter");
const WEIGHT: Value = Value::Float("weight");

/// The nodes but those of states and clips.
const NODES: [Shape; 17] = [
    Shape { code: 2, name: "Tail", children: Children::Nothing, values: &[] },
    Shape { code: 5, name: "Blend", children: Children::Some(2), values: &[(0, WEIGHT), (2, FILTER)] },
    Shape { code: 6, name: "Add", children: Children::Some(2), values: &[(0, WEIGHT), (2, FILTER)] },
    Shape { code: 7, name: "Filter", children: Children::Some(1), values: &[(0, FILTER)] },
    Shape { code: 9, name: "Frame", children: Children::Some(0), values: &[(0, Value::Names("frame"))] },
    Shape { code: 13, name: "BlendMany", children: Children::Many, values: &[] },
    Shape { code: 18, name: "Extrapolate", children: Children::Some(1), values: &[(0, Value::Float("damping"))] },
    Shape {
        code: 19,
        name: "Expression",
        children: Children::Some(1),
        values: &[(0, Value::Names("expression")), (2, WEIGHT)],
    },
    Shape { code: 20, name: "Capture", children: Children::Some(1), values: &[(0, Value::Names("frame"))] },
    Shape { code: 21, name: "AddMany", children: Children::Many, values: &[] },
    Shape { code: 22, name: "Identity", children: Children::Nothing, values: &[] },
    Shape { code: 23, name: "Node23", children: Children::Nothing, values: &[] },
    Shape { code: 24, name: "Merge", children: Children::Some(2), values: &[(0, FILTER)] },
    Shape { code: 25, name: "Pose", children: Children::Some(0), values: &[(0, Value::Flag("value"))] },
    Shape { code: 26, name: "MergeMany", children: Children::Many, values: &[] },
    Shape { code: 28, name: "Invalid", children: Children::Nothing, values: &[] },
    Shape { code: 30, name: "Reference", children: Children::Nothing, values: &[] },
];

/// The conditions of transitions: name, and whether they have a parameter and numbers.
fn condition(code: u32) -> Option<(&'static str, bool, &'static [&'static str])> {
    Some(match code {
        0 => ("InsideRange", true, &["max", "min"]),
        1 => ("OutsideRange", true, &["max", "min"]),
        2 => ("OnTrigger", false, &[]),
        3 => ("OnFlag", false, &[]),
        4 => ("Event", true, &[]),
        5 => ("Greater", true, &["value"]),
        6 => ("GreaterOrEqual", true, &["value"]),
        7 => ("Less", true, &["value"]),
        8 => ("LessOrEqual", true, &["value"]),
        9 => ("TimeGreater", false, &["value"]),
        10 => ("TimeLess", false, &["value"]),
        11 => ("EventIs", true, &[]),
        12 => ("ParameterIs", true, &[]),
        _ => return None,
    })
}

/// What reading a network goes through.
struct Walk<'s, 'a> {
    sheet: &'s mut Sheet<'a>,
    res: &'a Resource,
    seen: Coverage<'a>,
    /// Nodes to read yet, and those met.
    next: Vec<u64>,
    met: std::collections::HashSet<u64>,
}

impl<'a> Walk<'_, 'a> {
    fn word(&self, at: u64) -> Result<u32, ResourceError> {
        self.res.u32(at)
    }

    /// Where the link at `at` leads.
    fn link(&self, at: u64) -> Result<u64, ResourceError> {
        Ok(at.wrapping_add_signed(self.word(at)?.cast_signed().into()))
    }

    /// A node to read later; gives how the XML names it.
    fn node_at(&mut self, at: u64) -> Result<String, ResourceError> {
        let to = self.link(at)?;
        if self.met.insert(to) {
            self.next.push(to);
        }
        Ok(place(to))
    }

    fn item(&mut self, name: &'static str) -> Attributes<'_, 'a> {
        self.sheet.item(name)
    }

    /// A list; an empty one can be anywhere.
    fn entries(&mut self, at: u64, count: u64, size: usize) -> Result<&'a [u8], ResourceError> {
        let length = usize::try_from(count).ok().and_then(|count| count.checked_mul(size));
        if length == Some(0) {
            return Ok(&[]);
        }
        self.seen.take(at, length.ok_or_else(|| bad("a list too long"))?)
    }

    /// The triggers or flags: a count, then a name and a bit each.
    fn bits(&mut self, at: u64, name: &'static str) -> Result<u64, ResourceError> {
        let count = u64::from(self.word(at)?);
        self.seen.take(at, 4)?;
        for entry in self.entries(at + 4, count, 8)?.as_chunks::<8>().0 {
            let word = |i: usize| entry.u32_at(i).unwrap_or(0);
            self.sheet.item(name).fixed("name", hash(word(0))).fixed("bit", word(4).cast_signed());
        }
        Ok(at + 4 + count * 8)
    }

    /// Reads the node at `first` and all it leads to; gives how many they are.
    fn nodes(
        &mut self,
        first: u64,
        read: fn(&mut Self, u64) -> Result<(), ResourceError>,
    ) -> Result<usize, ResourceError> {
        self.next.push(first);
        self.met.insert(first);
        while let Some(at) = self.next.pop() {
            read(self, at)?;
        }
        Ok(self.met.len())
    }

    fn node(&mut self, at: u64) -> Result<(), ResourceError> {
        match self.res.u16(at)? {
            CLIP => self.clip(at),
            STATE => self.state(at),
            STATE_MACHINE | INNER_MACHINE => self.machine(at),
            code => {
                let shape = NODES.iter().find(|s| s.code == code);
                let shape =
                    shape.ok_or_else(|| bad(format!("a move network has a node of the unknown type {code}")))?;
                self.plain_node(at, shape)
            }
        }
    }

    /// The element of a node with what all have.
    fn head(&mut self, at: u64, element: &'static str) -> Result<Attributes<'_, 'a>, ResourceError> {
        let (index, name) = (self.res.u16(at + 2)?, self.res.u32(at + 4)?);
        let mut item = self.item(element);
        item.fixed("at", place(at)).fixed("index", index).fixed("name", hash(name));
        Ok(item)
    }

    fn plain_node(&mut self, at: u64, shape: &Shape) -> Result<(), ResourceError> {
        self.head(at, shape.name)?;
        let count = match shape.children {
            Children::Nothing => {
                self.seen.take(at, if shape.name == "Reference" { 12 } else { 8 })?;
                return Ok(());
            }
            Children::Some(count) => count,
            Children::Many => u64::from(self.word(at + 8)? >> 26).min(MAX_CHILDREN),
        };
        let flags = self.word(at + 8)?;
        let many = shape.children == Children::Many;
        // A list has them with a single node too.
        let tags = (many || count > 1) && flags >> 19 & 3 == 1;
        // The tags to go by come before a list of nodes, but behind a pair.
        let first = at + 12 + if tags && many { 4 } else { 0 };
        let end = first + count * 4 + if tags && !many { 4 } else { 0 };
        self.sheet.enter();
        for i in 0..count {
            let to = self.node_at(first + i * 4)?;
            self.item("Child").fixed("node", to);
        }
        let end = if many { self.weights(end, count)? } else { end };
        let mut at_value = end;
        for (shift, value) in shape.values {
            at_value += self.value(*value, flags >> shift & 3, at_value)?;
        }
        self.sheet.leave();
        self.seen.take(at, (at_value - at) as usize)?;
        Ok(())
    }

    /// The weights and filters of a list of nodes, with a byte for each before them; gives where they end.
    fn weights(&mut self, at: u64, count: u64) -> Result<u64, ResourceError> {
        let mut next = at + (count / 4 + 1) * 4;
        for i in 0..count {
            let flags = u32::from(self.res.bytes(at + i, 1)?[0]);
            next += self.value(WEIGHT, flags & 3, next)?;
            next += self.value(FILTER, flags >> 4 & 3, next)?;
        }
        Ok(next)
    }

    /// Shows a value of which two bits of the flags say how it is stored; gives its size.
    fn value(&mut self, value: Value, how: u32, at: u64) -> Result<u64, ResourceError> {
        let (Value::Float(name) | Value::Flag(name) | Value::Names(name)) = value;
        if how == 0 {
            return Ok(0);
        }
        let parameter = hash(self.word(at)?);
        let mut item = self.item("Value");
        item.fixed("of", name);
        if how != 1 {
            item.fixed("parameter", parameter);
            return Ok(4);
        }
        Ok(match value {
            Value::Float(_) => {
                item.float("value", at)?;
                4
            }
            Value::Flag(_) => {
                item.number("value", Number::Hash, at)?;
                4
            }
            Value::Names(_) => {
                item.number("dictionary", Number::Hash, at)?.number("entry", Number::Hash, at + 4)?;
                8
            }
        })
    }

    fn clip(&mut self, at: u64) -> Result<(), ResourceError> {
        self.head(at, "Clip")?;
        let flags = self.word(at + 8)?;
        self.sheet.enter();
        let mut next = self.clip_source(flags & 3, at + 12)?;
        let values = [Value::Float("phase"), Value::Float("rate"), Value::Float("delta"), Value::Flag("looped")];
        for (i, value) in values.into_iter().enumerate() {
            next += self.value(value, flags >> (2 + i * 2) & 3, next)?;
        }
        self.sheet.leave();
        self.seen.take(at, (next - at) as usize)?;
        Ok(())
    }

    /// Which clip it is; gives where that ends.
    fn clip_source(&mut self, how: u32, at: u64) -> Result<u64, ResourceError> {
        if how != 1 {
            return Ok(at + self.value(Value::Names("clip"), how, at)?);
        }
        // Where the clip is from: 3 is the network's own set, which needs no name.
        let source = self.word(at)?;
        let mut next = at + 4;
        let mut item = self.item("Value");
        item.fixed("of", "clip").fixed("source", source);
        if source != 3 {
            item.number("dictionary", Number::Hash, next)?;
            next += 4;
        }
        item.number("entry", Number::Hash, next)?;
        Ok(next + 4)
    }

    /// What state machines and states start with; gives the numbers of states and transitions.
    fn state_head(&mut self, at: u64, element: &'static str) -> Result<[u64; 2], ResourceError> {
        let first = self.node_at(at + 8)?;
        let counts = self.res.bytes(at + 16, 4)?;
        let events = [(0, "onEnter", 0x14), (1, "onExit", 0x18)];
        let mut names = Vec::new();
        for (byte, name, field) in events {
            if counts[byte] != 0 {
                names.push((name, hash(self.word(at + field)?)));
            }
        }
        let mut item = self.head(at, element)?;
        item.fixed("first", first);
        for (name, event) in names {
            item.fixed(name, event);
        }
        Ok([counts[2].into(), counts[3].into()])
    }

    fn machine(&mut self, at: u64) -> Result<(), ResourceError> {
        let inner = self.res.u16(at)? == INNER_MACHINE;
        let [states, transitions] = self.state_head(at, if inner { "InnerStateMachine" } else { "StateMachine" })?;
        self.sheet.enter();
        let mut list = at + 0x20;
        if inner {
            let fallback = self.node_at(list)?;
            self.item("Fallback").fixed("node", fallback);
            list += 4;
        }
        let end = self.states(list, states)?;
        self.seen.take(at, (end - at) as usize)?;
        self.transitions(at + 0x1C, transitions)?;
        self.sheet.leave();
        Ok(())
    }

    /// The states of a state machine; gives where they end.
    fn states(&mut self, at: u64, count: u64) -> Result<u64, ResourceError> {
        for i in 0..count {
            let (name, to) = (self.word(at + i * 8)?, self.node_at(at + i * 8 + 4)?);
            self.item("Has").fixed("name", hash(name)).fixed("node", to);
        }
        Ok(at + count * 8)
    }

    fn state(&mut self, at: u64) -> Result<(), ResourceError> {
        let [_, transitions] = self.state_head(at, "State")?;
        self.seen.take(at, 0x40)?;
        self.sheet.enter();
        for (i, (name, size)) in [("Input", 12), ("Event", 8), ("Output", 12)].into_iter().enumerate() {
            let field = at + 0x20 + i as u64 * 8;
            let count = self.word(field + 4)?.into();
            for entry in self.entries(self.link(field)?, count, size)?.chunks_exact(size) {
                let words: Vec<String> = entry.as_chunks().0.iter().map(|w| hash(u32::from_le_bytes(*w))).collect();
                self.item(name).fixed("words", words.join(" "));
            }
        }
        let mut operation = self.link(at + 0x38)?;
        for _ in 0..self.word(at + 0x3C)? {
            operation = self.operation(operation)?;
        }
        self.transitions(at + 0x1C, transitions)?;
        self.sheet.leave();
        Ok(())
    }

    /// A calculation of a parameter from others; gives where it ends.
    fn operation(&mut self, at: u64) -> Result<u64, ResourceError> {
        let words = [hash(self.word(at)?), hash(self.word(at + 4)?)];
        self.item("Operation").fixed("words", words.join(" "));
        self.sheet.enter();
        let mut next = at + 8;
        loop {
            let (code, word) = (self.word(next)?, self.word(next + 4)?);
            match code {
                0 => break,
                1 => {
                    self.item("Push").float("value", next + 4)?;
                }
                2 => {
                    self.item("Push").fixed("parameter", hash(word));
                }
                3 => {
                    self.item("Add");
                }
                4 => {
                    self.item("Multiply");
                }
                5 => {
                    next = self.remap(next)?;
                    continue;
                }
                _ => return Err(bad(format!("a move network has an operation with the unknown step {code}"))),
            }
            next += 8;
        }
        self.sheet.leave();
        next += 8;
        self.seen.take(at, (next - at) as usize)?;
        Ok(next)
    }

    /// A curve of straight pieces.
    fn remap(&mut self, at: u64) -> Result<u64, ResourceError> {
        let count = u64::from(self.word(at + 16)?);
        if self.word(at + 4)? != 4 || self.word(at + 20)? != 4 {
            return Err(bad("a move network has a curve in another place than behind its head"));
        }
        self.res.bytes(at + 24, count as usize * 16)?;
        self.item("Remap").float("min", at + 8)?.float("max", at + 12)?;
        self.sheet.enter();
        for i in 0..count {
            self.item("Piece").numbers("values", Number::F32, at + 24 + i * 16, 4)?;
        }
        self.sheet.leave();
        Ok(at + 24 + count * 16)
    }

    fn transitions(&mut self, link: u64, count: u64) -> Result<(), ResourceError> {
        if count == 0 {
            return Ok(());
        }
        let mut at = self.link(link)?;
        for _ in 0..count {
            at = self.transition(at)?;
        }
        Ok(())
    }

    /// A way to another state; gives where it ends.
    fn transition(&mut self, at: u64) -> Result<u64, ResourceError> {
        let flags = self.word(at)?;
        let (size, conditions) = (u64::from(flags >> 4 & 0x3FFF), flags >> 20 & 15);
        let target = self.node_at(at + 0x14)?;
        let [tags, duration, progress] = [4, 12, 16].map(|field| self.res.u32(at + field).map(hash));
        self.item("Transition")
            .fixed("to", target)
            .fixed("flags", hash(flags))
            .fixed("tags", tags?)
            .float("duration", at + 8)?
            .fixed("durationParameter", duration?)
            .fixed("progressParameter", progress?);
        self.sheet.enter();
        let mut next = at + 0x18;
        for _ in 0..conditions {
            next = self.condition(next)?;
        }
        if next + 8 == at + size {
            next += self.value(FILTER, 1, next)?;
        }
        self.sheet.leave();
        if next != at + size {
            return Err(bad("a transition of a move network has another size than its conditions take"));
        }
        self.seen.take(at, size as usize)?;
        Ok(next)
    }

    fn condition(&mut self, at: u64) -> Result<u64, ResourceError> {
        let code = self.word(at)?;
        let (name, parameter, numbers) =
            condition(code).ok_or_else(|| bad(format!("a move network has the unknown condition {code}")))?;
        let mut next = at + 4;
        let words = [self.word(next)?, self.word(next + 4).unwrap_or(0)];
        let mut item = self.item(name);
        if parameter {
            item.fixed("parameter", hash(words[0]));
            next += 4;
        }
        for number in numbers {
            item.float(number, next)?;
            next += 4;
        }
        if !numbers.is_empty() {
            return Ok(next);
        }
        if parameter {
            item.fixed("is", words[1]);
            return Ok(next + 4);
        }
        item.fixed("bit", words[0]).fixed("not", words[1]);
        Ok(next + 8)
    }
}

fn hash(v: u32) -> String {
    format!("0x{v:08X}")
}

/// How the XML names a node: by its place in the file.
fn place(at: u64) -> String {
    format!("0x{:X}", at.wrapping_sub(ROOT))
}

/// The version a header says, for a file of `size` bytes; an error if it is none of a network that is known.
fn version(head: &[u8], size: usize) -> Result<u32, ResourceError> {
    if !head.starts_with(b"MoVE") {
        return Err(bad("not a move network"));
    }
    let version = head.u32_at(4).unwrap_or(0);
    // Where the size is, which is that behind the header.
    let field = match version {
        VERSION => 0x14,
        VERSION_RDR2 => 0x18,
        _ => return Err(bad(format!("a move network of the unknown version {version}"))),
    };
    if head.u32_at(field).map(|len| len as usize + HEADER) != Some(size) {
        return Err(bad("a move network of another size than it says"));
    }
    Ok(version)
}

pub struct MoveNetwork;

impl Table for MoveNetwork {
    const ELEMENT: &'static str = "MoveNetwork";

    fn describe<'a>(res: &'a Resource, sheet: &mut Sheet<'a>) -> Result<usize, ResourceError> {
        let mut seen = Coverage::new(res);
        let version = version(seen.take(ROOT, HEADER)?, res.system.len())?;
        sheet.item(Self::ELEMENT);
        sheet.inside(|sheet| {
            let mut walk = Walk { sheet, res, seen, next: Vec::new(), met: Default::default() };
            let at = walk.bits(ROOT + HEADER as u64, "Trigger")?;
            let first = walk.bits(at, "Flag")?;
            let count =
                if version == VERSION { walk.nodes(first, Walk::node)? } else { rdr2::network(&mut walk, first)? };
            walk.seen.finish()?;
            Ok(count)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::{Change, Kind, plain, plain_file};

    /// The words of a file, with links given as the word they lead to.
    #[derive(Default)]
    pub(super) struct File {
        words: Vec<u32>,
        links: Vec<(usize, &'static str)>,
        marks: std::collections::HashMap<&'static str, usize>,
    }

    impl File {
        pub(crate) fn mark(&mut self, name: &'static str) -> &mut Self {
            self.marks.insert(name, self.words.len());
            self
        }

        pub(crate) fn put(&mut self, words: &[u32]) -> &mut Self {
            self.words.extend(words);
            self
        }

        pub(crate) fn link(&mut self, to: &'static str) -> &mut Self {
            self.links.push((self.words.len(), to));
            self.put(&[0])
        }

        /// The file, with its size in the word `size`.
        pub(crate) fn bytes(mut self, size: usize) -> Vec<u8> {
            for (at, to) in &self.links {
                self.words[*at] = (self.marks[to] as u32).wrapping_sub(*at as u32).wrapping_mul(4);
            }
            self.words[size] = (self.words.len() * 4 - HEADER) as u32;
            self.words.iter().flat_map(|w| w.to_le_bytes()).collect()
        }
    }

    /// A state machine with two states; the first blends two clips, and goes over to the second.
    fn file() -> Resource {
        let half = 0.5f32.to_bits();
        let mut f = File::default();
        f.put(&[u32::from_le_bytes(*b"MoVE"), VERSION, 0, 0, 0, 0, 0, 0]);
        f.put(&[1, 0x11, 3, 1, 0x12, u32::MAX]);
        f.put(&[1, 0xA0]).link("first").put(&[0, 2 << 16, 0, 0, 0]);
        f.put(&[0xA1]).link("first").put(&[0xA2]).link("second");
        f.mark("first").put(&[27, 0xA1]).link("blend").put(&[0, 1 << 24 | 1 << 16 | 1, 0xE1, 0]).link("way");
        f.link("input").put(&[1]).link("input").put(&[0]).link("input").put(&[0]).link("operation").put(&[1]);
        f.mark("way").put(&[(24 + 12 + 12 + 8) << 4 | 2 << 20, u32::MAX, half, 0, 0]).link("second");
        f.put(&[2, 3, 0, 5, 0xB1, half, 0xF1, 0xF2]);
        f.mark("input").put(&[0xC1, 2, 0]).mark("operation").put(&[3, 0x18, 2, 0xB1, 1, half, 4, 0]);
        f.put(&[5, 4, 0, half, 1, 4, half, 0, half, 0, 0, 0]);
        f.mark("blend").put(&[5, 0xA3, 0x0010_0001]).link("clip").link("many").put(&[half]);
        f.mark("clip").put(&[15, 0xA4, 0x155, 0, 0xD1, 0xD2, 0, half, 0, 1]);
        f.mark("many").put(&[13, 0xA5, 2 << 26 | 1 << 19, 0x60]).link("one").link("clip").put(&[0x0201, half, 0xB2]);
        f.mark("one").put(&[13, 0xA7, 1 << 26 | 1 << 19, 0x60]).link("tail").put(&[0]);
        f.mark("tail").put(&[2, 0]);
        f.mark("second").put(&[27, 0xA2]).link("last").put(&[0, 1 << 16, 0, 0]).link("last");
        for _ in 0..4 {
            f.link("last").put(&[0]);
        }
        f.mark("last").put(&[28, 0xA6]);
        plain_file(&f.bytes(5))
    }

    #[test]
    fn a_network_shows_its_states_and_takes_numbers() {
        let res = file();
        assert_eq!(Kind::MoveNetwork.check(&res, plain).unwrap(), 9);
        let (xml, _) = Kind::MoveNetwork.to_xml(&res).unwrap();
        for part in [
            "<Trigger name=\"0x00000011\" bit=\"3\" />",
            "<Flag name=\"0x00000012\" bit=\"-1\" />",
            "onEnter=\"0x000000E1\"",
            "<OnTrigger bit=\"3\" not=\"0\" />",
            "<Greater parameter=\"0x000000B1\" value=\"0.5\" />",
            "<Value of=\"weight\" parameter=\"0x000000B2\" />",
        ] {
            assert!(xml.contains(part), "{part}\n{xml}");
        }
        let faster = xml.replacen("<Value of=\"rate\" value=\"0.5\"", "<Value of=\"rate\" value=\"0.75\"", 1);
        let Some(Change::Numbers(new)) = Kind::MoveNetwork.from_xml(&res, &faster).unwrap() else { panic!("{xml}") };
        assert_eq!(new.system.iter().zip(&res.system).filter(|(a, b)| a != b).count(), 1);
        assert!(Kind::MoveNetwork.from_xml(&res, &xml.replacen("bit=\"3\"", "bit=\"4\"", 1)).is_err());
    }

    #[test]
    fn what_is_not_known_is_refused() {
        let error = |change: fn(&mut Vec<u8>)| {
            let mut res = file();
            change(&mut res.system);
            Kind::MoveNetwork.to_xml(&res).err().unwrap().to_string()
        };
        assert!(error(|d| d[4] = 12).contains("version 12"));
        assert!(error(|d| d.extend([1, 0, 0, 0])).contains("another size"));
        assert!(error(|d| d[0] = b'm').contains("not a move network"));
        let last = file().system.len() - 8;
        assert_eq!(last % 4, 0);
        assert!(
            error(|d| {
                let at = d.len() - 8;
                d[at] = 99
            })
            .contains("unknown type 99")
        );
    }
}
