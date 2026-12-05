#!/usr/bin/env python3
"""Learn the stack effects of instructions the decompiler does not know."""

# They are learned from scripts extracted from your own copy of GTA VI, and
# written to effects.tsv:
#
#     python3 -I learn_effects.py ~/gta6-scripts
#
# Compiled code leaves the stack empty between statements. So in a stretch of
# code between jumps and labels that holds exactly one instruction of unknown
# effect, that instruction must make up for what the known ones leave: its net
# effect, and the depth before it (taken as what it takes). Kept are effects
# that at least 85 % of at least 30 such stretches (or 70 % of 200) agree on, by
# opcode and operands (`call_method 01 2a000000 00`) or, where all operands
# agree, by opcode alone. Only these numbers are written; nothing of the scripts.

import re
import struct
import sys
from collections import Counter, defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent


def opcodes():
    """(names, operand kinds) of the opcodes, from the plugin's src/opcodes.rs."""
    pairs = re.findall(r'\("([^"]*)", "([^"]*)"\)', (HERE / "src" / "opcodes.rs").read_text())
    return [p[0] for p in pairs], [p[1] for p in pairs]


NAMES, KINDS = opcodes()
WIDTH = {"w": 2, "O": 2, "d": 4, "f": 4, "h": 4, "J": 4, "o": 4, "q": 8}
KEYS = [((((8 + i) & 15) << 4) | ((5 ^ i) & 15)) for i in range(16)]


def read(path):
    """Instructions (offset, opcode, operands) of a script file, or None."""
    d = path.read_bytes()
    if len(d) < 0x170 or struct.unpack_from("<III", d, 0x18) != (0x6F, 0xEADBCE67, 0x5936CAB2):
        return None
    ptr, size = struct.unpack_from("<Q", d, 0xE8)[0], struct.unpack_from("<I", d, 0xF8)[0]
    code = d[ptr - 0x5000_0000: ptr - 0x5000_0000 + size] if ptr else b""
    out, pc, end = [], 0, len(code.rstrip(b"\0"))
    while pc < end:
        op = (code[pc] | code[pc + 1] << 8) * 0x3315 & 0xFFFF
        if op >= len(NAMES) or not NAMES[op]:
            break
        n = sum(WIDTH.get(k, 1) for k in KINDS[op])
        o = bytes((b ^ KEYS[i]) * 0x6D & 0xFF for i, b in enumerate(code[pc + 2: pc + 2 + n]))
        out.append((pc, op, o))
        pc += 2 + n
    return out


BIN = {"add", "sub", "mul", "div", "mod", "and", "or", "xor", "shl", "sar", "shr",
       "eq", "ne", "gt", "ge", "lt", "le", "max", "min", "pow"}
UNARY = {"not_i32", "not_i64", "bool_i32", "bool_i64", "bnot_i32", "bnot_i64", "inc_i32", "dec_i32",
         "sext8", "zext8", "sext16", "zext16", "nop_cast"}
UNARY_PREFIXES = ("neg_", "abs_", "sqrt", "sqr_", "round", "floor", "ceil", "sign_")
VEC = {"vec_add": (4, 2), "vec_sub": (4, 2), "vec_mul": (4, 2), "vec_div": (4, 2), "vec_min": (4, 2),
       "vec_max": (4, 2), "vec_scale": (3, 2), "vec_dot3": (4, 1), "vec_dot4": (4, 1),
       "vec_normalize3": (2, 2), "vec_normalize4": (2, 2), "vec3_make": (3, 2), "vec_splat": (1, 2)}


def typed(n):
    """Split `add_i32` into (`add`, `i32`), or None."""
    b, _, t = n.rpartition("_")
    return (b, t) if b and t in ("i32", "u32", "i64", "u64", "f32", "f64") else None


def wide(n, count, counted=("_n",)):
    """Slots of a value read or written: `count` for the suffixes counted, 2 for `_vec`, else 1."""
    if n.endswith(counted):
        return count
    return 2 if n.endswith("_vec") else 1


def bytes_slots(nbytes):
    """Slots of `nbytes` bytes."""
    return (nbytes + 7) // 8


def push(n, _o):
    """Effect of a push_* constant."""
    return (0, {"push_u8x4": 4, "push_i32x4": 4, "push_vec3": 2}.get(n, 1))


def field_get(n, _o):
    """Effect of a field read; obj_get_n is left to learning."""
    return None if n == "obj_get_n" else (1, wide(n, 1))


