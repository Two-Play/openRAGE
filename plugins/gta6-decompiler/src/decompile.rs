//! Turns the instructions of a function into C-like code.
//!
//! The stack machine is simulated: instructions that put values on the stack
//! build expressions, instructions that take them build statements. Jumps
//! become `if (...) goto label;`. Where the stack is not known (at a label,
//! after an instruction whose stack effect is not known), the values left are
//! written as `push(...)` and later reads as `pop()`, so nothing is hidden.
//!
//! Names: `argN`/`localN` are slots of the function, `G[a][b]` globals, `->fN`
//! fields at byte offset N. Natives get their names from the native database
//! where one is known, else `NATIVE_<address>`.

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write;

use crate::natives::Natives;

/// Stack effects learned from the game's scripts (`effects.tsv`, made by
/// `learn_effects.py`): (opcode, operands or None for any) → (taken, put back).
/// (opcode, operands or None for any) → (slots taken, slots put back).
type EffectMap = HashMap<(u16, Option<Vec<u8>>), (u32, u32)>;

pub struct Effects {
    map: EffectMap,
    /// `call_method`: what it gives back, by its last operand.
    method_gives: HashMap<u8, u32>,
}

impl Effects {
    pub fn builtin() -> Effects {
        let mut map = HashMap::new();
        let mut method_gives = HashMap::new();
        for line in include_str!("../effects.tsv").lines().filter(|l| !l.starts_with('#')) {
            let f: Vec<&str> = line.split('\t').collect();
            let [op, ops, take, give] = f[..] else { continue };
            if let Some(last) = ops.strip_prefix('~') {
                if let (Ok(last), Ok(give)) = (u8::from_str_radix(last, 16), give.parse()) {
                    method_gives.insert(last, give);
                }
                continue;
            }
            let (Ok(op), Ok(take), Ok(give)) = (op.parse(), take.parse(), give.parse()) else { continue };
            let ops = (ops != "*").then(|| {
                (0..ops.len() / 2).filter_map(|i| u8::from_str_radix(&ops[2 * i..2 * i + 2], 16).ok()).collect()
            });
            map.insert((op, ops), (take, give));
        }
        Effects { map, method_gives }
    }

    fn get(&self, i: &Ins) -> Option<(u32, u32)> {
        let learned = self.map.get(&(i.op, Some(i.operands.clone()))).or_else(|| self.map.get(&(i.op, None)));
        if let Some(e) = learned {
            return Some(*e);
        }
        if i.name() == "call_method" {
            // Takes as many slots as its first operand says (seen in nearly every case).
            let give = self.method_gives.get(i.operands.last()?).copied().unwrap_or(1);
            return Some((u32::from(i.operands[0]), give));
        }
        None
    }
}
use crate::script::{Function, Ins, Script, functions, instructions};

/// What a `call` to a function of another script needs: its argument and
/// result slots, if that script is at hand.
pub trait Resolver {
    fn signature(&mut self, script_hash: u32, offset: u32) -> Option<(u32, u32)>;
}

/// A resolver that knows no other script.
pub struct NoScripts;

impl Resolver for NoScripts {
    fn signature(&mut self, _: u32, _: u32) -> Option<(u32, u32)> {
        None
    }
}

#[derive(Debug, Clone)]
struct Expr {
    text: String,
    /// Stack slots the value takes.
    slots: u32,
    /// An operator expression that needs brackets inside another one.
    compound: bool,
    /// A call or something else that must not be lost when dropped.
    effect: bool,
}

impl Expr {
    fn leaf(text: impl Into<String>) -> Expr {
        Expr { text: text.into(), slots: 1, compound: false, effect: false }
    }

    fn wide(text: impl Into<String>, slots: u32) -> Expr {
        Expr { slots, ..Expr::leaf(text) }
    }

    fn op(text: String) -> Expr {
        Expr { compound: true, ..Expr::leaf(text) }
    }

    fn call(text: String, slots: u32) -> Expr {
        Expr { text, slots, compound: false, effect: true }
    }

    /// The text, in brackets if it is an operator expression.
    fn inner(&self) -> String {
        if self.compound { format!("({})", self.text) } else { self.text.clone() }
    }
}

