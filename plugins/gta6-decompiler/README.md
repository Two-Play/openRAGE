# GTA VI script decompiler

An OpenRAGE plugin that shows GTA VI scripts (`.#script`) as C-like code and
exports them.

* **Preview**: select a `.#script` to see it decompiled. Calls into other
  scripts are resolved by reading those scripts from the same folder (this
  needs the `read-game` permission).
* **Export as C-like code…**: on one script, a folder or an archive
  (`story000_script.rpf`). It writes one `<script>.c` per script and, for more
  than one, `_summary.txt` (functions, instructions, natives, what was not
  understood per script). Calls between the exported scripts are resolved.

```sh
cargo build --release --target wasm32-wasip2   # in plugins/
openrage plugin pack gta6-decompiler --wasm target/wasm32-wasip2/release/gta6_decompiler.wasm
openrage plugin install gta6-decompiler-0.1.0.orp && openrage plugin enable gta6-decompiler
openrage plugin run gta6-decompiler export <path to story000_script.rpf> --out decompiled/
```

## What the output is

Pseudo-C. It is meant for reading and does not compile:

* `func_XXXXXX` is the function at that code offset, and `argN`/`localN` are
  stack slots. `G[a][b]` is a global, and `->fN`/`->oN` is a field N bytes into a value.
* Natives are named and typed from [natives-db.openrage.dev](https://natives-db.openrage.dev),
  so names written there by hand show up here. Types marked `?` are weak guesses.
* `push()`/`pop()` mark values the decompiler could not follow on the stack.
  `UPPER_CASE(...)` and `method_N(...)` are instructions whose meaning is not
  known yet.

No game data ships with the plugin. It holds only:

| File | What | From |
|---|---|---|
| `natives.tsv` | native addresses, names, types | `python3 -I update_natives.py <gta6-natives checkout>` |
| `effects.tsv` | how many stack slots each poorly known instruction takes and gives back | `python3 -I learn_effects.py <scripts extracted from your own copy>` |

Both are plain numbers and names. Rerun the tools after a game update, or
when the natives database has grown.

## How it works

1. **Format** (`src/script.rs`): this follows OpenRAGE's `rage-formats`
   (`script6`). An opcode is its stored word × 0x3315, and operand byte *i* is
   (stored ^ key(*i*)) × 0x6D. A function starts at an `enter` that follows a
   return. The high nibble of `enter` gives the argument slots, and its
   returns give the result slots.
2. **Calls**: `call` names a script by its index in the header's import list
   and an offset into that script. Its signature is that function's.
3. **Stack effects** (`learn_effects.py`): compiled code leaves the stack empty
   between statements. So in a run of code that holds a single unknown
   instruction, that instruction must balance the rest. Effects that most such
   runs agree on are kept. `call_method` falls back to "takes its first
   operand", with a result guessed from its last operand.
4. **Expressions** (`src/decompile.rs`): the code is simulated on a stack of
   expressions, and stores and calls with no result become statements.
   Conditional jumps become `if (…) goto L_x;`. There are no loops or
   `if`/`else` blocks yet.

On 745 scripts of the Xbox 1.0.2.1 build, 4 % of the instructions are still
not understood and 9,765 calls are not resolved.

Test on your own extracted scripts:

```sh
GTA6_SCRIPTS=~/gta6-scripts GTA6_OUT=/tmp/decompiled cargo test --release -p gta6-decompiler -- --ignored --nocapture
```
