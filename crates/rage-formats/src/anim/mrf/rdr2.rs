//! Version 11 of the move networks, Red Dead Redemption 2's. The principle is GTA V's, but the nodes have other
//! numbers and there are more of them. A node is named here as the one of GTA V that is built the same way; those
//! without such a one have their number only.
//!
//! * Header: behind the flags is one more word, then the first node.
//! * State machine and state: the start is as in GTA V, up to `0x1C`. Then a list `0x20` (address, count) of blocks
//!   that say their size. A state machine has a second list of transitions (count `0x24`, address `0x28`), one
//!   inside a tree the node to fall back to at `0x2C`, then the states.
//! * Transition of a state: size `0x0C`, tags `0x10`, duration `0x18`, target `0x44`, conditions from `0x48`.
//! * Transition of the second list: size (u16), number of conditions (u8), a flag (u8), target; conditions.
//! * Solver (9): kind, node, two bits for each value, 8 bytes that are 0, values ([`solver`]).

use super::*;

const SOLVER: u16 = 9;
const CLIP: u16 = 11;
const MOTION: u16 = 12;
const STATE: u16 = 22;

const TAGS: Value = Value::Flag("tags");
const UNKNOWN: Value = Value::Flag("unknown");

/// The nodes with nodes under them and values behind those.
const NODES: [Shape; 13] = [
    Shape { code: 4, name: "Blend", children: Children::Some(2), values: &PAIR },
    Shape { code: 5, name: "Add", children: Children::Some(2), values: &PAIR },
    Shape { code: 6, name: "Filter", children: Children::Some(1), values: &[(0, FILTER), (2, UNKNOWN)] },
    Shape { code: 8, name: "Frame", children: Children::Some(0), values: &[(0, UNKNOWN)] },
    Shape { code: 10, name: "BlendMany", children: Children::Many, values: &[(0, WEIGHT), (2, FILTER)] },
    Shape {
        code: 13,
        name: "Extrapolate",
        children: Children::Some(1),
        values: &[(0, Value::Float("damping")), (2, UNKNOWN), (4, UNKNOWN)],
    },
    Shape {
        code: 14,
        name: "Expression",
        children: Children::Some(1),
        values: &[(0, Value::Names("expression")), (2, WEIGHT), (4, UNKNOWN), (28, UNKNOWN)],
    },
    Shape { code: 15, name: "Capture", children: Children::Some(1), values: &[(0, UNKNOWN), (2, FILTER)] },
    Shape { code: 17, name: "AddMany", children: Children::Many, values: &[(0, WEIGHT), (2, FILTER)] },
    Shape { code: 19, name: "Merge", children: Children::Some(2), values: &[(19, TAGS), (0, FILTER), (23, UNKNOWN)] },
    Shape { code: 20, name: "Node20", children: Children::Some(0), values: &[(0, UNKNOWN)] },
    // These two have no flags, but a name.
    Shape { code: 27, name: "Node27", children: Children::Some(1), values: &[] },
    Shape { code: 29, name: "Node29", children: Children::Some(1), values: &[] },
];

const PAIR: [(u32, Value); 4] = [(19, TAGS), (0, WEIGHT), (2, FILTER), (23, UNKNOWN)];
/// What a list of nodes has before them.
const BEFORE: [(u32, Value); 3] = [(19, TAGS), (23, UNKNOWN), (4, UNKNOWN)];

/// The nodes without flags: name, size, and where they have a node, if they do.
fn simple(code: u16) -> Option<(&'static str, u64, Option<u64>)> {
    Some(match code {
        2 => ("Tail", 8, None),
        16 => ("Node16", 12, None),
        18 => ("Identity", 8, None),
        23 => ("Invalid", 8, None),
        25 => ("Reference", 12, None),
        30 => ("Node30", 28, Some(8)),
        _ => return None,
    })
}

/// The values of a solver, a letter for each: a number (`f`), a word whose meaning is not known (`h`), half of one
/// (`s`), three or four numbers. One a parameter has takes 4 bytes instead.
fn solver(kind: u32) -> Option<&'static str> {
    Some(match kind {
        0 => "3334444hhsshhhhhhhffffffffff",
        4 => "hhhhhhhhh",
        7 | 20 => "hh",
        10 => "hhhhfffffffffffffffffffff",
        11 => "hfffffffffffffffff3h4",
        12 => "s34f",
        17 => "hhhhhhhh",
        21 => "",
        27 => "hhhhhhhhhhh",
        _ => return None,
    })
}

