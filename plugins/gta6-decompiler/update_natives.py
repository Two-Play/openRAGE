#!/usr/bin/env python3
"""Write natives.tsv, the plugin's table of native names and types."""

# It is made from a checkout of https://github.com/openRAGE-org/gta6-natives (CC0):
#
#     python3 -I update_natives.py ~/gta6-natives [--build xbox-scarlett-1.0.2.1]
#
# One line per native: address (8 hex digits), name (empty if unknown), result
# type, parameter types (comma separated). Hand-written fields win over the
# inferred ones; "?" marks a weak guess, as on the website.

import argparse
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent
CTYPE = {"int": "int", "bool": "BOOL", "float": "float", "int64": "int64", "pointer": "Any*",
         "struct pointer": "struct*", "string": "const char*", "vector3": "Vector3", "unknown": "Any"}


def ctype(t, slots=1):
    """The C-like name of an inferred type."""
    if t in CTYPE:
        return CTYPE[t]
    if t.endswith("-byte value"):
        return "Any" + t.split("-")[0]
    return f"Any{8 * slots}" if slots > 1 else "Any"


def weak(p):
    """A "?" for a guess that is not sure."""
    return "?" if p["type"] != "unknown" and p.get("confidence", 0) < 0.8 else ""


def param_types(n):
    """Parameter types: the hand-written ones, else the inferred ones."""
    if n.get("params"):
        return [p.get("type") or "Any" for p in n["params"]]
    inf = n.get("inferred") or {}
    return [ctype(p["type"], p.get("slots", 1)) + weak(p) for p in inf.get("params", [])] or ["Any"] * n["args"]


def result_type(n):
    """The result type: the hand-written one, else the inferred one."""
    if n.get("return_type"):
        return n["return_type"]
    if n["returns"] == 0:
        return "void"
    r = (n.get("inferred") or {}).get("returns")
    if r and r["type"] != "unknown":
        return ctype(r["type"], n["returns"]) + ("?" if r.get("confidence", 1) < 0.8 else "")
    return "Any" if n["returns"] == 1 else f"Any{8 * n['returns']}"


def main():
    """Read the native files of a build and write natives.tsv."""
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("repo", type=Path)
    ap.add_argument("--build", default="xbox-scarlett-1.0.2.1")
    args = ap.parse_args()
    rows = []
    for f in sorted((args.repo / "natives" / args.build / "natives").glob("*.json")):
        n = json.loads(f.read_text())
        rows.append("\t".join([n["address"][2:], n.get("name") or "", result_type(n), ",".join(param_types(n))]))
    header = f"# natives of {args.build} from natives-db.openrage.dev (CC0): address, name, result, parameters\n"
    (HERE / "natives.tsv").write_text(header + "\n".join(rows) + "\n")
    print(f"natives.tsv: {len(rows)} natives")


if __name__ == "__main__":
    main()
