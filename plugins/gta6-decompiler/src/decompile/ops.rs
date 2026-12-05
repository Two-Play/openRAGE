//! What each instruction does to the simulated stack and the code. Every
//! instruction the decompiler knows has a handler, found by its name in
//! [`BY_NAME`] or by a test on its name in [`BY_TEST`], once per opcode.

use std::collections::HashMap;
use std::sync::OnceLock;

use super::Resolver;
use super::body::{Body, Expr};
use crate::opcodes::OPS;
use crate::script::{Ins, Script};

/// What calls need to know besides the function itself.
pub(super) struct Calls<'a> {
    pub script: &'a Script,
    /// Signatures of the script's own functions, by code offset.
    pub sigs: &'a HashMap<u32, (u32, u32)>,
    pub resolver: &'a mut dyn Resolver,
}

/// Operand values, by kind, in order.
type Values = [(char, u64)];

type Op = fn(&mut Body, &mut Calls, &Ins, &Values);

/// A test on an instruction's name.
type Test = fn(&str) -> bool;

/// Turns one instruction into code; what no handler knows is written as `NAME(...)`.
pub(super) fn step(s: &mut Body, calls: &mut Calls, i: &Ins) {
    static TABLE: OnceLock<Vec<Option<Op>>> = OnceLock::new();
    let table = TABLE.get_or_init(|| OPS.iter().map(|(name, _)| handler(name)).collect());
    match table.get(usize::from(i.op)).copied().flatten() {
        Some(op) => op(s, calls, i, &i.values()),
        None => s.opaque(i),
    }
}

fn handler(name: &str) -> Option<Op> {
    let by_name = BY_NAME.iter().find(|(n, _)| n.contains(&name)).map(|(_, op)| *op);
    by_name.or_else(|| BY_TEST.iter().find(|(test, _)| test(name)).map(|(_, op)| *op))
}

const BY_NAME: &[(&[&str], Op)] = &[
    (&["nop", "sext8", "zext8", "sext16", "zext16", "nop_cast"], nothing),
    (&["dup"], dup),
    (&["drop"], drop),
    (&["drop_n"], drop_n),
    (&["zero_n"], zero_n),
    (&["push_0", "push_1", "push_2", "push_3", "push_4", "push_5", "push_6", "push_7", "push_8", "push_9"], push_digit),
    (&["push_m1", "push_f1", "push_u8", "push_i32", "push_f32", "push_i64", "push_bit", "push_data"], push_value),
    (&["push_u8x4", "push_i32x4"], push_x4),
    (&["push_vec3"], push_vec3),
    (&["arg_addr", "local_addr"], var_addr),
    (&["arg_inc", "local_inc", "arg_dec", "local_dec"], var_inc),
    (&["stack_addr"], stack_addr),
    (&["global_addr", "global_read_addr"], global_addr),
    (&["this_get_i32", "this_get_i64", "this_raw_get_i32", "this_raw_get_i64"], this_get),
    // Its count in slots or bytes is not known: see effects.tsv.
    (&["obj_get_n"], opaque),
    (&["obj_inc", "ptr_inc", "obj_dec", "ptr_dec"], field_inc),
    (&["ptr_get_n"], ptr_get_n),
    (&["obj_addr"], obj_addr),
    (&["ptr_add"], ptr_add),
    (&["load_n"], load_n),
    (&["load_s8", "load_u8", "load_s16", "load_u16", "load_i32", "load_i64"], unary),
    (&["array_get_s8", "array_get_u8", "array_get_s16", "array_get_u16", "array_get_i32", "array_get_i64"], array_get),
    (&["array_addr"], array_addr),
    (&["array_len", "array_len_i64"], unary),
    (&["new"], new),
    (&["obj_set_ref", "ptr_set_ref", "ext_set_ref"], field_set_ref),
    (&["ptr_set_n"], ptr_set_n),
    (&["not_i32", "not_i64", "bool_i32", "bool_i64", "neg_i32", "neg_i64", "neg_f32", "neg_f64"], unary),
    (&["bnot_i32", "bnot_i64", "inc_i32", "dec_i32"], unary),
    (&["f32_to_i32", "f64_to_i32", "f32_to_i64", "f64_to_i64", "i32_to_i64", "u32_to_i64"], unary),
    (&["i32_to_f32", "u32_to_f32", "i64_to_f32", "u64_to_f32", "f64_to_f32"], unary),
    (&["i32_to_f64", "u32_to_f64", "i64_to_f64", "u64_to_f64", "f32_to_f64"], unary),
    (&["abs_i32", "abs_i64", "abs_f32", "sqrt_f32", "sqr_f32", "round_f32", "floor_f32", "ceil_f32"], func),
    (&["sign_i32", "sign_i64", "sign_f32", "min_i32", "min_u32", "min_i64", "min_u64", "min_f32"], func),
    (&["max_i32", "max_u32", "max_i64", "max_u64", "max_f32", "pow_i32", "pow_i64"], func),
    (&["clamp_i32", "clamp_u32", "clamp_f32", "lerp_f32"], func),
    (&["vec_add", "vec_sub", "vec_mul", "vec_div", "vec_min", "vec_max", "vec_scale", "vec_dot3"], func),
    (&["vec_dot4", "vec_normalize3", "vec_normalize4", "vec3_make", "vec_splat"], func),
    (&["call_native"], call_native),
    (&["call"], call),
    (&["ret"], ret),
    (&["ret_value", "ret_n"], ret_value),
    (&["jmp"], jmp),
    (&["jz", "jz_i64", "jnz", "jnz_i64"], jump_if),
    (&["switch"], switch),
];

