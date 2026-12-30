#!/usr/bin/env python3
"""Validate bundled PO catalogs and report coverage (Python 3 + gettext)."""

import argparse
import ast
from collections import Counter
import os
from pathlib import Path
import re
import shutil
# Only a resolved gettext executable is run, with an argument list and no shell.
import subprocess  # nosec B404
import sys

ROOT = Path(__file__).resolve().parents[1]
UI = ROOT / "crates/openrage-ui"
STRING = r'"(?:\\.|[^"\\])*"'


def store_entry(result, entry, path):
    key = entry.get("msgid")
    if not key:
        return
    if key in result:
        raise ValueError(f"{path}: duplicate {key!r}")
    result[key] = entry


def entries(path):
    """Read our singular, context-free PO/POT entries, including multiline strings."""
    result = {}
    entry = {}
    field = None
    for line in path.read_text(encoding="utf-8").splitlines() + [""]:
        line = line.strip()
        if line.startswith("#"):
            if line.startswith("#,") and re.search(r"\bfuzzy\b", line):
                entry["fuzzy"] = True
            continue
        if not line:
            store_entry(result, entry, path)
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


def source_strings():
    sources = set()
    for path in (UI / "ui").rglob("*.slint"):
        sources.update(ast.literal_eval(m) for m in re.findall(r'@tr\s*\(\s*(' + STRING + ')', path.read_text(encoding="utf-8")))
    return sources


def catalog_errors(catalog, sources, require_complete):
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
    return errors, missing


def check_catalog(path, sources, require_complete, msgfmt):
    # Catalog paths are data arguments to a fixed tool, never shell commands.
    subprocess.run([msgfmt, "--check", "--check-format", "-o", os.devnull, str(path)], check=True)  # nosec B603
    errors, missing = catalog_errors(entries(path), sources, require_complete)
    for error in errors:
        print(f"{path.relative_to(ROOT)}: {error}", file=sys.stderr)
    print(f"{path.parent.parent.name}: {len(sources) - len(missing)}/{len(sources)} interface strings translated")
    return bool(errors)


def check(require_complete=False):
    msgfmt = shutil.which("msgfmt")
    if not msgfmt:
        raise ValueError("GNU gettext's msgfmt is required; install gettext and retry")
    sources = source_strings()
    template = entries(UI / "i18n/openrage-ui.pot")
    if sources != template.keys():
        raise ValueError("Translation template is out of date; regenerate i18n/openrage-ui.pot (see docs/translating.md)")
    catalogs = sorted((UI / "i18n").glob("*/LC_MESSAGES/openrage-ui.po"))
    if not catalogs:
        raise ValueError("No translation catalogs found")
    failed = False
    for path in catalogs:
        failed |= check_catalog(path, sources, require_complete, msgfmt)
    return int(failed)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--require-complete", action="store_true", help="also fail on missing or fuzzy translations")
    args = parser.parse_args()
    try:
        sys.exit(check(args.require_complete))
    except (ValueError, subprocess.CalledProcessError) as error:
        sys.exit(str(error))
