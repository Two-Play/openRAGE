#!/usr/bin/env bash
# Checks that Windows programs do not load the Visual C++ runtime from DLLs.
#
#   dev/check-windows-imports.sh target/release/openrage.exe target/release/openrage-gui.exe
#
# Those DLLs (vcruntime140.dll, vcruntime140_1.dll, msvcp140.dll, ...) come
# with the Visual C++ redistributable, which is not installed on every
# machine: a program that imports one does not start there. The runtime is
# linked into the programs instead (.cargo/config.toml); this check fails if
# that stops working. It reads the import table with llvm-objdump from the
# Rust toolchain (`rustup component add llvm-tools`).
set -euo pipefail

if [ "$#" -eq 0 ]; then
  echo "usage: $0 <program.exe>..." >&2
  exit 2
fi

host=$(rustc -vV | tr -d '\r' | sed -n 's/^host: //p')
sysroot=$(rustc --print sysroot | tr -d '\r')
objdump="$sysroot/lib/rustlib/$host/bin/llvm-objdump"
if ! "$objdump" --version > /dev/null 2>&1; then
  objdump=llvm-objdump
  if ! "$objdump" --version > /dev/null 2>&1; then
    echo "llvm-objdump not found: run 'rustup component add llvm-tools'" >&2
    exit 2
  fi
fi

# The Visual C++ runtime (vcruntime, msvcp, vcomp, concrt) and the C runtime
# behind it (ucrtbase and its api-ms-win-crt-* forwarders).
forbidden='^(vcruntime|msvcp|vcomp|concrt|ucrtbase|api-ms-win-crt-)'

status=0
for exe in "$@"; do
  dlls=$("$objdump" -p "$exe" | tr -d '\r' | sed -n 's/^ *DLL Name: //p' | sort -fu)
  if [ -z "$dlls" ]; then
    echo "$exe: no imports found, is this a Windows program?" >&2
    status=1
    continue
  fi
  echo "$exe imports:"
  while IFS= read -r dll; do
    echo "  $dll"
  done <<< "$dlls"
  bad=$(grep -Ei "$forbidden" <<< "$dlls" || true)
  if [ -n "$bad" ]; then
    echo "::error::$exe needs the Visual C++ redistributable: ${bad//$'\n'/ }"
    status=1
  fi
done
exit "$status"