/// Tried in order, for the names not in [`BY_NAME`].
const BY_TEST: &[(Test, Op)] = &[
    (|n| n.starts_with("enter"), nothing),
    (|n| has_prefix(n, &["arg_get", "local_get"]), var_get),
    (|n| has_prefix(n, &["global_get", "global_read"]), global_get),
    (|n| has_prefix(n, &["obj_get", "ptr_get", "ext_get"]) && n != "ext_get_n", field_get),
    (|n| n.starts_with("stk_get") && n != "stk_get_n", stk_get),
    (|n| has_prefix(n, &["local_set", "arg_set", "local_put"]), var_set),
    (|n| n.starts_with("global_set"), global_set),
    (|n| has_prefix(n, &["obj_set", "ptr_set", "ext_set"]), field_set),
    (|n| binary_of(n).is_some(), binary),
    (|n| n.starts_with('j') && typed(n).is_some(), jump_compare),
];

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

/// One-value operators: (name, text before the value, text after it).
const UNARY: &[(&str, &str, &str)] = &[
    ("not", "!", ""),
    ("bool", "", " != 0"),
    ("neg", "-", ""),
    ("bnot", "~", ""),
    ("inc", "", " + 1"),
    ("dec", "", " - 1"),
    ("load", "*", ""),
    ("to_i32", "(int)", ""),
    ("to_i64", "(int64)", ""),
    ("to_f32", "(float)", ""),
    ("to_f64", "(double)", ""),
];

/// Written as functions: (name, its function, slots taken, slots given back).
const FUNCS: &[(&str, &str, u32, u32)] = &[
    ("min", "min", 2, 1),
    ("max", "max", 2, 1),
    ("pow", "pow", 2, 1),
    ("clamp", "clamp", 3, 1),
    ("lerp", "lerp", 3, 1),
    ("vec_add", "vec_add", 4, 2),
    ("vec_sub", "vec_sub", 4, 2),
    ("vec_mul", "vec_mul", 4, 2),
    ("vec_div", "vec_div", 4, 2),
    ("vec_min", "vec_min", 4, 2),
    ("vec_max", "vec_max", 4, 2),
    ("vec_scale", "vec_scale", 3, 2),
    ("vec_dot3", "vec_dot3", 4, 1),
    ("vec_dot4", "vec_dot4", 4, 1),
    ("vec_normalize3", "vec_normalize3", 2, 2),
    ("vec_normalize4", "vec_normalize4", 2, 2),
    ("vec3_make", "vec3", 3, 2),
    ("vec_splat", "vec_splat", 1, 2),
];

fn binary_op(base: &str) -> Option<&'static str> {
    BINARY.iter().find(|(n, _)| *n == base).map(|(_, o)| *o)
}

/// Splits `add_i32` into (`add`, `i32`).
fn typed(name: &str) -> Option<(&str, &str)> {
    let (base, ty) = name.rsplit_once('_')?;
    matches!(ty, "i32" | "u32" | "i64" | "u64" | "f32" | "f64").then_some((base, ty))
}

/// The C operator of a typed binary instruction (`add_i32` → `+`).
fn binary_of(name: &str) -> Option<&'static str> {
    typed(name).and_then(|(base, _)| binary_op(base))
}

fn float(v: u64) -> String {
    let f = f32::from_bits(v as u32);
    if f.is_finite() && f == f.trunc() && f.abs() < 1e7 { format!("{f:.1}f") } else { format!("{f:?}f") }
}

