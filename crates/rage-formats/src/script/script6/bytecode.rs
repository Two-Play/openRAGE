//! The code of a GTA VI script: how it is stored, and a listing of it.
//!
//! An instruction is an opcode of two bytes and its operands. Both are
//! stored scrambled, the same way in every script:
//!
//! * the opcode's number is its two bytes (little endian) times `0x3315`,
//!   modulo 2¹⁶ — 545 numbers, see [`super::opcodes`];
//! * operand byte `i` (0 for the first after the opcode) is the stored byte
//!   XOR [`key`]`(i)`, times `0x6D` modulo 256.
//!
//! Jumps count from where their operand starts. A call names a script (0: the
//! script itself, else one it builds on, in the order of the header's table)
//! and an offset into that script's code.
//!
//! Found in the game's interpreter. The stack machine works on slots of
//! eight bytes: `arg_*` are the caller's slots, `local_*` the function's own,
//! `obj_*` fields of an object behind its eight bytes of header, `ptr_*`
//! fields behind a plain address, `global_*` the variables of a script.
//! `enter` has two numbers: the slots of its arguments, and the slots of
//! cleared working memory it takes. `new` makes an object of an entry of the
//! header (by its id) below the given number of slots.
//! Not known: what `op_N` instructions do, and which function of the game a
//! `call_native` address is.

use super::opcodes::OPS;

/// The opcode's number is its stored word times this.
const OPCODE_FACTOR: u16 = 0x3315;
/// An operand byte is its stored byte, XOR its key, times this.
const OPERAND_FACTOR: u8 = 0x6D;
/// `ret`, `ret_value`, `ret_n`: the end of a function.
const RETURNS: [u16; 3] = [144, 145, 146];

/// What operand byte `i` is XORed with.
fn key(i: usize) -> u8 {
    ((((8 + i) & 15) << 4) | ((5 ^ i) & 15)) as u8
}

/// The number of the opcode stored in two bytes.
pub fn opcode(stored: [u8; 2]) -> u16 {
    u16::from_le_bytes(stored).wrapping_mul(OPCODE_FACTOR)
}

/// The operand bytes as the interpreter sees them.
fn operands(stored: &[u8]) -> Vec<u8> {
    stored.iter().enumerate().map(|(i, b)| (b ^ key(i)).wrapping_mul(OPERAND_FACTOR)).collect()
}

/// How many bytes an operand of this kind takes.
fn width(kind: char) -> usize {
    match kind {
        'w' | 'O' => 2,
        'd' | 'f' | 'h' | 'J' | 'o' => 4,
        'q' => 8,
        _ => 1,
    }
}

/// An instruction of the code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Instruction {
    /// Bytes from the start of the code.
    pub offset: u32,
    /// The opcode's number.
    pub opcode: u16,
    /// Its operand bytes, unscrambled.
    pub operands: Vec<u8>,
}

impl Instruction {
    fn info(&self) -> (&'static str, &'static str) {
        OPS[usize::from(self.opcode)]
    }

    /// The opcode's name; `op_N` when only its length is known.
    pub fn name(&self) -> &'static str {
        self.info().0
    }

    /// Bytes of the instruction in the code.
    pub fn len(&self) -> usize {
        2 + self.operands.len()
    }

    /// Whether the instruction is empty: never, it has an opcode.
    pub fn is_empty(&self) -> bool {
        false
    }

    /// Whether a function starts here.
    pub fn enters(&self) -> bool {
        self.name().starts_with("enter")
    }

    /// Where a jump goes, in bytes from the start of the code.
    pub fn jump_target(&self) -> Option<u32> {
        let relative = match self.info().1 {
            "j" => i32::from(self.operands[0] as i8),
            "J" => i32::from_le_bytes(self.operands[..4].try_into().unwrap()),
            _ => return None,
        };
        Some((self.offset + 2).wrapping_add_signed(relative))
    }

    /// The instruction as text: its name and operands.
    pub fn text(&self) -> String {
        let (name, kinds) = self.info();
        let mut text = name.to_owned();
        let mut at = 0;
        for kind in kinds.chars().take_while(|k| *k != 'x') {
            let bytes = &self.operands[at..at + width(kind)];
            at += bytes.len();
            text.push(' ');
            text.push_str(&self.operand(kind, bytes));
        }
        for byte in &self.operands[at..] {
            text.push_str(&format!(" {byte:02x}"));
        }
        text
    }

    fn operand(&self, kind: char, bytes: &[u8]) -> String {
        let mut wide = [0u8; 8];
        wide[..bytes.len()].copy_from_slice(bytes);
        let value = u64::from_le_bytes(wide);
        match kind {
            'B' => (value as u8 as i8).to_string(),
            'n' => format!("{} {}", value >> 4, value & 15),
            'f' => format!("{:?}", f32::from_bits(value as u32)),
            'h' | 'q' => format!("{value:#x}"),
            'j' | 'J' => format!("-> {:06x}", self.jump_target().unwrap_or_default()),
            'o' | 'O' => format!("{value:06x}"),
            's' if value == 0 => "self".to_owned(),
            's' => format!("script {value}"),
            _ => value.to_string(),
        }
    }
}