/// How many values a solver has of which [`solver`] does not name all: those can only be parameters.
fn solver_values(kind: u32, known: &str) -> usize {
    if kind == 12 { 9 } else { known.len() }
}

/// What a condition has behind its number: a parameter, words, and numbers.
fn condition(code: u16) -> Option<(bool, usize, usize)> {
    Some(match code {
        // The last word of a range is behind its numbers.
        0 | 1 => (true, 0, 2),
        2..=4 => (false, 1, 0),
        5..=8 => (true, 0, 1),
        9 | 10 => (false, 0, 1),
        12..=16 => (true, 1, 0),
        _ => return None,
    })
}

/// Reads the network behind its header; gives the number of nodes.
pub(super) fn network(walk: &mut Walk, at: u64) -> Result<usize, ResourceError> {
    walk.words("Start", at, 1)?;
    walk.seen.take(at, 4)?;
    walk.nodes(at + 4, Walk::node_rdr2)
}

impl<'a> Walk<'_, 'a> {
    /// An element with words to be read only.
    fn words(&mut self, name: &'static str, at: u64, count: usize) -> Result<(), ResourceError> {
        self.item(name).shown("words", Number::Hash, at, count)?;
        Ok(())
    }

    fn node_rdr2(&mut self, at: u64) -> Result<(), ResourceError> {
        let code = self.res.u16(at)?;
        match code {
            CLIP => self.clip_rdr2(at),
            MOTION => self.motion(at),
            SOLVER => self.solver(at),
            STATE => self.state_rdr2(at),
            STATE_MACHINE | INNER_MACHINE => self.machine_rdr2(at, code == INNER_MACHINE),
            _ => match (simple(code), NODES.iter().find(|s| s.code == code)) {
                (Some(node), _) => self.simple(at, node),
                (_, Some(shape)) => self.shaped(at, shape),
                _ => Err(bad(format!("a move network has a node of the unknown type {code}"))),
            },
        }
    }

    fn simple(&mut self, at: u64, (name, size, child): (&'static str, u64, Option<u64>)) -> Result<(), ResourceError> {
        let child = child.map(|field| self.node_at(at + field)).transpose()?;
        let mut item = self.head(at, name)?;
        if let Some(child) = child {
            item.fixed("node", child);
        } else if size > 8 {
            item.shown("words", Number::Hash, at + 8, (size - 8) as usize / 4)?;
        }
        self.seen.take(at, size as usize)?;
        Ok(())
    }

    fn values(&mut self, values: &[(u32, Value)], flags: u32, mut at: u64) -> Result<u64, ResourceError> {
        for (shift, value) in values {
            at += self.value(*value, flags >> shift & 3, at)?;
        }
        Ok(at)
    }

    fn children(&mut self, at: u64, count: u64) -> Result<u64, ResourceError> {
        for i in 0..count {
            let to = self.node_at(at + i * 4)?;
            self.item("Child").fixed("node", to);
        }
        Ok(at + count * 4)
    }

    /// The nodes a node works on, with their weights; gives where they end.
    fn inputs(&mut self, children: &Children, flags: u32, at: u64) -> Result<u64, ResourceError> {
        match *children {
            Children::Many => {
                let first = self.values(&BEFORE, flags, at)?;
                let count = u64::from(flags >> 25);
                let weights = self.children(first, count)?;
                self.weights(weights, count)
            }
            Children::Some(count) => self.children(at, count),
            Children::Nothing => Ok(at),
        }
    }

    fn shaped(&mut self, at: u64, shape: &Shape) -> Result<(), ResourceError> {
        let flags = self.word(at + 8)?;
        self.head(at, shape.name)?.shown("flags", Number::Hash, at + 8, 1)?;
        self.sheet.enter();
        let behind = self.inputs(&shape.children, flags, at + 12)?;
        let end = self.values(shape.values, flags, behind)?;
        self.sheet.leave();
        self.seen.take(at, (end - at) as usize)?;
        Ok(())
    }

    /// The clip and the seven values clips and motions have; gives where they end.
    fn clip_values(&mut self, flags: u32, at: u64) -> Result<u64, ResourceError> {
        const VALUES: [(u32, Value); 7] = [
            (2, Value::Float("phase")),
            (4, Value::Float("rate")),
            (6, Value::Flag("value3")),
            (8, Value::Flag("value4")),
            (10, Value::Flag("value5")),
            (12, Value::Flag("value6")),
            (14, Value::Flag("value7")),
        ];
        let next = self.clip_source(flags & 3, at)?;
        self.values(&VALUES, flags, next)
    }

    fn clip_rdr2(&mut self, at: u64) -> Result<(), ResourceError> {
        self.head(at, "Clip")?;
        self.sheet.enter();
        let end = self.clip_values(self.word(at + 8)?, at + 12)?;
        self.sheet.leave();
        self.seen.take(at, (end - at) as usize)?;
        Ok(())
    }

    /// A node like a clip with five lists of names behind: what the motion takes and gives.
    fn motion(&mut self, at: u64) -> Result<(), ResourceError> {
        self.head(at, "Motion")?.shown("words", Number::Hash, at + 8, 5)?;
        self.sheet.enter();
        let mut next = self.clip_values(self.word(at + 12)?, at + 28)?;
        for _ in 0..5 {
            let count = u64::from(self.word(next)?);
            // Two bits for each entry, then a name and a parameter for each.
            let words = 1 + count.div_ceil(16) + count * 2;
            self.words("List", next, words as usize)?;
            next += words * 4;
        }
        self.sheet.leave();
        self.seen.take(at, (next - at) as usize)?;
        Ok(())
    }

    /// Two bits for each of the `count` values of a solver.
    fn solver_flags(&self, at: u64, count: usize) -> Result<u64, ResourceError> {
        let flags = self.res.u64(at)?;
        // Nothing may be in the flags behind the values, nor in the words behind the flags.
        if self.res.u64(at + 8)? | flags >> (count * 2) != 0 {
            return Err(bad("a solver of a move network has values that are not known"));
        }
        Ok(flags)
    }

    fn solver(&mut self, at: u64) -> Result<(), ResourceError> {
        let kind = self.word(at + 8)?;
        let known =
            solver(kind).ok_or_else(|| bad(format!("a move network has a solver of the unknown kind {kind}")))?;
        let count = solver_values(kind, known);
        let flags = self.solver_flags(at + 16, count)?;
        let node = self.node_at(at + 12)?;
        self.head(at, "Solver")?.fixed("kind", kind).fixed("node", node);
        self.sheet.enter();
        let mut next = at + 32;
        for i in 0..count {
            let letter = known.as_bytes().get(i).copied();
            next += self.solver_value(i, (flags >> (i * 2) & 3) as u32, letter, next)?;
        }
        self.sheet.leave();
        self.seen.take(at, (next - at) as usize)?;
        Ok(())
    }

    /// A value of a solver; gives its size.
    fn solver_value(&mut self, index: usize, how: u32, letter: Option<u8>, at: u64) -> Result<u64, ResourceError> {
        if how == 0 {
            return Ok(0);
        }
        let mut item = self.sheet.item("Value");
        item.fixed("of", index);
        if how != 1 {
            item.shown("parameter", Number::Hash, at, 1)?;
            return Ok(4);
        }
        let (kind, count, size) = match letter {
            Some(b'f') => (Number::F32, 1, 4),
            Some(b'3') => (Number::F32, 3, 12),
            Some(b'4') => (Number::F32, 4, 16),
            Some(b's') => (Number::U16, 1, 2),
            Some(_) => (Number::Hash, 1, 4),
            None => return Err(bad(format!("the size of value {index} of a solver is not known"))),
        };
        item.numbers("value", kind, at, count)?;
        Ok(size)
    }

    /// The list of blocks at `0x20`, each with its size in front.
    fn blocks(&mut self, at: u64) -> Result<(), ResourceError> {
        let mut block = self.link(at + 0x20)?;
        for _ in 0..self.word(at + 0x24)? {
            let size = self.word(block)?;
            if size < 4 || size % 4 != 0 {
                return Err(bad("a move network has a block of an impossible size"));
            }
            self.words("Block", block, size as usize / 4)?;
            self.seen.take(block, size as usize)?;
            block += u64::from(size);
        }
        Ok(())
    }

    fn state_rdr2(&mut self, at: u64) -> Result<(), ResourceError> {
        let [_, transitions] = self.state_head(at, "State")?;
        self.seen.take(at, 0x28)?;
        self.sheet.enter();
        self.blocks(at)?;
        self.state_transitions(at, transitions)?;
        self.sheet.leave();
        Ok(())
    }

    fn machine_rdr2(&mut self, at: u64, inner: bool) -> Result<(), ResourceError> {
        let [states, transitions] = self.state_head(at, if inner { "InnerStateMachine" } else { "StateMachine" })?;
        self.sheet.enter();
        self.words("Words", at + 0x20, 1)?;
        let mut list = at + 0x2C;
        if inner {
            let fallback = self.node_at(list)?;
            self.item("Fallback").fixed("node", fallback);
            list += 4;
        }
        let end = self.states(list, states)?;
        self.seen.take(at, (end - at) as usize)?;
        self.state_transitions(at, transitions)?;
        self.short_transitions(at)?;
        self.sheet.leave();
        Ok(())
    }

    /// The second list of transitions of the state machine at `at`.
    fn short_transitions(&mut self, at: u64) -> Result<(), ResourceError> {
        let mut next = self.link(at + 0x28)?;
        for _ in 0..self.word(at + 0x24)? {
            next = self.short_transition(next)?;
        }
        Ok(())
    }

    fn state_transitions(&mut self, at: u64, count: u64) -> Result<(), ResourceError> {
        let mut next = self.link(at + 0x1C)?;
        for _ in 0..count {
            let (size, target) = (self.word(next + 12)?, self.node_at(next + 0x44)?);
            self.item("Transition")
                .fixed("to", target)
                .float("duration", next + 0x18)?
                .shown("words", Number::Hash, next, 6)?
                .shown("more", Number::Hash, next + 0x1C, 10)?;
            let end = next + u64::from(size);
            self.conditions(next + 0x48, end, None)?;
            self.seen.take(next, size as usize)?;
            next = end;
        }
        Ok(())
    }

    /// A transition without a duration; gives where it ends.
    fn short_transition(&mut self, at: u64) -> Result<u64, ResourceError> {
        let head = self.word(at)?;
        let (size, count) = (u64::from(head & 0xFFFF), head >> 16 & 0xFF);
        let target = self.node_at(at + 4)?;
        self.item("Switch").fixed("to", target).fixed("flag", head >> 24);
        self.conditions(at + 8, at + size, Some(count))?;
        self.seen.take(at, size as usize)?;
        Ok(at + size)
    }

    /// The conditions from `at` to `end`, which are `count` if that is known.
    fn conditions(&mut self, mut at: u64, end: u64, count: Option<u32>) -> Result<(), ResourceError> {
        self.sheet.enter();
        let mut found = 0;
        while at < end {
            at = self.condition_rdr2(at)?;
            found += 1;
        }
        self.sheet.leave();
        if at != end || count.is_some_and(|count| count != found) {
            return Err(bad("a transition of a move network has another size than its conditions take"));
        }
        Ok(())
    }

    fn condition_rdr2(&mut self, at: u64) -> Result<u64, ResourceError> {
        let (code, more) = (self.res.u16(at)?, self.res.u16(at + 2)?);
        let (parameter, words, numbers) =
            condition(code).ok_or_else(|| bad(format!("a move network has the unknown condition {code}")))?;
        // What it has, in this order: a word that ends a range is behind its numbers.
        let parts = [
            ("parameter", usize::from(parameter)),
            ("words", words),
            ("values", numbers),
            ("words", usize::from(numbers == 2)),
        ];
        let mut item = self.item("Condition");
        item.fixed("type", code).fixed("flag", more);
        let mut next = at + 4;
        for (name, count) in parts.into_iter().filter(|(_, count)| *count > 0) {
            match name {
                "values" => item.numbers(name, Number::F32, next, count)?,
                _ => item.shown(name, Number::Hash, next, count)?,
            };
            next += count as u64 * 4;
        }
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::File;
    use crate::forms::{Change, Kind, plain, plain_file};

    /// A state machine with a state, whose tree has every way of holding values, and which goes back to itself.
    fn file() -> rage_resource::Resource {
        let half = 0.5f32.to_bits();
        let mut f = File::default();
        f.put(&[u32::from_le_bytes(*b"MoVE"), 11, 0, 0, 0, 0xFF, 0, 0, 1, 0x11, 3, 0, 1]);
        f.put(&[1, 0xA0]).link("state").put(&[0, 1 << 16, 0, 0, 0, 0, 1]).link("switch").put(&[0xA1]).link("state");
        f.mark("switch").put(&[1 << 16 | 28]).link("state").put(&[0, 0xB1, half, 0, 1]);
        f.mark("state").put(&[22, 0xA1]).link("solver").put(&[0, 1 << 24, 0, 0]).link("way").link("block").put(&[1]);
        f.mark("block").put(&[8, 0xC1]);
        f.mark("way").put(&[1, 0, 0xD1, 88, 0xD2, 0, half, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]).link("state");
        f.put(&[2, 7, 1 << 16 | 3, 8]);
        // Of kind 12: nothing, three numbers, four numbers, one a parameter has.
        f.mark("solver").put(&[9, 0xA2, 12]).link("blend").put(&[0b10_01_01_00, 0, 0, 0, half, half, half, half, half]);
        f.put(&[half, half, 0xE1]);
        f.mark("blend").put(&[4, 0xA3, 1 << 23 | 1 << 19 | 1]).link("many").link("clip").put(&[0xE2, half, 0]);
        f.mark("many").put(&[10, 0xA4, 1 << 25 | 1 << 19]).put(&[0xE3]).link("motion").put(&[1, half]);
        f.mark("clip").put(&[11, 0xA5, 0x15, 0, 0xF1, 0xF2, 0, half]);
        f.mark("motion").put(&[12, 0xA6, 0, 2, 0, 0, 0, 0xF3, 1, 2, 0xF4, 0xF5, 0, 0, 0, 0]);
        plain_file(&f.bytes(6))
    }

    #[test]
    fn a_network_of_red_dead_redemption_2_shows_its_nodes_and_takes_numbers() {
        let res = file();
        assert_eq!(Kind::MoveNetwork.check(&res, plain).unwrap(), 7);
        let (xml, _) = Kind::MoveNetwork.to_xml(&res).unwrap();
        for part in [
            "<Condition type=\"3\" flag=\"1\" words=\"0x00000008\" />",
            "<Condition type=\"0\" flag=\"0\" parameter=\"0x000000B1\" values=\"0.5 0\" words=\"0x00000001\" />",
            "<Value of=\"1\" value=\"0.5 0.5 0.5\" />",
            "<List words=\"0x00000001 0x00000002 0x000000F4 0x000000F5\" />",
            "<Value of=\"rate\" value=\"0.5\" />",
        ] {
            assert!(xml.contains(part), "{part}\n{xml}");
        }
        let longer = xml.replacen("duration=\"0.5\"", "duration=\"0.75\"", 1);
        let Some(Change::Numbers(new)) = Kind::MoveNetwork.from_xml(&res, &longer).unwrap() else { panic!("{xml}") };
        assert_eq!(new.system.iter().zip(&res.system).filter(|(a, b)| a != b).count(), 1);
    }

    #[test]
    fn what_is_not_known_of_red_dead_redemption_2_is_refused() {
        let error = |at: &[u8], change: u8| {
            let mut res = file();
            let start = res.system.windows(at.len()).position(|w| w == at).unwrap();
            res.system[start] = change;
            Kind::MoveNetwork.to_xml(&res).err().unwrap().to_string()
        };
        assert!(error(&[11, 0, 0, 0, 0xA5], 7).contains("unknown type 7"));
        assert!(error(&[12, 0, 0, 0, 0xA6], 99).contains("unknown type 99"));
        assert!(error(&[2, 0, 0, 0, 7], 11).contains("unknown condition 11"));
    }
}