fn has_prefix(name: &str, prefixes: &[&str]) -> bool {
    prefixes.iter().any(|p| name.starts_with(p))
}

/// `arg` for the instructions on arguments, else `local`.
fn kind(name: &str) -> &'static str {
    if name.starts_with("arg") { "arg" } else { "local" }
}

/// Field separator: `->o` (byte offset behind an address) or `->f` (field of an object).
fn sep(name: &str) -> &'static str {
    if name.starts_with("ptr") { "->o" } else { "->f" }
}

/// 2 slots for a `_vec` instruction, else `slots`.
fn vec_or(name: &str, slots: u32) -> u32 {
    if name.ends_with("_vec") { 2 } else { slots }
}

fn inc_dec(name: &str) -> &'static str {
    if name.ends_with("inc") { "++" } else { "--" }
}

/// Slots of `bytes` bytes (at least one).
fn slots_of(bytes: u64) -> u32 {
    (bytes as u32).div_ceil(8).max(1)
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

fn global(v: &Values) -> String {
    format!("G[{}][{}]", v[0].1, v[1].1)
}

// ---- stack

fn nothing(_: &mut Body, _: &mut Calls, _: &Ins, _: &Values) {}

fn opaque(s: &mut Body, _: &mut Calls, i: &Ins, _: &Values) {
    s.opaque(i);
}

fn dup(s: &mut Body, _: &mut Calls, _: &Ins, _: &Values) {
    let e = s.pop();
    let e = s.shared(e);
    s.push(e.clone());
    s.push(e);
}

fn drop(s: &mut Body, _: &mut Calls, _: &Ins, _: &Values) {
    let e = s.pop();
    s.drop_value(e);
}

fn drop_n(s: &mut Body, _: &mut Calls, _: &Ins, v: &Values) {
    let e = s.pop_slots(v[0].1 as u32);
    s.drop_value(e);
}

fn zero_n(s: &mut Body, _: &mut Calls, _: &Ins, v: &Values) {
    let p = s.pop();
    s.line(format!("memset({}, 0, {});", p.text, v[0].1));
}

// ---- constants

fn push_digit(s: &mut Body, _: &mut Calls, i: &Ins, _: &Values) {
    s.push(Expr::leaf(&i.name()[5..]));
}

fn push_value(s: &mut Body, _: &mut Calls, i: &Ins, v: &Values) {
    let x = v.first().map_or(0, |v| v.1);
    let text = match i.name() {
        "push_m1" => "-1".to_owned(),
        "push_f1" => "1.0f".to_owned(),
        "push_i32" => (x as u32 as i32).to_string(),
        "push_f32" => float(x),
        "push_i64" => format!("{x:#x}"),
        "push_bit" => format!("(1 << {x})"),
        "push_data" => format!("DATA({x:#x})"),
        _ => x.to_string(),
    };
    s.push(Expr::leaf(text));
}

fn push_x4(s: &mut Body, _: &mut Calls, _: &Ins, v: &Values) {
    for (k, x) in v {
        let text = if *k == 'd' { (*x as u32 as i32).to_string() } else { x.to_string() };
        s.push(Expr::leaf(text));
    }
}

fn push_vec3(s: &mut Body, _: &mut Calls, _: &Ins, v: &Values) {
    s.push(Expr::wide(format!("vec3({}, {}, {})", float(v[0].1), float(v[1].1), float(v[2].1)), 2));
}

// ---- variables

fn var_get(s: &mut Body, _: &mut Calls, i: &Ins, _: &Values) {
    let (var, slots) = slot_name(kind(i.name()), i);
    s.push(Expr::wide(var, vec_or(i.name(), slots)));
}

fn var_addr(s: &mut Body, _: &mut Calls, i: &Ins, _: &Values) {
    let (var, _) = slot_name(kind(i.name()), i);
    s.push(Expr::leaf(format!("&{var}")));
}

fn var_inc(s: &mut Body, _: &mut Calls, i: &Ins, _: &Values) {
    let (var, _) = slot_name(kind(i.name()), i);
    s.line(format!("{var}{};", inc_dec(i.name())));
}

fn var_set(s: &mut Body, _: &mut Calls, i: &Ins, _: &Values) {
    let name = i.name();
    let (var, slots) = slot_name(kind(name), i);
    let slots = vec_or(name, slots);
    let val = s.pop_slots(slots);
    s.line(format!("{var} = {};", val.text));
    if name.starts_with("local_put") {
        s.push(Expr::wide(var, slots));
    }
}

fn stack_addr(s: &mut Body, _: &mut Calls, _: &Ins, v: &Values) {
    s.push(Expr::leaf(format!("&stack[{}]", v[0].1)));
}

fn global_addr(s: &mut Body, _: &mut Calls, _: &Ins, v: &Values) {
    s.push(Expr::leaf(format!("&{}", global(v))));
}

/// Slots of a global read or written: counted by `_n` instructions.
fn global_slots(name: &str, v: &Values) -> u32 {
    let slots = if name.ends_with("_n") { v[2].1 as u32 } else { vec_or(name, 1) };
    slots.max(1)
}

fn global_get(s: &mut Body, _: &mut Calls, i: &Ins, v: &Values) {
    s.push(Expr::wide(global(v), global_slots(i.name(), v)));
}

fn global_set(s: &mut Body, _: &mut Calls, i: &Ins, v: &Values) {
    let val = s.pop_slots(global_slots(i.name(), v));
    s.line(format!("{} = {};", global(v), val.text));
}

fn this_get(s: &mut Body, _: &mut Calls, _: &Ins, v: &Values) {
    s.push(Expr::leaf(format!("this->f{}", v[0].1)));
}

// ---- fields of an object or behind an address

fn field_get(s: &mut Body, _: &mut Calls, i: &Ins, v: &Values) {
    let base = s.pop();
    s.push(Expr::wide(format!("{}{}{}", base.inner(), sep(i.name()), v[0].1), vec_or(i.name(), 1)));
}

/// A field of a value of b0 slots on the stack, at byte b1.
fn stk_get(s: &mut Body, _: &mut Calls, i: &Ins, v: &Values) {
    let val = s.pop_slots(v[0].1 as u32);
    s.push(Expr::wide(format!("{}.o{}", val.inner(), v[1].1), vec_or(i.name(), 1)));
}

fn field_inc(s: &mut Body, _: &mut Calls, i: &Ins, v: &Values) {
    let base = s.pop();
    s.line(format!("{}{}{}{};", base.inner(), sep(i.name()), v[0].1, inc_dec(i.name())));
}

/// n bytes at a byte offset behind an address: (offset, bytes).
fn ptr_get_n(s: &mut Body, _: &mut Calls, _: &Ins, v: &Values) {
    let base = s.pop();
    s.push(Expr::wide(format!("{}->o{}", base.inner(), v[0].1), slots_of(v[1].1)));
}

fn ptr_set_n(s: &mut Body, _: &mut Calls, _: &Ins, v: &Values) {
    let val = s.pop_slots(slots_of(v[1].1));
    let base = s.pop();
    s.line(format!("{}->o{} = {};", base.inner(), v[0].1, val.text));
}

fn obj_addr(s: &mut Body, _: &mut Calls, _: &Ins, v: &Values) {
    let base = s.pop();
    s.push(Expr::leaf(format!("&{}->f{}", base.inner(), v[0].1)));
}

fn ptr_add(s: &mut Body, _: &mut Calls, _: &Ins, v: &Values) {
    let base = s.pop();
    s.push(Expr::op(format!("{} + {}", base.inner(), v[0].1)));
}

/// A field store takes the object (or address) and the value.
fn field_set(s: &mut Body, _: &mut Calls, i: &Ins, v: &Values) {
    let name = i.name();
    let counted = matches!(name, "obj_set_n" | "ext_set_n" | "obj_set_i32_n" | "ptr_set_i32_n");
    let slots = if counted { v[1].1 as u32 } else { vec_or(name, 1) };
    let val = s.pop_slots(slots.max(1));
    let base = s.pop();
    s.line(format!("{}{}{} = {};", base.inner(), sep(name), v[0].1, val.text));
}

fn field_set_ref(s: &mut Body, _: &mut Calls, i: &Ins, v: &Values) {
    let val = s.pop();
    let base = s.pop();
    s.line(format!("{}{}{} = ref({});", base.inner(), sep(i.name()), v[0].1, val.text));
}

fn load_n(s: &mut Body, _: &mut Calls, _: &Ins, v: &Values) {
    let p = s.pop();
    s.push(Expr::wide(format!("*{}", p.inner()), slots_of(v[0].1)));
}

fn array_get(s: &mut Body, _: &mut Calls, _: &Ins, _: &Values) {
    let idx = s.pop();
    let arr = s.pop();
    s.push(Expr::leaf(format!("{}[{}]", arr.inner(), idx.text)));
}

fn array_addr(s: &mut Body, _: &mut Calls, _: &Ins, _: &Values) {
    let idx = s.pop();
    let arr = s.pop();
    s.push(Expr::leaf(format!("&{}[{}]", arr.inner(), idx.text)));
}

fn new(s: &mut Body, _: &mut Calls, _: &Ins, v: &Values) {
    s.stats.learned += 1;
    s.line(format!("NEW(entry {}, {});  // makes an object; how it reaches the stack is not known", v[0].1, v[1].1));
}

// ---- operators

fn unary(s: &mut Body, _: &mut Calls, i: &Ins, _: &Values) {
    let name = i.name();
    if name.starts_with("array_len") {
        return s.unary(|a| format!("len({})", a.text));
    }
    // `f32_to_i32` → `to_i32`, `neg_f32` → `neg`.
    let key = name.find("_to_").map_or_else(|| name.split('_').next().unwrap_or(name), |at| &name[at + 1..]);
    let (_, before, after) = UNARY.iter().find(|(n, ..)| *n == key).copied().unwrap_or(("", "", ""));
    s.unary(|a| format!("{before}{}{after}", a.inner()));
}

fn func(s: &mut Body, _: &mut Calls, i: &Ins, _: &Values) {
    let name = i.name();
    let found = FUNCS.iter().find(|(n, ..)| *n == name || name.split('_').next() == Some(n));
    let (_, f, take, give) = found.copied().unwrap_or((name, name.split('_').next().unwrap_or(name), 1, 1));
    s.func(f, take, give);
}

fn binary(s: &mut Body, _: &mut Calls, i: &Ins, _: &Values) {
    s.binary(binary_of(i.name()).unwrap_or("?"));
}

// ---- calls

fn call_native(s: &mut Body, _: &mut Calls, _: &Ins, v: &Values) {
    let (addr, a, r) = (v[0].1 as u32, v[1].1 as u32, v[2].1 as u32);
    s.stats.natives.insert(addr);
    let args = s.args(a);
    let text = format!("{}({})", s.natives.name(addr), Body::arg_list(&args));
    s.result(text, r);
}

/// A call of the function at an offset of a script (0: this one).
fn call(s: &mut Body, calls: &mut Calls, _: &Ins, v: &Values) {
    let (which, off) = (v[0].1 as usize, v[1].1 as u32);
    let (sig, callee) = if which == 0 {
        (calls.sigs.get(&off).copied(), format!("func_{off:06x}"))
    } else {
        let h = calls.script.imports.get(which).copied();
        let sig = h.and_then(|h| calls.resolver.signature(h, off));
        (sig, format!("script_{:08x}::func_{off:06x}", h.unwrap_or(0)))
    };
    let Some((a, r)) = sig else {
        s.stats.unresolved_calls += 1;
        s.spill();
        s.line(format!("{callee}(...);  // its script is not at hand: arguments and result stay on the stack"));
        return;
    };
    let args = s.args(a);
    s.result(format!("{callee}({})", Body::arg_list(&args)), r);
}

// ---- control flow

fn target(i: &Ins) -> String {
    Body::label(i.jump_target().unwrap_or(0))
}

fn ret(s: &mut Body, _: &mut Calls, _: &Ins, _: &Values) {
    s.spill();
    s.line("return;");
}

fn ret_value(s: &mut Body, _: &mut Calls, i: &Ins, v: &Values) {
    let val = s.pop_slots(if i.name() == "ret_value" { 1 } else { v[0].1 as u32 });
    s.spill();
    s.line(format!("return {};", val.text));
}

fn jmp(s: &mut Body, _: &mut Calls, i: &Ins, _: &Values) {
    s.spill();
    s.line(format!("goto {};", target(i)));
}

fn jump_if(s: &mut Body, _: &mut Calls, i: &Ins, _: &Values) {
    let c = s.pop();
    s.spill();
    let cond = if i.name().starts_with("jz") { format!("!{}", c.inner()) } else { c.text };
    s.line(format!("if ({cond}) goto {};", target(i)));
}

/// Compare and jump: `jeq_i32` → `if (a == b) goto ...`.
fn jump_compare(s: &mut Body, _: &mut Calls, i: &Ins, _: &Values) {
    let base = typed(i.name()).map_or("", |(b, _)| b);
    let op = base.strip_prefix('j').and_then(binary_op).unwrap_or("?");
    let b = s.pop();
    let a = s.pop();
    s.spill();
    s.line(format!("if ({} {op} {}) goto {};", a.inner(), b.inner(), target(i)));
}

fn switch(s: &mut Body, _: &mut Calls, _: &Ins, v: &Values) {
    let x = s.pop();
    s.spill();
    s.line(format!("switch ({}) {{ /* case table {:#x}, {:#x} not read yet */ }}", x.text, v[0].1, v[1].1));
}
