//! Reading a GTA VI script (`.#script`): its header, its code, the scripts it
//! builds on, and the instructions and functions of its code.
//!
//! What is known of the format comes from OpenRAGE's `rage-formats`
//! (`script/script6.rs` and `script6/bytecode.rs`): the file is the system
//! block of a resource whose pointers count from `0x5000_0000`.

use crate::opcodes::OPS;

const BASE: u64 = 0x5000_0000;
const SIGNATURE: [u32; 3] = [0x6F, 0xEADB_CE67, 0x5936_CAB2];
const OPCODE_FACTOR: u16 = 0x3315;
const OPERAND_FACTOR: u8 = 0x6D;
const IMPORT: usize = 0x18;
const ENTRY_POINT: usize = 12;

/// A script, as far as the decompiler needs it.
#[derive(Debug, Clone)]
pub struct Script {
    /// Jenkins hash of the script's name (lower case).
    pub name_hash: u32,
    /// The code as stored (scrambled).
    pub code: Vec<u8>,
    /// Name hashes of the scripts a `call` can name: index 0 is the script
    /// itself, then the scripts it builds on in the order of the header.
    pub imports: Vec<u32>,
    /// (hash, code offset) of the entry points.
    pub entry_points: Vec<(u32, u32)>,
}

fn u32_at(d: &[u8], at: usize) -> Result<u32, String> {
    d.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).ok_or_else(|| cut(at))
}

fn u64_at(d: &[u8], at: usize) -> Result<u64, String> {
    d.get(at..at + 8).map(|b| u64::from_le_bytes(b.try_into().unwrap())).ok_or_else(|| cut(at))
}

fn cut(at: usize) -> String {
    format!("the file ends before {at:#x}")
}

/// The bytes a header pointer at `at` points to.
fn block(d: &[u8], at: usize, len: usize) -> Result<&[u8], String> {
    let ptr = u64_at(d, at)?;
    if len == 0 {
        return Ok(&[]);
    }
    let start = ptr.checked_sub(BASE).ok_or_else(|| format!("a pointer at {at:#x} is not in the file"))? as usize;
    d.get(start..start + len).ok_or_else(|| format!("a block at {start:#x} goes past the end of the file"))
}

impl Script {
    /// Reads a script from the bytes of a `.#script` file.
    pub fn parse(d: &[u8]) -> Result<Script, String> {
        if [0x18, 0x1C, 0x20].map(|at| u32_at(d, at)) != SIGNATURE.map(Ok) {
            return Err("not a GTA VI script (.#script)".into());
        }
        let name_hash = u32_at(d, 0x10)?;
        let code = block(d, 0xE8, u32_at(d, 0xF8)? as usize)?.to_vec();
        Ok(Script { name_hash, code, imports: imports(d, name_hash)?, entry_points: entry_points(d)? })
    }
}

/// Name hashes of the scripts in the header's import list; the first record
/// is empty and stands for the script itself.
fn imports(d: &[u8], name_hash: u32) -> Result<Vec<u32>, String> {
    let count = u32_at(d, 0x140)? as usize;
    let table = block(d, 0x148, count * IMPORT)?;
    let mut out: Vec<u32> = table.as_chunks::<IMPORT>().0.iter().map(|r| u32_at(r, 8).unwrap_or(0)).collect();
    if out.is_empty() {
        out.push(0);
    }
    out[0] = name_hash;
    Ok(out)
}

/// (hash, code offset) of the entry points.
fn entry_points(d: &[u8]) -> Result<Vec<(u32, u32)>, String> {
    let count = u32_at(d, 0xC8)? as usize;
    let table = block(d, 0x100, count * ENTRY_POINT)?;
    Ok(table
        .as_chunks::<ENTRY_POINT>()
        .0
        .iter()
        .map(|r| (u32_at(r, 0).unwrap_or(0), u32_at(r, 4).unwrap_or(0)))
        .collect())
}

/// Bytes of an operand of this kind.
pub fn width(kind: char) -> usize {
    match kind {
        'w' | 'O' => 2,
        'd' | 'f' | 'h' | 'J' | 'o' => 4,
        'q' => 8,
        _ => 1,
    }
}

/// One instruction, unscrambled.
#[derive(Debug, Clone, PartialEq)]
pub struct Ins {
    pub offset: u32,
    pub op: u16,
    pub operands: Vec<u8>,
}

impl Ins {
    pub fn name(&self) -> &'static str {
        OPS[usize::from(self.op)].0
    }

    pub fn kinds(&self) -> &'static str {
        OPS[usize::from(self.op)].1
    }

    /// Bytes of the instruction (opcode and operands).
    pub fn size(&self) -> u32 {
        2 + self.operands.len() as u32
    }

    pub fn u8(&self, i: usize) -> u8 {
        self.operands[i]
    }

    pub fn u16(&self, at: usize) -> u16 {
        u16::from_le_bytes([self.operands[at], self.operands[at + 1]])
    }

    pub fn u32(&self, at: usize) -> u32 {
        u32::from_le_bytes(self.operands[at..at + 4].try_into().unwrap())
    }

    /// Operand values by kind, in order (the `x` bytes as one value each).
    pub fn values(&self) -> Vec<(char, u64)> {
        let mut at = 0;
        let mut out = Vec::new();
        for kind in self.kinds().chars() {
            let w = width(kind);
            let mut wide = [0u8; 8];
            wide[..w].copy_from_slice(&self.operands[at..at + w]);
            out.push((kind, u64::from_le_bytes(wide)));
            at += w;
        }
        out
    }

    /// Where a jump goes, in bytes from the start of the code.
    pub fn jump_target(&self) -> Option<u32> {
        let rel = match self.kinds() {
            "j" => i32::from(self.operands[0] as i8),
            "J" => self.u32(0) as i32,
            _ => return None,
        };
        Some((self.offset + 2).wrapping_add_signed(rel))
    }

    pub fn is_return(&self) -> bool {
        matches!(self.op, 144..=146)
    }

    pub fn is_enter(&self) -> bool {
        self.name().starts_with("enter")
    }
}

