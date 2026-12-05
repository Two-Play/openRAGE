#!/usr/bin/env python3
"""Learns the stack effects of the instructions the decompiler does not know,
from scripts extracted from your own copy of GTA VI, and writes effects.tsv.

    python3 -I learn_effects.py ~/gta6-scripts

Compiled code leaves the stack empty between statements. So in a stretch of
code between jumps and labels that holds exactly one instruction of unknown
effect, that instruction must make up for what the known ones leave: its net
effect, and the depth before it (taken as what it takes). Kept are effects
that at least 85 % of at least 30 such stretches (or 70 % of 200) agree on, by opcode and
operands (`call_method 01 2a000000 00`) or, where all operands agree, by
opcode alone. Only these numbers are written; nothing of the scripts.
"""

import json
import struct
import sys
from collections import Counter, defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent
NAMES, KINDS = [], []
for line in (HERE / "src" / "opcodes.rs").read_text().splitlines():
    import re
    for n, k in re.findall(r'\("([^"]*)", "([^"]*)"\)', line):
        NAMES.append(n)
        KINDS.append(k)
WIDTH = {"w": 2, "O": 2, "d": 4, "f": 4, "h": 4, "J": 4, "o": 4, "q": 8}
KEYS = [((((8 + i) & 15) << 4) | ((5 ^ i) & 15)) for i in range(16)]


def read(path):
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


BIN={"add","sub","mul","div","mod","and","or","xor","shl","sar","shr","eq","ne","gt","ge","lt","le","max","min","pow"}
def typed(n):
    if "_" not in n: return None
    b,t=n.rsplit("_",1)
    return (b,t) if t in("i32","u32","i64","u64","f32","f64") else None