/// Counts of what the decompiler could not express, for the summary.
#[derive(Debug, Default, Clone)]
pub struct Stats {
    pub functions: usize,
    pub instructions: usize,
    /// Instructions whose stack effect is not known (the stack is written out).
    pub opaque: usize,
    /// Instructions of unknown meaning with a learned stack effect.
    pub learned: usize,
    /// Calls into other scripts whose signature was not at hand.
    pub unresolved_calls: usize,
    pub natives: BTreeSet<u32>,
}

struct Body<'a> {
    out: String,
    stack: Vec<Expr>,
    labels: BTreeSet<u32>,
    stats: &'a mut Stats,
    natives: &'a Natives,
    effects: &'a Effects,
    temps: u32,
}

impl Body<'_> {
    fn line(&mut self, s: impl AsRef<str>) {
        self.out.push_str("    ");
        self.out.push_str(s.as_ref());
        self.out.push('\n');
    }

    fn push(&mut self, e: Expr) {
        self.stack.push(e);
    }

    /// Takes values worth `slots` slots from the stack, as one expression.
    /// More than one value becomes `{a, b}`; an empty stack gives `pop()`.
    fn pop_slots(&mut self, slots: u32) -> Expr {
        if slots == 0 {
            return Expr::leaf("");
        }
        let mut parts = Vec::new();
        let mut got = 0;
        while got < slots {
            match self.stack.pop() {
                Some(e) => {
                    got += e.slots;
                    parts.push(e);
                }
                None => {
                    got += 1;
                    parts.push(Expr::leaf("pop()"));
                }
            }
        }
        if parts.len() == 1 {
            return parts.pop().unwrap();
        }
        parts.reverse();
        Expr::wide(format!("{{{}}}", parts.iter().map(|e| e.text.as_str()).collect::<Vec<_>>().join(", ")), slots)
    }

    fn pop(&mut self) -> Expr {
        self.pop_slots(1)
    }

    /// Values for `slots` argument slots, first argument first.
    fn args(&mut self, slots: u32) -> Vec<Expr> {
        let mut out = Vec::new();
        let mut got = 0;
        while got < slots {
            let e = self.stack.pop().unwrap_or_else(|| Expr::leaf("pop()"));
            got += e.slots;
            out.push(e);
        }
        out.reverse();
        out
    }

    fn arg_list(args: &[Expr]) -> String {
        args.iter().map(|e| e.text.as_str()).collect::<Vec<_>>().join(", ")
    }

    /// Writes what is left on the stack as `push(...)`: before a label, a jump
    /// or an instruction whose stack effect is not known.
    fn spill(&mut self) {
        for e in std::mem::take(&mut self.stack) {
            self.line(format!("push({});", e.text));
        }
    }

    /// A value used twice: kept in a temporary unless it is simple.
    fn shared(&mut self, e: Expr) -> Expr {
        if !e.compound && !e.effect {
            return e;
        }
        self.temps += 1;
        let t = format!("t{}", self.temps);
        self.line(format!("var {t} = {};", e.text));
        Expr { text: t, compound: false, effect: false, ..e }
    }

    fn unary(&mut self, f: impl FnOnce(&Expr) -> String) {
        let a = self.pop();
        let text = f(&a);
        self.push(Expr::op(text));
    }

    fn binary(&mut self, op: &str) {
        let b = self.pop();
        let a = self.pop();
        self.push(Expr::op(format!("{} {op} {}", a.inner(), b.inner())));
    }

    fn func(&mut self, name: &str, pops: u32, slots: u32) {
        let args = self.args(pops);
        self.push(Expr::wide(format!("{name}({})", Self::arg_list(&args)), slots));
    }

    /// An instruction whose meaning is not known: written as `NAME(...)`.
    /// With a learned stack effect, its values are taken and given back as
    /// usual; without one, the stack is written out first.
    fn opaque(&mut self, i: &Ins) {
        let ops: Vec<String> =
            i.values().iter().map(|(k, v)| if *k == 'x' { format!("{v:#04x}") } else { v.to_string() }).collect();
        let name = if i.name() == "call_method" {
            let v = i.values();
            format!("method_{:x}", v[1].1)
        } else {
            i.name().to_uppercase()
        };
        if let Some((take, give)) = self.effects.get(i) {
            self.stats.learned += 1;
            let mut args: Vec<String> = self.args(take).into_iter().map(|e| e.text).collect();
            if i.name() != "call_method" {
                args.extend(ops);
            }
            let text = format!("{name}({})", args.join(", "));
            if give == 0 {
                self.line(format!("{text};"));
            } else {
                self.push(Expr::call(text, give));
            }
            return;
        }
        self.stats.opaque += 1;
        self.spill();
        self.line(format!("{name}({});  // stack effect not known", ops.join(", ")));
    }

    fn label(off: u32) -> String {
        format!("L_{off:06x}")
    }
}