/// Why the code could not be read to its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// An opcode that is not understood, not even its length.
    Unknown { offset: u32, opcode: u16 },
    /// An instruction that the code ends in the middle of.
    CutOff { offset: u32 },
}

impl std::fmt::Display for Stop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Stop::Unknown { offset, opcode } => write!(f, "opcode {opcode} at {offset:06x} is not understood"),
            Stop::CutOff { offset } => write!(f, "the instruction at {offset:06x} is cut off"),
        }
    }
}

/// The instruction at `offset`.
fn instruction(code: &[u8], offset: usize) -> Result<Instruction, Stop> {
    let at = offset as u32;
    let stored = code.get(offset..offset + 2).ok_or(Stop::CutOff { offset: at })?;
    let opcode = opcode([stored[0], stored[1]]);
    let (name, kinds) = OPS.get(usize::from(opcode)).copied().unwrap_or_default();
    if name.is_empty() {
        return Err(Stop::Unknown { offset: at, opcode });
    }
    let len: usize = kinds.chars().map(width).sum();
    let stored = code.get(offset + 2..offset + 2 + len).ok_or(Stop::CutOff { offset: at })?;
    Ok(Instruction { offset: at, opcode, operands: operands(stored) })
}

/// The instructions of the code, one after the other, until its end or what
/// stops the reading. The code ends in up to eight zero bytes of padding.
pub fn instructions(code: &[u8]) -> impl Iterator<Item = Result<Instruction, Stop>> + '_ {
    let mut offset = 0;
    let mut stopped = false;
    std::iter::from_fn(move || {
        if stopped || code[offset.min(code.len())..].iter().all(|b| *b == 0) {
            return None;
        }
        let next = instruction(code, offset);
        match &next {
            Ok(i) => offset += i.len(),
            Err(_) => stopped = true,
        }
        Some(next)
    })
}

/// A listing of the code.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Listing {
    /// A line per instruction, and one that names each function before it;
    /// no more than asked for.
    pub lines: Vec<String>,
    /// All instructions of the code, also those past the lines.
    pub instructions: usize,
    /// All functions of the code.
    pub functions: usize,
    /// What stopped the reading before the end of the code.
    pub stop: Option<Stop>,
}

impl Listing {
    fn add(&mut self, i: &Instruction, starts: bool, max_lines: usize) {
        self.instructions += 1;
        self.functions += usize::from(starts);
        if self.lines.len() >= max_lines {
            return;
        }
        if starts {
            self.lines.push(format!("func_{:06x}:", i.offset));
        }
        self.lines.push(format!("  {:06x}  {}", i.offset, i.text()));
        self.lines.truncate(max_lines);
    }
}