def eff(n, o):
    """(pops, pushes) as the decompiler assumes, or None"""
    if n=="nop" or n.startswith("enter"): return (0,0)
    if n.startswith("push_"):
        if n in("push_u8x4","push_i32x4"): return (0,4)
        if n=="push_vec3": return (0,2)
        return (0,1)
    if n.startswith(("arg_get","local_get")):
        if n.endswith(("_n","_wide")): return (0,o[1])
        if n.endswith("_vec"): return (0,2)
        return (0,1)
    if n in("arg_addr","local_addr","stack_addr","global_addr","global_read_addr"): return (0,1)
    if n.startswith(("global_get","global_read")):
        if n.endswith("_n"): return (0,o[2])
        if n.endswith("_vec"): return (0,2)
        return (0,1)
    if n.startswith(("this_get","this_raw_get")): return (0,1)
    if n.startswith(("obj_get","ptr_get","ext_get")) and n not in("ptr_get_n","ext_get_n"):
        if n=="obj_get_n": return None
        if n.endswith("_vec"): return (1,2)
        return (1,1)
    if n in("obj_addr","ptr_add"): return (1,1)
    if n=="ptr_get_n": return (1,(o[1]+7)//8)
    if n=="ptr_set_n": return (1+(o[1]+7)//8,0)
    if n=="load_n": return (1,(int.from_bytes(o[:2],"little")+7)//8)
    if n in("obj_set_ref","ptr_set_ref","ext_set_ref"): return (2,0)
    if n.startswith("load_") and n not in("load_n","load_at"): return (1,1)
    if n.startswith("array_get_") and n!="array_get_n": return (2,1)
    if n=="array_addr": return (2,1)
    if n.startswith("array_len"): return (1,1)
    if n.startswith(("local_set","arg_set")):
        if n.endswith("_n"): return (o[1],0)
        if n.endswith("_vec"): return (2,0)
        return (1,0)
    if n.startswith("local_put"): return (2,2) if n.endswith("_vec") else (1,1)
    if n.startswith("global_set"):
        if n.endswith("_n"): return (o[2],0)
        if n.endswith("_vec"): return (2,0)
        return (1,0)
    if n.startswith(("obj_set","ptr_set","ext_set")) and not n.endswith("_ref"):
        if n.endswith("_vec"): return (3,0)
        if n.endswith("_n"): return (o[1]+1,0)
        return (2,0)
    if n in("not_i32","not_i64","bool_i32","bool_i64","bnot_i32","bnot_i64","inc_i32","dec_i32") or n.startswith(("neg_","abs_","sqrt","sqr_","round","floor","ceil","sign_")) or "_to_" in n or n in("sext8","zext8","sext16","zext16","nop_cast"): return (1,1)
    if n.startswith(("clamp","lerp")): return (3,1)
    if n in("vec_add","vec_sub","vec_mul","vec_div","vec_min","vec_max"): return (4,2)
    if n=="vec_scale": return (3,2)
    if n in("vec_dot3","vec_dot4"): return (4,1)
    if n.startswith("vec_normalize"): return (2,2)
    if n=="vec3_make": return (3,2)
    if n=="vec_splat": return (1,2)
    t=typed(n)
    if t and t[0] in BIN: return (2,1)
    if n=="dup": return (1,2)
    if n=="drop": return (1,0)
    if n=="drop_n": return (o[0],0)
    if n=="zero_n": return (1,0)
    if n=="ret": return (0,0)
    if n=="ret_value": return (1,0)
    if n=="ret_n": return (o[0],0)
    if n=="jmp": return (0,0)
    if n in("jz","jnz","jz_i64","jnz_i64"): return (1,0)
    if n.startswith("j") and t: return (2,0)
    return None


TERM = {"jmp", "ret", "ret_value", "ret_n", "switch"}


def ok(total, agree):
    """Enough stretches that agree: 85 % of 30, or 70 % of 200."""
    return (total >= 30 and agree / total >= 0.85) or (total >= 200 and agree / total >= 0.7)


def main():
    stats = defaultdict(Counter)
    for path in sorted(Path(sys.argv[1]).rglob("*.#script")):
        ins = read(path)
        if not ins:
            continue
        targets = set()
        for pc, op, o in ins:
            k = KINDS[op]
            if k in ("J", "j"):
                rel = struct.unpack("<i", o[:4])[0] if k == "J" else struct.unpack("<b", o[:1])[0]
                targets.add(pc + 2 + rel)
        block = []
        blocks = []
        for x in ins:
            if x[0] in targets and block:
                blocks.append(block)
                block = []
            block.append(x)
            if NAMES[x[1]] in TERM or KINDS[x[1]] in ("J", "j"):
                blocks.append(block)
                block = []
        for b in blocks:
            unknown, depth, before = None, 0, 0
            for pc, op, o in b:
                n = NAMES[op]
                e = (o[4], o[5]) if n == "call_native" else None if n == "call" else eff(n, o)
                if e is None:
                    if unknown is not None or n == "call":
                        unknown = "two"
                        break
                    unknown, before = (op, o), depth
                    continue
                depth += e[1] - e[0]
            if unknown and unknown != "two":
                stats[unknown][(-depth, before)] += 1
    by_op = defaultdict(Counter)
    for (op, o), c in stats.items():
        by_op[op] += c
    rows = []
    for op, c in sorted(by_op.items()):
        total = sum(c.values())
        (net, before), n = c.most_common(1)[0]
        if ok(total, n) and before + net >= 0:
            rows.append(f"{op}\t*\t{before}\t{before + net}")
            continue
        for (op2, o), c2 in sorted(stats.items()):
            if op2 != op:
                continue
            total = sum(c2.values())
            (net, before), n = c2.most_common(1)[0]
            if ok(total, n) and before + net >= 0:
                rows.append(f"{op}\t{o.hex()}\t{before}\t{before + net}")
    # call_method takes its first operand's slots; what it gives back follows
    # its last operand more often than not: a fallback for methods not seen alone.
    give = defaultdict(Counter)
    for (op, o), c in stats.items():
        if NAMES[op] == "call_method":
            for (net, before), k in c.items():
                if before == o[0] and o[0] + net in (0, 1):
                    give[o[-1]][o[0] + net] += k
    for last, c in sorted(give.items()):
        g, k = c.most_common(1)[0]
        if sum(c.values()) >= 30:
            rows.append(f"{NAMES.index('call_method') + 0}\t~{last:02x}\t-1\t{g}")
    head = "# learned stack effects: opcode, operands (hex, * = any), slots taken, slots put back\n"
    (HERE / "effects.tsv").write_text(head + "\n".join(rows) + "\n")
    print(f"effects.tsv: {len(rows)} effects")


if __name__ == "__main__":
    main()