const BINARY: &[(&str, &str)] = &[
    ("add", "+"),
    ("sub", "-"),
    ("mul", "*"),
    ("div", "/"),
    ("mod", "%"),
    ("and", "&"),
    ("or", "|"),
    ("xor", "^"),
    ("shl", "<<"),
    ("sar", ">>"),
    ("shr", ">>"),
    ("eq", "=="),
    ("ne", "!="),
    ("gt", ">"),
    ("ge", ">="),
    ("lt", "<"),
    ("le", "<="),
];

fn binary_op(base: &str) -> Option<&'static str> {
    BINARY.iter().find(|(n, _)| *n == base).map(|(_, o)| *o)
}

/// Splits `add_i32` into (`add`, `i32`).
fn typed(name: &str) -> Option<(&str, &str)> {
    let (base, ty) = name.rsplit_once('_')?;
    matches!(ty, "i32" | "u32" | "i64" | "u64" | "f32" | "f64").then_some((base, ty))
}

fn float(v: u64) -> String {
    let f = f32::from_bits(v as u32);
    if f.is_finite() && f == f.trunc() && f.abs() < 1e7 { format!("{f:.1}f") } else { format!("{f:?}f") }
}

/// The name of a variable slot: `local_get_3` → `local3`, `arg_get 5` → `arg5`.
fn slot_name(kind: &str, i: &Ins) -> (String, u32) {
    let n = i.name();
    let suffix = n.rsplit('_').next().unwrap_or("");
    if let Ok(k) = suffix.parse::<u32>() {
        return (format!("{kind}{k}"), 1);
    }
    let v = i.values();
    match (suffix, v.as_slice()) {
        ("n" | "wide", [(_, idx), (_, count), ..]) => (format!("{kind}{idx}"), (*count as u32).max(1)),
        (_, [(_, idx), ..]) => (format!("{kind}{idx}"), 1),
        _ => (format!("{kind}?"), 1),
    }
}

fn global(i: &Ins) -> String {
    let v = i.values();
    format!("G[{}][{}]", v[0].1, v[1].1)
}