def field_set(n, o):
    """Effect of a field store: the object and the value, nothing back."""
    if n.endswith("_vec"):
        return (3, 0)
    return (o[1] + 1, 0) if n.endswith("_n") else (2, 0)


def is_unary(n):
    """Whether an instruction takes one value and gives one back."""
    return n in UNARY or n.startswith(UNARY_PREFIXES) or "_to_" in n


def is_field_get(n):
    """Whether an instruction reads a field of an object or behind an address."""
    return n.startswith(("obj_get", "ptr_get", "ext_get")) and n not in ("ptr_get_n", "ext_get_n")


def is_load(n):
    """Whether an instruction loads one value through an address."""
    return n.startswith("load_") and n not in ("load_n", "load_at")


def is_field_set(n):
    """Whether an instruction stores a field of an object or behind an address."""
    return n.startswith(("obj_set", "ptr_set", "ext_set")) and not n.endswith("_ref")


def is_typed_jump(n):
    """Whether an instruction compares two values and jumps."""
    return n.startswith("j") and typed(n) is not None


def is_binary(n):
    """Whether an instruction is a typed operator on two values."""
    t = typed(n)
    return t is not None and t[0] in BIN


# (test on the name, effect from name and operands), tried in order.
RULES = [
    (lambda n: n == "nop" or n.startswith("enter"), lambda _n, _o: (0, 0)),
    (lambda n: n.startswith("push_"), push),
    (lambda n: n.startswith(("arg_get", "local_get")), lambda n, o: (0, wide(n, o[1] if len(o) > 1 else 1, ("_n", "_wide")))),
    (lambda n: n in ("arg_addr", "local_addr", "stack_addr", "global_addr", "global_read_addr"), lambda _n, _o: (0, 1)),
    (lambda n: n.startswith(("global_get", "global_read")), lambda n, o: (0, wide(n, o[2] if len(o) > 2 else 1))),
    (lambda n: n.startswith(("this_get", "this_raw_get")), lambda _n, _o: (0, 1)),
    (is_field_get, field_get),
    (lambda n: n in ("obj_addr", "ptr_add"), lambda _n, _o: (1, 1)),
    (lambda n: n == "ptr_get_n", lambda _n, o: (1, bytes_slots(o[1]))),
    (lambda n: n == "ptr_set_n", lambda _n, o: (1 + bytes_slots(o[1]), 0)),
    (lambda n: n == "load_n", lambda _n, o: (1, bytes_slots(int.from_bytes(o[:2], "little")))),
    (lambda n: n in ("obj_set_ref", "ptr_set_ref", "ext_set_ref"), lambda _n, _o: (2, 0)),
    (is_load, lambda _n, _o: (1, 1)),
    (lambda n: n.startswith("array_get_") and n != "array_get_n", lambda _n, _o: (2, 1)),
    (lambda n: n == "array_addr", lambda _n, _o: (2, 1)),
    (lambda n: n.startswith("array_len"), lambda _n, _o: (1, 1)),
    (lambda n: n.startswith(("local_set", "arg_set")), lambda n, o: (wide(n, o[1] if len(o) > 1 else 1), 0)),
    (lambda n: n.startswith("local_put"), lambda n, _o: (2, 2) if n.endswith("_vec") else (1, 1)),
    (lambda n: n.startswith("global_set"), lambda n, o: (wide(n, o[2] if len(o) > 2 else 1), 0)),
    (is_field_set, field_set),
    (is_unary, lambda _n, _o: (1, 1)),
    (lambda n: n.startswith(("clamp", "lerp")), lambda _n, _o: (3, 1)),
    (lambda n: n in VEC or n.startswith("vec_normalize"), lambda n, _o: VEC.get(n, (2, 2))),
    (is_binary, lambda _n, _o: (2, 1)),
    (lambda n: n in ("dup",), lambda _n, _o: (1, 2)),
    (lambda n: n in ("drop", "zero_n", "ret_value"), lambda _n, _o: (1, 0)),
    (lambda n: n in ("drop_n", "ret_n"), lambda _n, o: (o[0], 0)),
    (lambda n: n in ("ret", "jmp"), lambda _n, _o: (0, 0)),
    (lambda n: n in ("jz", "jnz", "jz_i64", "jnz_i64"), lambda _n, _o: (1, 0)),
    (is_typed_jump, lambda _n, _o: (2, 0)),
]


