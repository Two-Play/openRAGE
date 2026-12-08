#!/usr/bin/env python3
"""Check the bundled PO catalogs against the Slint interface (Python 3 + gettext)."""

import ast
from collections import Counter
from pathlib import Path
import os
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
GUI = ROOT / "crates/openrage-gui"
STRING = r'"(?:\\.|[^"\\])*"'


def entries(path):
    """Read singular, context-free PO entries, including multiline strings."""
    result = {}
    entry = {}
    field = None
    for line in path.read_text().splitlines() + [""]:
        line = line.strip()
        if line.startswith("#"):
            if line.startswith("#,") and re.search(r"\bfuzzy\b", line):
                raise ValueError(f"{path}: fuzzy translation")
            continue
        if not line:
            if entry.get("msgid"):
                key = entry["msgid"]
                if key in result:
                    raise ValueError(f"{path}: duplicate {key!r}")
                result[key] = entry.get("msgstr", "")
            entry, field = {}, None
            continue
        if line.startswith(("msgid ", "msgstr ")):
            field, value = line.split(" ", 1)
            entry[field] = ast.literal_eval(value)
        elif line.startswith('"') and field:
            entry[field] += ast.literal_eval(line)
        else:
            raise ValueError(f"{path}: unsupported PO line: {line}")
    return result


def check():
    sources = set()
    for path in (GUI / "ui").rglob("*.slint"):
        sources.update(ast.literal_eval(m) for m in re.findall(r'@tr\(\s*(' + STRING + ')', path.read_text()))
    failed = False
    for path in sorted((GUI / "i18n").glob("*/LC_MESSAGES/openrage-gui.po")):
        subprocess.run(["msgfmt", "--check", "--check-format", "-o", os.devnull, str(path)], check=True)
        catalog = entries(path)
        errors = []
        for key in sorted(sources):
            translated = catalog.get(key)
            if not translated:
                errors.append(f"missing: {key!r}")
            elif Counter(re.findall(r'\{[^{}]*\}', key)) != Counter(re.findall(r'\{[^{}]*\}', translated)):
                errors.append(f"placeholders differ: {key!r} -> {translated!r}")
        for error in errors:
            print(f"{path.relative_to(ROOT)}: {error}", file=sys.stderr)
        print(f"{path.parent.parent.name}: {len(sources) - len(errors)}/{len(sources)} interface strings translated")
        failed |= bool(errors)
    if not list((GUI / "i18n").glob("*/LC_MESSAGES/openrage-gui.po")):
        raise ValueError("No translation catalogs found")
    return int(failed)


if __name__ == "__main__":
    try:
        sys.exit(check())
    except (ValueError, subprocess.CalledProcessError) as error:
        sys.exit(str(error))