fn key(i: usize) -> u8 {
    ((((8 + i) & 15) << 4) | ((5 ^ i) & 15)) as u8
}

/// All instructions of the code; the reading stops at an opcode that is not
/// understood (then the message says where).
pub fn instructions(code: &[u8]) -> (Vec<Ins>, Option<String>) {
    let end = code.iter().rposition(|b| *b != 0).map_or(0, |i| i + 1);
    let mut out = Vec::new();
    let mut pc = 0;
    while pc < end {
        let Some(stored) = code.get(pc..pc + 2) else { break };
        let op = u16::from_le_bytes([stored[0], stored[1]]).wrapping_mul(OPCODE_FACTOR);
        let (name, kinds) = OPS.get(usize::from(op)).copied().unwrap_or_default();
        if name.is_empty() {
            return (out, Some(format!("opcode {op} at {pc:06x} is not understood")));
        }
        let len: usize = kinds.chars().map(width).sum();
        let Some(stored) = code.get(pc + 2..pc + 2 + len) else {
            return (out, Some(format!("the instruction at {pc:06x} is cut off")));
        };
        let operands = stored.iter().enumerate().map(|(i, b)| (b ^ key(i)).wrapping_mul(OPERAND_FACTOR)).collect();
        out.push(Ins { offset: pc as u32, op, operands });
        pc += 2 + len;
    }
    (out, None)
}

/// A function of the code.
#[derive(Debug, Clone, PartialEq)]
pub struct Function {
    /// Its first instruction (an index into the instructions).
    pub start: usize,
    /// One past its last instruction.
    pub end: usize,
    /// Code offset of its first instruction.
    pub offset: u32,
    /// Slots of arguments (from its `enter`).
    pub args: u32,
    /// Slots it returns (the most any of its returns gives back).
    pub returns: u32,
}

/// Splits the code into functions: one starts at the first instruction and at
/// every `enter` that follows a return.
pub fn functions(ins: &[Ins]) -> Vec<Function> {
    let mut starts = Vec::new();
    let mut returned = true;
    for (i, x) in ins.iter().enumerate() {
        if i == 0 || (returned && x.is_enter()) {
            starts.push(i);
        }
        returned = x.is_return();
    }
    let mut out = Vec::new();
    for (k, &start) in starts.iter().enumerate() {
        let end = starts.get(k + 1).copied().unwrap_or(ins.len());
        let first = &ins[start];
        let args = match first.name() {
            "enter" | "enter_aligned" => u32::from(first.u8(0) >> 4),
            "enter_wide" => u32::from(first.u8(0)),
            _ => 0,
        };
        let returns = ins[start..end]
            .iter()
            .map(|x| match x.name() {
                "ret_value" => 1,
                "ret_n" => u32::from(x.u8(0)),
                _ => 0,
            })
            .max()
            .unwrap_or(0);
        out.push(Function { start, end, offset: first.offset, args, returns });
    }
    out
}

/// Jenkins one-at-a-time hash of a name, lower case (as the game names scripts).
pub fn joaat(name: &str) -> u32 {
    let mut h: u32 = 0;
    for b in name.bytes().map(|b| b.to_ascii_lowercase()) {
        h = h.wrapping_add(u32::from(b));
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Stores an instruction the way the game does.
    pub fn store(op: u16, operands: &[u8]) -> Vec<u8> {
        // The inverse of `* 0x3315` modulo 2^16 and of `* 0x6D` modulo 256.
        let inv_op = (1..=u16::MAX).find(|i| i.wrapping_mul(OPCODE_FACTOR) == 1).unwrap();
        let inv = (1..=255u8).find(|i| i.wrapping_mul(OPERAND_FACTOR) == 1).unwrap();
        let mut out = op.wrapping_mul(inv_op).to_le_bytes().to_vec();
        out.extend(operands.iter().enumerate().map(|(i, b)| b.wrapping_mul(inv) ^ key(i)));
        out
    }

    #[test]
    fn decodes_what_it_stores() {
        let mut code = store(46, &[0x10, 0x27, 0, 0]); // push_i32 10000
        code.extend(store(144, &[])); // ret
        let (ins, stop) = instructions(&code);
        assert_eq!(stop, None);
        assert_eq!(ins.len(), 2);
        assert_eq!(ins[0].name(), "push_i32");
        assert_eq!(ins[0].u32(0), 10000);
        assert_eq!(ins[1].offset, 6);
    }

    #[test]
    fn hashes_names() {
        assert_eq!(joaat("ADDER"), joaat("adder"));
        assert_eq!(joaat("adder"), 0xB779_A091);
    }
}
