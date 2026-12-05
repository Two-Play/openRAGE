//! The simulated stack of a function and the code written for it.

use std::collections::BTreeSet;

use super::Stats;
use super::effects::Effects;
use crate::natives::Natives;
use crate::script::Ins;

#[derive(Debug, Clone)]
pub(super) struct Expr {
    pub(super) text: String,
    /// Stack slots the value takes.
    pub(super) slots: u32,
    /// An operator expression that needs brackets inside another one.
    pub(super) compound: bool,
    /// A call or something else that must not be lost when dropped.
    pub(super) effect: bool,
}

impl Expr {
    pub(super) fn leaf(text: impl Into<String>) -> Expr {
        Expr { text: text.into(), slots: 1, compound: false, effect: false }
    }

    pub(super) fn wide(text: impl Into<String>, slots: u32) -> Expr {
        Expr { slots, ..Expr::leaf(text) }
    }

    pub(super) fn op(text: String) -> Expr {
        Expr { compound: true, ..Expr::leaf(text) }
    }

    pub(super) fn call(text: String, slots: u32) -> Expr {
        Expr { text, slots, compound: false, effect: true }
    }

    /// The text, in brackets if it is an operator expression.
    pub(super) fn inner(&self) -> String {
        if self.compound { format!("({})", self.text) } else { self.text.clone() }
    }
}

pub(super) struct Body<'a> {
    pub(super) out: String,
    pub(super) stack: Vec<Expr>,
    pub(super) labels: BTreeSet<u32>,
    pub(super) stats: &'a mut Stats,
    pub(super) natives: &'a Natives,
    pub(super) effects: &'a Effects,
    pub(super) temps: u32,
}

impl Body<'_> {
    pub(super) fn line(&mut self, s: impl AsRef<str>) {
        self.out.push_str("    ");
        self.out.push_str(s.as_ref());
        self.out.push('\n');
    }

    pub(super) fn push(&mut self, e: Expr) {
        self.stack.push(e);
    }

    /// Takes values worth `slots` slots from the stack, as one expression.
    /// More than one value becomes `{a, b}`; an empty stack gives `pop()`.
    pub(super) fn pop_slots(&mut self, slots: u32) -> Expr {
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

    pub(super) fn pop(&mut self) -> Expr {
        self.pop_slots(1)
    }

    /// Values for `slots` argument slots, first argument first.
    pub(super) fn args(&mut self, slots: u32) -> Vec<Expr> {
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

    pub(super) fn arg_list(args: &[Expr]) -> String {
        args.iter().map(|e| e.text.as_str()).collect::<Vec<_>>().join(", ")
    }

    /// Writes what is left on the stack as `push(...)`: before a label, a jump
    /// or an instruction whose stack effect is not known.
    pub(super) fn spill(&mut self) {
        for e in std::mem::take(&mut self.stack) {
            self.line(format!("push({});", e.text));
        }
    }

    /// A value used twice: kept in a temporary unless it is simple.
    pub(super) fn shared(&mut self, e: Expr) -> Expr {
        if !e.compound && !e.effect {
            return e;
        }
        self.temps += 1;
        let t = format!("t{}", self.temps);
        self.line(format!("var {t} = {};", e.text));
        Expr { text: t, compound: false, effect: false, ..e }
    }

    pub(super) fn unary(&mut self, f: impl FnOnce(&Expr) -> String) {
        let a = self.pop();
        let text = f(&a);
        self.push(Expr::op(text));
    }

    pub(super) fn binary(&mut self, op: &str) {
        let b = self.pop();
        let a = self.pop();
        self.push(Expr::op(format!("{} {op} {}", a.inner(), b.inner())));
    }

    pub(super) fn func(&mut self, name: &str, pops: u32, slots: u32) {
        let args = self.args(pops);
        self.push(Expr::wide(format!("{name}({})", Self::arg_list(&args)), slots));
    }

    /// An instruction whose meaning is not known: written as `NAME(...)`.
    /// With a learned stack effect, its values are taken and given back as
    /// usual; without one, the stack is written out first.
    pub(super) fn opaque(&mut self, i: &Ins) {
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
            self.result(format!("{name}({})", args.join(", ")), give);
            return;
        }
        self.stats.opaque += 1;
        self.spill();
        self.line(format!("{name}({});  // stack effect not known", ops.join(", ")));
    }

    /// A call's text: a statement without result, else a value.
    pub(super) fn result(&mut self, text: String, slots: u32) {
        if slots == 0 {
            self.line(format!("{text};"));
        } else {
            self.push(Expr::call(text, slots));
        }
    }

    /// A value taken and dropped: written when it has an effect.
    pub(super) fn drop_value(&mut self, e: Expr) {
        if e.effect {
            self.line(format!("{};", e.text));
        }
    }

    pub(super) fn label(off: u32) -> String {
        format!("L_{off:06x}")
    }
}
