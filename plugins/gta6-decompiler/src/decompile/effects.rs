//! Stack effects learned from the game's scripts (`effects.tsv`, made by
//! `learn_effects.py`).

use std::collections::HashMap;

use crate::script::Ins;

/// (opcode, operands or None for any) → (slots taken, slots put back).
type EffectMap = HashMap<(u16, Option<Vec<u8>>), (u32, u32)>;

pub struct Effects {
    map: EffectMap,
    /// `call_method`: what it gives back, by its last operand.
    method_gives: HashMap<u8, u32>,
}

/// `0a1b` → `[0x0a, 0x1b]`; `*` (any operands) → `None`.
fn operands(hex: &str) -> Option<Vec<u8>> {
    (hex != "*")
        .then(|| (0..hex.len() / 2).filter_map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()).collect())
}

impl Effects {
    pub fn builtin() -> Effects {
        let mut effects = Effects { map: HashMap::new(), method_gives: HashMap::new() };
        for line in include_str!("../../effects.tsv").lines().filter(|l| !l.starts_with('#')) {
            effects.add(line);
        }
        effects
    }

    /// One line of `effects.tsv`: opcode, operands, taken, put back; or, for
    /// `call_method`, `~<last operand>` and what it puts back.
    fn add(&mut self, line: &str) {
        let f: Vec<&str> = line.split('\t').collect();
        let [op, ops, take, give] = f[..] else { return };
        if let Some(last) = ops.strip_prefix('~') {
            if let (Ok(last), Ok(give)) = (u8::from_str_radix(last, 16), give.parse()) {
                self.method_gives.insert(last, give);
            }
            return;
        }
        if let (Ok(op), Ok(take), Ok(give)) = (op.parse(), take.parse(), give.parse()) {
            self.map.insert((op, operands(ops)), (take, give));
        }
    }

    pub fn get(&self, i: &Ins) -> Option<(u32, u32)> {
        let learned = self.map.get(&(i.op, Some(i.operands.clone()))).or_else(|| self.map.get(&(i.op, None)));
        if let Some(e) = learned {
            return Some(*e);
        }
        if i.name() != "call_method" {
            return None;
        }
        // Takes as many slots as its first operand says (seen in nearly every case).
        let give = i.operands.last().and_then(|last| self.method_gives.get(last)).copied().unwrap_or(1);
        Some((u32::from(i.operands[0]), give))
    }
}
