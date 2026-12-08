#!/usr/bin/env python3
"""Validate bundled PO catalogs and report coverage (Python 3 + gettext)."""

import argparse
import ast
from collections import Counter
import os
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
GUI = ROOT / "crates/openrage-gui"
STRING = r'"(?:\\.|[^"\\])*"'


def entries(path):
    """Read our singular, context-free PO/POT entries, including multiline strings."""
    result = {}
    entry = {}
    field = None
    for line in path.read_text().splitlines() + [""]:
        line = line.strip()
        if line.startswith("#"):
            if line.startswith("#,") and re.search(r"\bfuzzy\b", line):
                entry["fuzzy"] = True
            continue
        if not line:
            if entry.get("msgid"):
                key = entry["msgid"]
                if key in result:
                    raise ValueError(f"{path}: duplicate {key!r}")
                result[key] = entry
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


def check(require_complete=False):
    sources = set()
    for path in (GUI / "ui").rglob("*.slint"):
        sources.update(ast.literal_eval(m) for m in re.findall(r'@tr\s*\(\s*(' + STRING + ')', path.read_text()))
    template = entries(GUI / "i18n/openrage-gui.pot")
    if sources != template.keys():
        raise ValueError("Translation template is out of date; regenerate i18n/openrage-gui.pot (see docs/translating.md)")
    failed = False
    catalogs = sorted((GUI / "i18n").glob("*/LC_MESSAGES/openrage-gui.po"))
    if not catalogs:
        raise ValueError("No translation catalogs found")
    for path in catalogs:
        subprocess.run(["msgfmt", "--check", "--check-format", "-o", os.devnull, str(path)], check=True)
        catalog = entries(path)
        errors, missing = [], []
        for key in sorted(sources):
            entry = catalog.get(key, {})
            translated = entry.get("msgstr")
            if not translated or entry.get("fuzzy"):
                missing.append(key)
            elif Counter(re.findall(r'\{[^{}]*\}', key)) != Counter(re.findall(r'\{[^{}]*\}', translated)):
                errors.append(f"placeholders differ: {key!r} -> {translated!r}")
        if require_complete:
            errors.extend(f"missing or needs review: {key!r}" for key in missing)
        for error in errors:
            print(f"{path.relative_to(ROOT)}: {error}", file=sys.stderr)
        print(f"{path.parent.parent.name}: {len(sources) - len(missing)}/{len(sources)} interface strings translated")
        failed |= bool(errors)
    return int(failed)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--require-complete", action="store_true", help="also fail on missing or fuzzy translations")
    args = parser.parse_args()
    try:
        sys.exit(check(args.require_complete))
    except (ValueError, subprocess.CalledProcessError) as error:
        sys.exit(str(error))