/// Decompiles one function.
#[allow(clippy::too_many_arguments)]
fn function(
    script: &Script,
    ins: &[Ins],
    f: &Function,
    sigs: &HashMap<u32, (u32, u32)>,
    resolver: &mut dyn Resolver,
    natives: &Natives,
    effects: &Effects,
    stats: &mut Stats,
) -> String {
    let body = &ins[f.start..f.end];
    let labels: BTreeSet<u32> = body.iter().filter_map(Ins::jump_target).collect();
    let mut s = Body { out: String::new(), stack: Vec::new(), labels, stats, natives, effects, temps: 0 };
    let ret = match f.returns {
        0 => "void".to_owned(),
        1 => "var".to_owned(),
        n => format!("var{}", n * 8),
    };
    let params: Vec<String> = (0..f.args).map(|i| format!("var arg{i}")).collect();
    let entry = script.entry_points.iter().find(|(_, o)| *o == f.offset);
    let mut head = String::new();
    if let Some((hash, _)) = entry {
        let _ = writeln!(head, "// entry point {hash:08x}");
    }
    let _ = writeln!(head, "{ret} func_{:06x}({}) {{", f.offset, params.join(", "));

    for i in body {
        s.stats.instructions += 1;
        if s.labels.contains(&i.offset) {
            s.spill();
            s.out.push_str(&format!("{}:\n", Body::label(i.offset)));
        }
        let name = i.name();
        let v = i.values();
        match name {
            "nop" => {}
            _ if i.is_enter() => {}
            // ---- constants
            "push_0" | "push_1" | "push_2" | "push_3" | "push_4" | "push_5" | "push_6" | "push_7" | "push_8"
            | "push_9" => s.push(Expr::leaf(&name[5..])),
            "push_m1" => s.push(Expr::leaf("-1")),
            "push_f1" => s.push(Expr::leaf("1.0f")),
            "push_u8" => s.push(Expr::leaf(v[0].1.to_string())),
            "push_i32" => s.push(Expr::leaf((v[0].1 as u32 as i32).to_string())),
            "push_f32" => s.push(Expr::leaf(float(v[0].1))),
            "push_i64" => s.push(Expr::leaf(format!("{:#x}", v[0].1))),
            "push_bit" => s.push(Expr::leaf(format!("(1 << {})", v[0].1))),
            "push_data" => s.push(Expr::leaf(format!("DATA({:#x})", v[0].1))),
            "push_u8x4" | "push_i32x4" => {
                for (k, x) in &v {
                    let text = if *k == 'd' { (*x as u32 as i32).to_string() } else { x.to_string() };
                    s.push(Expr::leaf(text));
                }
            }
            "push_vec3" => {
                s.push(Expr::wide(format!("vec3({}, {}, {})", float(v[0].1), float(v[1].1), float(v[2].1)), 2))
            }
            // ---- variables
            _ if name.starts_with("arg_get") || name.starts_with("local_get") => {
                let kind = if name.starts_with("arg") { "arg" } else { "local" };
                let (var, slots) = slot_name(kind, i);
                let slots = if name.ends_with("_vec") { 2 } else { slots };
                s.push(Expr::wide(var, slots));
            }
            "arg_addr" | "local_addr" => {
                let (var, _) = slot_name(if name.starts_with("arg") { "arg" } else { "local" }, i);
                s.push(Expr::leaf(format!("&{var}")));
            }
            "stack_addr" => s.push(Expr::leaf(format!("&stack[{}]", v[0].1))),
            "global_addr" | "global_read_addr" => s.push(Expr::leaf(format!("&{}", global(i)))),
            _ if name.starts_with("global_get") || name.starts_with("global_read") => {
                let slots = match name {
                    "global_get_n" | "global_read_n" => v[2].1 as u32,
                    _ if name.ends_with("_vec") => 2,
                    _ => 1,
                };
                s.push(Expr::wide(global(i), slots.max(1)));
            }
            "this_get_i32" | "this_get_i64" | "this_raw_get_i32" | "this_raw_get_i64" => {
                s.push(Expr::leaf(format!("this->f{}", v[0].1)))
            }
            // ---- fields of an object or behind an address
            _ if (name.starts_with("obj_get") || name.starts_with("ptr_get") || name.starts_with("ext_get"))
                && name != "ptr_get_n"
                && name != "ext_get_n" =>
            {
                if name == "obj_get_n" {
                    s.opaque(i); // count in slots or bytes: not known, see effects.tsv
                    continue;
                }
                let slots = if name.ends_with("_vec") { 2 } else { 1 };
                let base = s.pop();
                let sep = if name.starts_with("ptr") { "->o" } else { "->f" };
                s.push(Expr::wide(format!("{}{sep}{}", base.inner(), v[0].1), slots.max(1)));
            }
            // A field of a value of b0 slots on the stack, at byte b1.
            _ if name.starts_with("stk_get") && name != "stk_get_n" => {
                let val = s.pop_slots(v[0].1 as u32);
                let slots = if name.ends_with("_vec") { 2 } else { 1 };
                s.push(Expr::wide(format!("{}.o{}", val.inner(), v[1].1), slots));
            }
            "arg_inc" | "local_inc" | "arg_dec" | "local_dec" => {
                let (var, _) = slot_name(if name.starts_with("arg") { "arg" } else { "local" }, i);
                s.line(format!("{var}{};", if name.ends_with("inc") { "++" } else { "--" }));
            }
            "obj_inc" | "ptr_inc" | "obj_dec" | "ptr_dec" => {
                let base = s.pop();
                let sep = if name.starts_with("ptr") { "->o" } else { "->f" };
                s.line(format!("{}{sep}{}{};", base.inner(), v[0].1, if name.ends_with("inc") { "++" } else { "--" }));
            }
            "switch" => {
                let x = s.pop();
                s.spill();
                s.line(format!("switch ({}) {{ /* case table {:#x}, {:#x} not read yet */ }}", x.text, v[0].1, v[1].1));
            }
            // n bytes at a byte offset behind an address: (offset, bytes).
            "ptr_get_n" => {
                let base = s.pop();
                s.push(Expr::wide(format!("{}->o{}", base.inner(), v[0].1), (v[1].1 as u32).div_ceil(8).max(1)));
            }
            "ptr_set_n" => {
                let val = s.pop_slots((v[1].1 as u32).div_ceil(8).max(1));
                let base = s.pop();
                s.line(format!("{}->o{} = {};", base.inner(), v[0].1, val.text));
            }
            "load_n" => {
                let p = s.pop();
                s.push(Expr::wide(format!("*{}", p.inner()), (v[0].1 as u32).div_ceil(8).max(1)));
            }
            "obj_set_ref" | "ptr_set_ref" | "ext_set_ref" => {
                let val = s.pop();
                let base = s.pop();
                let sep = if name.starts_with("ptr") { "->o" } else { "->f" };
                s.line(format!("{}{sep}{} = ref({});", base.inner(), v[0].1, val.text));
            }
            "new" => {
                s.stats.learned += 1;
                s.line(format!(
                    "NEW(entry {}, {});  // makes an object; how it reaches the stack is not known",
                    v[0].1, v[1].1
                ));
            }
            "obj_addr" => {
                let base = s.pop();
                s.push(Expr::leaf(format!("&{}->f{}", base.inner(), v[0].1)));
            }
            "ptr_add" => {
                let base = s.pop();
                s.push(Expr::op(format!("{} + {}", base.inner(), v[0].1)));
            }
            "load_s8" | "load_u8" | "load_s16" | "load_u16" | "load_i32" | "load_i64" => {
                s.unary(|a| format!("*{}", a.inner()))
            }
            "array_get_s8" | "array_get_u8" | "array_get_s16" | "array_get_u16" | "array_get_i32" | "array_get_i64" => {
                let idx = s.pop();
                let arr = s.pop();
                s.push(Expr::leaf(format!("{}[{}]", arr.inner(), idx.text)));
            }
            "array_addr" => {
                let idx = s.pop();
                let arr = s.pop();
                s.push(Expr::leaf(format!("&{}[{}]", arr.inner(), idx.text)));
            }
            "array_len" | "array_len_i64" => s.unary(|a| format!("len({})", a.text)),
            // ---- stores
            _ if name.starts_with("local_set") || name.starts_with("arg_set") || name.starts_with("local_put") => {
                let kind = if name.starts_with("arg") { "arg" } else { "local" };
                let (var, slots) = slot_name(kind, i);
                let slots = if name.ends_with("_vec") { 2 } else { slots };
                let val = s.pop_slots(slots);
                s.line(format!("{var} = {};", val.text));
                if name.starts_with("local_put") {
                    s.push(Expr::wide(var, slots));
                }
            }
            _ if name.starts_with("global_set") => {
                let slots = match name {
                    "global_set_n" => v[2].1 as u32,
                    "global_set_vec" => 2,
                    _ => 1,
                };
                let val = s.pop_slots(slots.max(1));
                s.line(format!("{} = {};", global(i), val.text));
            }
            // A field store takes the object (or address) and the value.
            _ if (name.starts_with("obj_set") || name.starts_with("ptr_set") || name.starts_with("ext_set"))
                && !name.ends_with("_ref") =>
            {
                let slots = match name {
                    _ if name.ends_with("_vec") => 2,
                    "obj_set_n" | "ptr_set_n" | "ext_set_n" | "obj_set_i32_n" | "ptr_set_i32_n" => v[1].1 as u32,
                    _ => 1,
                };
                let val = s.pop_slots(slots.max(1));
                let base = s.pop();
                let sep = if name.starts_with("ptr") { "->o" } else { "->f" };
                s.line(format!("{}{sep}{} = {};", base.inner(), v[0].1, val.text));
            }
            // ---- operators
            "not_i32" | "not_i64" => s.unary(|a| format!("!{}", a.inner())),
            "bool_i32" | "bool_i64" => s.unary(|a| format!("{} != 0", a.inner())),
            "neg_i32" | "neg_i64" | "neg_f32" | "neg_f64" => s.unary(|a| format!("-{}", a.inner())),
            "bnot_i32" | "bnot_i64" => s.unary(|a| format!("~{}", a.inner())),
            "inc_i32" => s.unary(|a| format!("{} + 1", a.inner())),
            "dec_i32" => s.unary(|a| format!("{} - 1", a.inner())),
            "abs_i32" | "abs_i64" | "abs_f32" | "sqrt_f32" | "sqr_f32" | "round_f32" | "floor_f32" | "ceil_f32"
            | "sign_i32" | "sign_i64" | "sign_f32" => {
                let f = name.split('_').next().unwrap().to_owned();
                s.unary(|a| format!("{f}({})", a.text));
                s.stack.last_mut().unwrap().compound = false;
            }
            "f32_to_i32" | "f64_to_i32" => s.unary(|a| format!("(int){}", a.inner())),
            "f32_to_i64" | "f64_to_i64" | "i32_to_i64" | "u32_to_i64" => s.unary(|a| format!("(int64){}", a.inner())),
            "i32_to_f32" | "u32_to_f32" | "i64_to_f32" | "u64_to_f32" | "f64_to_f32" => {
                s.unary(|a| format!("(float){}", a.inner()))
            }
            "i32_to_f64" | "u32_to_f64" | "i64_to_f64" | "u64_to_f64" | "f32_to_f64" => {
                s.unary(|a| format!("(double){}", a.inner()))
            }
            "sext8" | "zext8" | "sext16" | "zext16" | "nop_cast" => {}
            "min_i32" | "min_u32" | "min_i64" | "min_u64" | "min_f32" | "max_i32" | "max_u32" | "max_i64"
            | "max_u64" | "max_f32" | "pow_i32" | "pow_i64" => s.func(name.split('_').next().unwrap(), 2, 1),
            "clamp_i32" | "clamp_u32" | "clamp_f32" | "lerp_f32" => s.func(name.split('_').next().unwrap(), 3, 1),
            "vec_add" | "vec_sub" | "vec_mul" | "vec_div" | "vec_min" | "vec_max" => s.func(name, 4, 2),
            "vec_scale" => s.func(name, 3, 2),
            "vec_dot3" | "vec_dot4" => s.func(name, 4, 1),
            "vec_normalize3" | "vec_normalize4" => s.func(name, 2, 2),
            "vec3_make" => s.func("vec3", 3, 2),
            "vec_splat" => s.func(name, 1, 2),
            _ if typed(name).is_some_and(|(b, _)| binary_op(b).is_some()) => {
                s.binary(binary_op(typed(name).unwrap().0).unwrap())
            }
            // ---- stack
            "dup" => {
                let e = s.pop();
                let e = s.shared(e);
                s.push(e.clone());
                s.push(e);
            }
            "drop" => {
                let e = s.pop();
                if e.effect {
                    s.line(format!("{};", e.text));
                }
            }
            "drop_n" => {
                let e = s.pop_slots(v[0].1 as u32);
                if e.effect {
                    s.line(format!("{};", e.text));
                }
            }
            "zero_n" => {
                let p = s.pop();
                s.line(format!("memset({}, 0, {});", p.text, v[0].1));
            }
            // ---- calls
            "call_native" => {
                let (addr, a, r) = (v[0].1 as u32, v[1].1 as u32, v[2].1 as u32);
                s.stats.natives.insert(addr);
                let args = s.args(a);
                let text = format!("{}({})", s.natives.name(addr), Body::arg_list(&args));
                if r == 0 {
                    s.line(format!("{text};"));
                } else {
                    s.push(Expr::call(text, r));
                }
            }
            "call" => {
                let (which, off) = (v[0].1 as usize, v[1].1 as u32);
                let sig = if which == 0 {
                    sigs.get(&off).copied()
                } else {
                    script.imports.get(which).and_then(|h| resolver.signature(*h, off))
                };
                let callee = if which == 0 {
                    format!("func_{off:06x}")
                } else {
                    let h = script.imports.get(which).copied().unwrap_or(0);
                    format!("script_{h:08x}::func_{off:06x}")
                };
                match sig {
                    Some((a, r)) => {
                        let args = s.args(a);
                        let text = format!("{callee}({})", Body::arg_list(&args));
                        if r == 0 {
                            s.line(format!("{text};"));
                        } else {
                            s.push(Expr::call(text, r));
                        }
                    }
                    None => {
                        s.stats.unresolved_calls += 1;
                        s.spill();
                        s.line(format!(
                            "{callee}(...);  // its script is not at hand: arguments and result stay on the stack"
                        ));
                    }
                }
            }
            // ---- control flow
            "ret" => {
                s.spill();
                s.line("return;");
            }
            "ret_value" | "ret_n" => {
                let val = s.pop_slots(if name == "ret_value" { 1 } else { v[0].1 as u32 });
                s.spill();
                s.line(format!("return {};", val.text));
            }
            "jmp" => {
                s.spill();
                s.line(format!("goto {};", Body::label(i.jump_target().unwrap())));
            }
            "jz" | "jz_i64" | "jnz" | "jnz_i64" => {
                let c = s.pop();
                s.spill();
                let neg = name.starts_with("jz");
                let cond = if neg { format!("!{}", c.inner()) } else { c.text };
                s.line(format!("if ({cond}) goto {};", Body::label(i.jump_target().unwrap())));
            }
            _ if name.starts_with('j') && typed(name).is_some() => {
                let base = &typed(name).unwrap().0[1..];
                let op = binary_op(base).unwrap_or("?");
                let b = s.pop();
                let a = s.pop();
                s.spill();
                s.line(format!(
                    "if ({} {op} {}) goto {};",
                    a.inner(),
                    b.inner(),
                    Body::label(i.jump_target().unwrap())
                ));
            }
            _ => s.opaque(i),
        }
    }
    s.spill();
    let mut out = head;
    out.push_str(&s.out);
    out.push_str("}\n");
    out
}

