#!/usr/bin/env python3
"""Writes natives.tsv, the plugin's table of native names and types, from a
checkout of https://github.com/openRAGE-org/gta6-natives (CC0).

    python3 -I update_natives.py ~/gta6-natives [--build xbox-scarlett-1.0.2.1]

One line per native: address (8 hex digits), name (empty if unknown), result
type, parameter types (comma separated). Hand-written fields win over the
inferred ones; "?" marks a weak guess, as on the website.
"""

import argparse
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent
CTYPE = {"int": "int", "bool": "BOOL", "float": "float", "int64": "int64", "pointer": "Any*",
         "struct pointer": "struct*", "string": "const char*", "vector3": "Vector3", "unknown": "Any"}


def ctype(t, slots=1):
    if t in CTYPE:
        return CTYPE[t]
    if t.endswith("-byte value"):
        return "Any" + t.split("-")[0]
    return f"Any{8 * slots}" if slots > 1 else "Any"


def weak(p):
    return "?" if p["type"] != "unknown" and p.get("confidence", 0) < 0.8 else ""


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("repo", type=Path)
    ap.add_argument("--build", default="xbox-scarlett-1.0.2.1")
    args = ap.parse_args()
    rows = []
    for f in sorted((args.repo / "natives" / args.build / "natives").glob("*.json")):
        n = json.loads(f.read_text())
        inf = n.get("inferred") or {}
        if n.get("params"):
            params = [p.get("type") or "Any" for p in n["params"]]
        else:
            params = [ctype(p["type"], p.get("slots", 1)) + weak(p) for p in inf.get("params", [])] or ["Any"] * n["args"]
        if n.get("return_type"):
            ret = n["return_type"]
        elif n["returns"] == 0:
            ret = "void"
        elif inf.get("returns") and inf["returns"]["type"] != "unknown":
            r = inf["returns"]
            ret = ctype(r["type"], n["returns"]) + ("?" if r.get("confidence", 1) < 0.8 else "")
        else:
            ret = "Any" if n["returns"] == 1 else f"Any{8 * n['returns']}"
        rows.append("\t".join([n["address"][2:], n.get("name") or "", ret, ",".join(params)]))
    header = f"# natives of {args.build} from natives-db.openrage.dev (CC0): address, name, result, parameters\n"
    (HERE / "natives.tsv").write_text(header + "\n".join(rows) + "\n")
    print(f"natives.tsv: {len(rows)} natives")


if __name__ == "__main__":
    main()