def eff(n, o):
    """Return (pops, pushes) as the decompiler assumes, or None."""
    for test, effect in RULES:
        if test(n):
            return effect(n, o)
    return None


TERM = {"jmp", "ret", "ret_value", "ret_n", "switch"}


def ok(total, agree):
    """Tell whether enough stretches agree: 85 % of 30, or 70 % of 200."""
    return (total >= 30 and agree / total >= 0.85) or (total >= 200 and agree / total >= 0.7)


def jump_targets(ins):
    """Code offsets that jumps go to."""
    targets = set()
    for pc, op, o in ins:
        k = KINDS[op]
        if k == "J":
            targets.add(pc + 2 + struct.unpack("<i", o[:4])[0])
        elif k == "j":
            targets.add(pc + 2 + struct.unpack("<b", o[:1])[0])
    return targets


def stretches(ins):
    """Split the instructions at labels and after jumps and returns."""
    targets = jump_targets(ins)
    block, blocks = [], []
    for x in ins:
        if x[0] in targets and block:
            blocks.append(block)
            block = []
        block.append(x)
        if NAMES[x[1]] in TERM or KINDS[x[1]] in ("J", "j"):
            blocks.append(block)
            block = []
    return blocks


def known_effect(n, o):
    """Effect of an instruction, None if unknown; a `call` is never known here."""
    if n == "call_native":
        return (o[4], o[5])
    return None if n == "call" else eff(n, o)


def lone_unknown(block):
    """Find the one instruction of unknown effect: ((opcode, operands), (net, depth before)), else None."""
    unknown, depth, before = None, 0, 0
    for _, op, o in block:
        n = NAMES[op]
        e = known_effect(n, o)
        if e is not None:
            depth += e[1] - e[0]
        elif unknown is not None or n == "call":
            return None
        else:
            unknown, before = (op, o), depth
    return (unknown, (-depth, before)) if unknown else None


def collect(folder):
    """Counts of (net effect, depth before) per unknown (opcode, operands)."""
    stats = defaultdict(Counter)
    for path in sorted(Path(folder).rglob("*.#script")):
        for b in stretches(read(path) or []):
            found = lone_unknown(b)
            if found:
                stats[found[0]][found[1]] += 1
    return stats


def agreed(c):
    """(taken, put back) that enough stretches agree on, else None."""
    (net, before), n = c.most_common(1)[0]
    return (before, before + net) if ok(sum(c.values()), n) and before + net >= 0 else None


def effect_rows(stats):
    """Rows per opcode where all operands agree, else per (opcode, operands)."""
    by_op = defaultdict(Counter)
    for (op, o), c in stats.items():
        by_op[op] += c
    rows = []
    for op, c in sorted(by_op.items()):
        e = agreed(c)
        if e:
            rows.append(f"{op}\t*\t{e[0]}\t{e[1]}")
            continue
        for (op2, o), c2 in sorted(stats.items()):
            e = agreed(c2) if op2 == op else None
            if e:
                rows.append(f"{op}\t{o.hex()}\t{e[0]}\t{e[1]}")
    return rows


def method_rows(stats):
    """Fallback rows for call_method: what it gives back, by its last operand."""
    # It takes its first operand's slots; what it gives back follows its last
    # operand more often than not.
    give = defaultdict(Counter)
    for (op, o), c in stats.items():
        if NAMES[op] != "call_method":
            continue
        for (net, before), k in c.items():
            if before == o[0] and o[0] + net in (0, 1):
                give[o[-1]][o[0] + net] += k
    op = NAMES.index("call_method")
    return [f"{op}\t~{last:02x}\t-1\t{c.most_common(1)[0][0]}"
            for last, c in sorted(give.items()) if sum(c.values()) >= 30]


def main():
    """Learn from the scripts in the folder given and write effects.tsv."""
    if len(sys.argv) != 2 or not Path(sys.argv[1]).is_dir():
        sys.exit("usage: python3 -I learn_effects.py <folder of extracted .#script files>")
    stats = collect(sys.argv[1])
    rows = effect_rows(stats) + method_rows(stats)
    head = "# learned stack effects: opcode, operands (hex, * = any), slots taken, slots put back\n"
    (HERE / "effects.tsv").write_text(head + "\n".join(rows) + "\n")
    print(f"effects.tsv: {len(rows)} effects")


if __name__ == "__main__":
    main()
