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

mod body;
mod effects;
mod ops;

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write;

use body::Body;
use effects::Effects;
use ops::Calls;

use crate::natives::Natives;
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

/// The first line of a function: `var func_00012a(var arg0) {`, after its
/// entry point if it is one.
fn signature(script: &Script, f: &Function) -> String {
    let ret = match f.returns {
        0 => "void".to_owned(),
        1 => "var".to_owned(),
        n => format!("var{}", n * 8),
    };
    let params: Vec<String> = (0..f.args).map(|i| format!("var arg{i}")).collect();
    let mut head = String::new();
    if let Some((hash, _)) = script.entry_points.iter().find(|(_, o)| *o == f.offset) {
        let _ = writeln!(head, "// entry point {hash:08x}");
    }
    let _ = writeln!(head, "{ret} func_{:06x}({}) {{", f.offset, params.join(", "));
    head
}

/// Decompiles one function.
fn function(
    calls: &mut Calls,
    ins: &[Ins],
    f: &Function,
    natives: &Natives,
    effects: &Effects,
    stats: &mut Stats,
) -> String {
    let body = &ins[f.start..f.end];
    let labels: BTreeSet<u32> = body.iter().filter_map(Ins::jump_target).collect();
    let mut s = Body { out: String::new(), stack: Vec::new(), labels, stats, natives, effects, temps: 0 };
    for i in body {
        s.stats.instructions += 1;
        if s.labels.contains(&i.offset) {
            s.spill();
            s.out.push_str(&format!("{}:\n", Body::label(i.offset)));
        }
        ops::step(&mut s, calls, i);
    }
    s.spill();
    let mut out = signature(calls.script, f);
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
    let mut calls = Calls { script, sigs: &sigs, resolver };
    let mut bodies = String::new();
    for f in &funcs {
        bodies.push_str(&function(&mut calls, &ins, f, natives, &effects, &mut stats));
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
    if script.imports.len() > 1 {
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