/// Lists the code: at most `max_lines` lines, but all of it is counted.
/// A function starts at the first instruction, and at an `enter` after a
/// return.
pub fn listing(code: &[u8], max_lines: usize) -> Listing {
    let mut listing = Listing::default();
    let mut returned = true;
    for next in instructions(code) {
        match next {
            Ok(i) => {
                listing.add(&i, listing.instructions == 0 || (returned && i.enters()), max_lines);
                returned = RETURNS.contains(&i.opcode);
            }
            Err(stop) => listing.stop = Some(stop),
        }
    }
    listing
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Stores an instruction the way the game does.
    fn store(name: &str, kinds: &str, operands: &[u8]) -> Vec<u8> {
        let number = OPS.iter().position(|op| *op == (name, kinds)).unwrap() as u16;
        // 0x843D is the inverse of the opcode's factor, 0x65 that of the operand's.
        let mut stored = number.wrapping_mul(0x843D).to_le_bytes().to_vec();
        stored.extend(operands.iter().enumerate().map(|(i, b)| b.wrapping_mul(0x65) ^ key(i)));
        stored
    }

    fn code(instructions: &[(&str, &str, &[u8])]) -> Vec<u8> {
        let mut code: Vec<u8> = instructions.iter().flat_map(|(n, k, o)| store(n, k, o)).collect();
        code.extend([0; 8]);
        code
    }

    #[test]
    fn opcodes_and_operands_are_unscrambled() {
        // As stored in the game's scripts.
        assert_eq!(opcode([0x37, 0xAB]), 131);
        assert_eq!(opcode([0x50, 0x62]), 144);
        assert_eq!((0..9).map(key).collect::<Vec<_>>(), [0x85, 0x94, 0xA7, 0xB6, 0xC1, 0xD0, 0xE3, 0xF2, 0x0D]);
        assert_eq!(operands(&[0xAD, 0x94, 0xA7, 0xB6, 0xA4]), [8, 0, 0, 0, 1]);
        let enter = instruction(&[0x37, 0xAB, 0xD5, 0x50, 0x62], 0).unwrap();
        assert_eq!((enter.name(), enter.operands.as_slice(), enter.len()), ("enter", &[0x10u8][..], 3));
        assert!(enter.enters() && !enter.is_empty());
    }

    #[test]
    fn a_listing_names_functions_and_shows_operands() {
        let code = code(&[
            ("enter", "n", &[0x12]),
            ("push_i32", "d", &[0x10, 0x27, 0, 0]),
            ("push_f32", "f", &[0, 0, 0x20, 0x41]),
            ("pick", "B", &[0xFE]),
            ("jz", "j", &[4]),
            ("jmp", "J", &[0xEF, 0xFF, 0xFF, 0xFF]),
            ("call", "so", &[0, 0x25, 0, 0, 0]),
            ("call", "sO", &[3, 0x34, 0x12]),
            ("call_native", "hbb", &[0x20, 0x31, 0x2D, 0x02, 1, 0]),
            ("push_i64", "q", &[1, 2, 3, 4, 5, 6, 7, 8]),
            ("new", "db", &[9, 0, 0, 0, 1]),
            ("op_126", "xxxxx", &[0, 0x61, 0, 0, 0]),
            ("ret", "", &[]),
            ("enter", "n", &[0]),
            ("ret_value", "", &[]),
        ]);
        let listing = listing(&code, usize::MAX);
        assert_eq!(
            listing.lines,
            [
                "func_000000:",
                "  000000  enter 1 2",
                "  000003  push_i32 10000",
                "  000009  push_f32 10.0",
                "  00000f  pick -2",
                "  000012  jz -> 000018",
                "  000015  jmp -> 000006",
                "  00001b  call self 000025",
                "  000022  call script 3 001234",
                "  000027  call_native 0x22d3120 1 0",
                "  00002f  push_i64 0x807060504030201",
                "  000039  new 9 1",
                "  000040  op_126 00 61 00 00 00",
                "  000047  ret",
                "func_000049:",
                "  000049  enter 0 0",
                "  00004c  ret_value",
            ]
        );
        assert_eq!((listing.instructions, listing.functions, listing.stop), (15, 2, None));
    }

    #[test]
    fn a_short_listing_still_counts_everything() {
        let code = code(&[("enter", "n", &[0]), ("ret", "", &[]), ("enter", "n", &[1]), ("ret", "", &[])]);
        let listing = listing(&code, 2);
        assert_eq!(listing.lines, ["func_000000:", "  000000  enter 0 0"]);
        assert_eq!(super::listing(&code, 1).lines, ["func_000000:"]);
        assert_eq!((listing.instructions, listing.functions), (4, 2));
        assert_eq!(super::listing(&[], 9), Listing::default());
    }

    #[test]
    fn what_is_not_understood_stops_the_listing() {
        // Opcode 544 has no name, 600 is no opcode.
        for number in [544u16, 600] {
            let mut code = store("dup", "", &[]);
            code.extend(number.wrapping_mul(0x843D).to_le_bytes());
            code.extend([1, 2, 3]);
            let listing = listing(&code, 9);
            assert_eq!(listing.stop, Some(Stop::Unknown { offset: 2, opcode: number }));
            assert_eq!(listing.instructions, 1);
            assert_eq!(listing.stop.unwrap().to_string(), format!("opcode {number} at 000002 is not understood"));
        }
        let mut cut = store("push_i32", "d", &[1, 0, 0, 0]);
        cut.truncate(4);
        let stop = listing(&cut, 9).stop.unwrap();
        assert_eq!(
            (stop, stop.to_string()),
            (Stop::CutOff { offset: 0 }, "the instruction at 000000 is cut off".into())
        );
        assert_eq!(listing(&[0x37], 9).stop, Some(Stop::CutOff { offset: 0 }));
    }

    #[test]
    fn every_opcode_with_a_name_has_operands_of_a_known_kind() {
        for (number, (name, kinds)) in OPS.iter().enumerate() {
            assert!(kinds.chars().all(|k| "bBnwdqfhjJsoOx".contains(k)), "opcode {number}");
            assert!(!name.is_empty() || kinds.is_empty(), "opcode {number}");
        }
        assert_eq!(OPS.iter().filter(|(name, _)| name.is_empty()).count(), 17);
    }
}