/// The result of decompiling a script.
pub struct Output {
    pub code: String,
    pub stats: Stats,
}

/// Decompiles a whole script.
pub fn decompile(script: &Script, file_name: &str, natives: &Natives, resolver: &mut dyn Resolver) -> Output {
    let (ins, stop) = instructions(&script.code);
    let funcs = functions(&ins);
    let sigs: HashMap<u32, (u32, u32)> = funcs.iter().map(|f| (f.offset, (f.args, f.returns))).collect();
    let mut stats = Stats { functions: funcs.len(), ..Stats::default() };
    let effects = Effects::builtin();
    let mut bodies = String::new();
    for f in &funcs {
        bodies.push_str(&function(script, &ins, f, &sigs, resolver, natives, &effects, &mut stats));
        bodies.push('\n');
    }
    let mut out = String::new();
    let _ = writeln!(out, "// {file_name} (script {:08x})", script.name_hash);
    let _ = writeln!(out, "// Decompiled by the OpenRAGE plugin gta6-decompiler {}.", env!("CARGO_PKG_VERSION"));
    out.push_str(
        "// Pseudo-C, not compilable: argN/localN are slots, G[a][b] globals, ->fN fields at byte N.\n\
         // push()/pop() mark values where the stack could not be followed; UPPER_CASE(...) and\n\
         // method_N(...) are instructions whose meaning is not known yet. Native names and types come from\n\
         // https://natives-db.openrage.dev (Any16 = 16 bytes; \"?\" = a weak guess).\n",
    );
    if let Some(stop) = &stop {
        let _ = writeln!(out, "// The code could not be read to its end: {stop}.");
    }
    if !script.imports.is_empty() && script.imports.len() > 1 {
        let list: Vec<String> = script.imports[1..].iter().map(|h| format!("{h:08x}")).collect();
        let _ = writeln!(out, "// Builds on the scripts {}.", list.join(", "));
    }
    out.push('\n');
    if !stats.natives.is_empty() {
        out.push_str("// Natives used\n");
        for addr in &stats.natives {
            let _ = writeln!(out, "// {}", natives.declaration(*addr));
        }
        out.push('\n');
    }
    out.push_str(&bodies);
    Output { code: out, stats }
}
